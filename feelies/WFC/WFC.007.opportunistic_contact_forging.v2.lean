/-!
  Part 2: Opportunistic Contact Forging (OCF) — Formal Verification in Lean 4

  Built directly on top of Part 1 (`OpportunisticConfluRouting`) using uniform full-precision
  `ConfluSketch` identifiers (no `PrecisionTier` truncation).

  Verifies:
  1. Drone / Controllable-Mule Auction & Return-to-Base (RTB) Energy Safety
  2. Dual-Radio Wi-Fi Wakeup State Machine (`LoRa` control vs. `Wi-Fi` data plane)
  3. Topological Bridge Forging (`w_organic = 0` → `w_forged > 0`) & Temporal Intercept Liveness
  4. Synthetic (`forged`) vs. Organic (`passive`) Edge Separation in `ConfluGraph`
-/

namespace Wakan.OpportunisticContactForging

abbrev M : Nat := 16

/-! ### 1. Core `ConfluSketch` Primitives (Shared with Part 1) -/

structure ConfluSketch where
  regs : Fin M → Nat

instance : DecidableEq ConfluSketch := fun a b =>
  if h : ∀ j : Fin M, a.regs j = b.regs j then
    isTrue (by cases a; cases b; simp only [ConfluSketch.mk.injEq]; funext j; exact h j)
  else
    isFalse (fun heq => h (fun j => by rw [heq]))

def ConfluSketch.empty : ConfluSketch := ⟨fun _ => 0⟩

def ConfluSketch.singleton (h : UInt64 → Fin M → Nat) (node : UInt64) : ConfluSketch :=
  ⟨fun j => h node j⟩

def ConfluSketch.mergeUnion (a b : ConfluSketch) : ConfluSketch :=
  ⟨fun j => Nat.max (a.regs j) (b.regs j)⟩

def ConfluSketch.fromNodes (h : UInt64 → Fin M → Nat) : List UInt64 → ConfluSketch
  | [] => ConfluSketch.empty
  | x :: xs => (ConfluSketch.singleton h x).mergeUnion (ConfluSketch.fromNodes h xs)

def ConfluSketch.dominates (sub sup : ConfluSketch) : Prop :=
  ∀ j : Fin M, sub.regs j ≤ sup.regs j

theorem mem_implies_singleton_dominates
    (h : UInt64 → Fin M → Nat) (x : UInt64) (nodes : List UInt64)
    (hx : x ∈ nodes) :
    (ConfluSketch.singleton h x).dominates (ConfluSketch.fromNodes h nodes) := by
  intro j
  induction nodes with
  | nil => cases hx
  | cons y ys ih =>
    simp only [ConfluSketch.fromNodes, ConfluSketch.mergeUnion, ConfluSketch.singleton]
    cases hx with
    | head => exact Nat.le_max_left _ _
    | tail _ hmem => exact Nat.le_trans (ih hmem) (Nat.le_max_right _ _)

theorem subset_implies_dominates
    (h : UInt64 → Fin M → Nat) (sub sup : List UInt64)
    (hsub : ∀ x, x ∈ sub → x ∈ sup) :
    (ConfluSketch.fromNodes h sub).dominates (ConfluSketch.fromNodes h sup) := by
  intro j
  induction sub with
  | nil => simp [ConfluSketch.fromNodes, ConfluSketch.empty]
  | cons x xs ih =>
    simp only [ConfluSketch.fromNodes, ConfluSketch.mergeUnion]
    exact Nat.max_le.mpr
      ⟨mem_implies_singleton_dominates h x sup (hsub x (List.mem_cons_self ..)) j,
       ih (fun y hy => hsub y (List.mem_cons_of_mem x hy))⟩

/-! ### 2. Controllable Mule (Drone) Mission & Energy-Reserve Safety -/

/-- Flight / actuation state of a controllable mule (e.g., autonomous drone or UGV). -/
inductive DronePhase where
  | Idle
  | TransitToPickup
  | PickupRendezvous
  | TransitToDropoff
  | DropoffRendezvous
  | ReturnToBase
  deriving DecidableEq, Repr

/-- State of a controllable mule participating in OCF orchestration. -/
structure ControllableMule where
  id : UInt64
  phase : DronePhase
  energyRemaining : Nat
  rtbReserve : Nat        -- minimum energy required to return safely to base
  freeBufferBytes : Nat
  assignedBundle : Option UInt64

def MIN_CONFLU_SIZE : Nat := 5

/-- A bundle soliciting active contact forging (`ForgeSolicit`) between `srcConflu` and `dstConflu`. -/
structure ForgeSolicit where
  bundleId : UInt64
  srcConflu : ConfluSketch
  dstConflu : ConfluSketch
  srcMemberCount : Nat
  dstMemberCount : Nat
  sizeBytes : Nat
  deadline : Nat
  visitedCustodians : List UInt64

/-- A drone's bid (`DroneBid`) to bridge `srcConflu -> dstConflu`. -/
structure DroneBid where
  droneId : UInt64
  bundleId : UInt64
  etaSrc : Nat
  etaDst : Nat
  missionEnergy : Nat     -- energy cost for transit + loiter + Wi-Fi transfer
  utility : Nat

/-- Admission predicate for a controllable mule bidding on and committing to a `ForgeSolicit`.
    Requires both endpoints to be registered `Conflu` hubs (`≥ 5` nodes). -/
def ValidDroneCommit (m : ControllableMule) (sol : ForgeSolicit) (bid : DroneBid) : Prop :=
  m.id = bid.droneId ∧
  sol.bundleId = bid.bundleId ∧
  MIN_CONFLU_SIZE ≤ sol.srcMemberCount ∧
  MIN_CONFLU_SIZE ≤ sol.dstMemberCount ∧
  m.phase = DronePhase.Idle ∧
  m.assignedBundle = none ∧
  m.id ∉ sol.visitedCustodians ∧
  sol.sizeBytes ≤ m.freeBufferBytes ∧
  bid.etaSrc ≤ bid.etaDst ∧
  bid.etaDst ≤ sol.deadline ∧
  bid.missionEnergy + m.rtbReserve ≤ m.energyRemaining

/-- State transition when `ForgeCommit` is accepted by the winning drone. -/
def ControllableMule.commitMission (m : ControllableMule) (sol : ForgeSolicit) : ControllableMule :=
  { m with
    phase := DronePhase.TransitToPickup
    freeBufferBytes := m.freeBufferBytes - sol.sizeBytes
    assignedBundle := some sol.bundleId }

/-- State transition upon completing the mission's energy expenditure. -/
def ControllableMule.spendMissionEnergy (m : ControllableMule) (bid : DroneBid) : ControllableMule :=
  { m with energyRemaining := m.energyRemaining - bid.missionEnergy }

/-- **Theorem (Return-to-Base Energy Safety):**
    Any drone committed via `ValidDroneCommit` is guaranteed to retain at least `rtbReserve`
    energy after completing the pickup, transit, and dropoff. -/
theorem drone_commit_preserves_rtb_reserve
    (m : ControllableMule) (sol : ForgeSolicit) (bid : DroneBid)
    (hvalid : ValidDroneCommit m sol bid) :
    m.rtbReserve ≤ (m.spendMissionEnergy bid).energyRemaining := by
  obtain ⟨_, _, _, _, _, _, _, _, _, _, henergy⟩ := hvalid
  simp only [ControllableMule.spendMissionEnergy]
  omega

/-- **Theorem (Mission Admission Loop-Freedom & Capacity Soundness):**
    A committed drone was never a prior custodian of the bundle and never underflows its buffer. -/
theorem drone_commit_loop_free_and_within_capacity
    (m : ControllableMule) (sol : ForgeSolicit) (bid : DroneBid)
    (hvalid : ValidDroneCommit m sol bid) :
    m.id ∉ sol.visitedCustodians ∧
    sol.sizeBytes ≤ m.freeBufferBytes ∧
    (m.commitMission sol).assignedBundle = some sol.bundleId := by
  obtain ⟨_, _, _, _, _, _, hnot_vis, hcap, _, _, _⟩ := hvalid
  exact ⟨hnot_vis, hcap, rfl⟩

/-! ### 3. Dual-Radio Wakeup State Machine (`LoRa` Control vs. `Wi-Fi` Data Plane) -/

/-- State of a forged Wi-Fi rendezvous window (`ForgedWindow` in `ocf_router.rs`). -/
inductive WindowStatus where
  | Negotiating     -- `ForgeRendezvous` sent, awaiting `ForgeAck` (Wi-Fi still OFF)
  | WifiReady       -- `ForgeAck` confirmed and within `rendezvous_ttl` (Wi-Fi ON)
  | Closed          -- Transfer complete (`WiFiDataAck`) or TTL expired (Wi-Fi OFF)
  deriving DecidableEq, Repr

structure ForgedWindow where
  bundleId : UInt64
  peerId : UInt64
  expiresAt : Nat
  status : WindowStatus

/-- Wi-Fi radio is powered on if and only if at least one window is `WifiReady` at time `now`. -/
def isWifiAwake (now : Nat) (windows : List ForgedWindow) : Bool :=
  windows.any (fun w => w.status == WindowStatus.WifiReady && now ≤ w.expiresAt)

/-- **Theorem (Zero Wi-Fi Power During Idle or LoRa-Only Negotiation):**
    If all windows are either `Negotiating` or `Closed`, Wi-Fi stays strictly asleep (`false`). -/
theorem wifi_asleep_during_negotiation
    (now : Nat) (windows : List ForgedWindow)
    (hno_ready : ∀ w, w ∈ windows → w.status ≠ WindowStatus.WifiReady) :
    isWifiAwake now windows = false := by
  simp only [isWifiAwake, List.any_eq_false, Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq, not_and]
  intro w hw hready
  exact absurd hready (hno_ready w hw)

/-- **Theorem (Automatic Wi-Fi Sleep on TTL Expiry):**
    Once simulation time passes `expiresAt` for all windows, Wi-Fi automatically powers down. -/
theorem wifi_asleep_after_ttl_expiry
    (now : Nat) (windows : List ForgedWindow)
    (hexp : ∀ w, w ∈ windows → w.expiresAt < now) :
    isWifiAwake now windows = false := by
  simp only [isWifiAwake, List.any_eq_false, Bool.and_eq_true, beq_iff_eq, decide_eq_true_eq, not_and]
  intro w hw _ hle
  exact Nat.not_le_of_gt (hexp w hw) hle

/-! ### 4. Topological Bridge Forging & Organic/Forged Edge Separation -/

/-- Dual-layer `ConfluGraph` edge weights distinguishing organic passive mobility
    from synthetic drone-forged bridges. -/
structure DualConfluGraph where
  organicWeight : ConfluSketch → ConfluSketch → Nat
  forgedWeight  : ConfluSketch → ConfluSketch → Nat

/-- Effective routing weight available to OCF bundle forwarding. -/
def DualConfluGraph.effectiveWeight (g : DualConfluGraph) (u v : ConfluSketch) : Nat :=
  Nat.max (g.organicWeight u v) (g.forgedWeight u v)

/-- Installing a synthetic drone bridge between `src` and `dst` updates only `forgedWeight`. -/
def DualConfluGraph.installForgedBridge
    (g : DualConfluGraph) (src dst : ConfluSketch) (w : Nat) : DualConfluGraph :=
  { g with
    forgedWeight := fun u v =>
      if u = src && v = dst then Nat.max (g.forgedWeight u v) w else g.forgedWeight u v }

/-- Evaporating synthetic drone bridges decays `forgedWeight` without touching `organicWeight`. -/
def DualConfluGraph.evaporateForged (g : DualConfluGraph) : DualConfluGraph :=
  { g with forgedWeight := fun u v => g.forgedWeight u v / 2 }

/-- **Theorem (Topological Bridge Liveness):**
    Even when passive mobility has zero edge weight between two Conflu islands
    (`g.organicWeight src dst = 0`), forging a drone contact with weight `w > 0`
    establishes a positive effective routing edge (`0 < effectiveWeight src dst`). -/
theorem forged_bridge_creates_reachability
    (g : DualConfluGraph) (src dst : ConfluSketch) (w : Nat)
    (horg_zero : g.organicWeight src dst = 0)
    (hw_pos : 0 < w) :
    0 < (g.installForgedBridge src dst w).effectiveWeight src dst := by
  simp only [DualConfluGraph.effectiveWeight, DualConfluGraph.installForgedBridge,
    decide_true, Bool.and_self, ↓reduceIte, horg_zero, Nat.zero_max]
  exact Nat.lt_of_lt_of_le hw_pos (Nat.le_max_right _ _)

/-- **Theorem (Temporal Intercept Liveness for Pub/Sub Cliques):**
    If a drone arrives at `dstConflu` (`crowd`) before `deadline` and `crowd` contains
    a topic subscriber clique (`clique ⊆ crowd`), then `ConfluSketch(clique)` is dominated
    by `ConfluSketch(crowd)` (`violations = 0`) and the intercept meets the delivery deadline. -/
theorem temporal_intercept_meets_clique_window
    (h : UInt64 → Fin M → Nat)
    (clique crowd : List UInt64)
    (hsub : ∀ x, x ∈ clique → x ∈ crowd)
    (m : ControllableMule) (sol : ForgeSolicit) (bid : DroneBid)
    (hvalid : ValidDroneCommit m sol bid) :
    (ConfluSketch.fromNodes h clique).dominates (ConfluSketch.fromNodes h crowd) ∧
    bid.etaDst ≤ sol.deadline :=
  ⟨subset_implies_dominates h clique crowd hsub, hvalid.2.2.2.2.2.2.2.2.2.1⟩

/-- **Theorem (Organic Mobility Preservation):**
    Evaporating temporary drone bridges never reduces learned passive commuter weights. -/
theorem organic_edges_unaffected_by_forged_evaporation
    (g : DualConfluGraph) (u v : ConfluSketch) :
    g.evaporateForged.organicWeight u v = g.organicWeight u v :=
  rfl

end Wakan.OpportunisticContactForging
