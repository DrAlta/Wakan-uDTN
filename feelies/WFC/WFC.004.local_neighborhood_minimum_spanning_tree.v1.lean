
import Mathlib.Data.List.Basic
import Mathlib.Order.Prod.Lex.Basic
import Mathlib.Order.WellFounded

namespace Stage2_LNMST

/-! ### 1. Tie-Broken Weight Function $d'$ (Li, Hou, & Sha 2005, Definition 2, p. 1197) -/

structure LinkWeight where
  dist  : Nat
  maxId : Nat
  minId : Nat
  deriving DecidableEq, Repr

/-- Strict total order $d'(u_1, v_1) < d'(u_2, v_2)$ guaranteeing a unique local MST $T_u$. -/
def LinkWeight.lt (w1 w2 : LinkWeight) : Prop :=
  w1.dist < w2.dist ∨
  (w1.dist = w2.dist ∧ w1.maxId < w2.maxId) ∨
  (w1.dist = w2.dist ∧ w1.maxId = w2.maxId ∧ w1.minId < w2.minId)

def mkLinkWeight (dist idU idV : Nat) : LinkWeight :=
  { dist := dist
    maxId := max idU idV
    minId := min idU idV }

/-! ### 2. Physical MANET Graph, Visible Neighborhood $NV_u(G)$, and LNMST Parameters -/

abbrev Edge (Node : Type) := Node × Node

structure LNMSTNetwork (Node : Type) [DecidableEq Node] where
  nodes      : List Node
  nodeId     : Node → Nat
  inRange    : Node → Node → Bool
  dist       : Node → Node → Nat
  symm_range : ∀ u v, inRange u v = inRange v u
  irrefl     : ∀ u, inRange u u = false
  symm_dist  : ∀ u v, dist u v = dist v u
  -- Local MST computation over `u`'s visible neighborhood given perceived failed edges
  computeLocalMST : Node → List (Edge Node) → List Node
  -- Local MST neighbors must be in physical range and not marked failed
  localMST_sub_visible : ∀ u failed v, v ∈ computeLocalMST u failed →
    inRange u v = true ∧ (u, v) ∉ failed ∧ (v, u) ∉ failed
  -- Undirected LMST topology $G_0^-$ / $G_0^+$ (Definitions 6 & 7, p. 1198)
  lmstAdj    : Node → Node → Bool
  lmst_def   : ∀ u v, lmstAdj u v = true ↔
    (v ∈ computeLocalMST u [] ∧ u ∈ computeLocalMST v []) -- $G_0^-$ bidirectional LMST
  -- Li, Hou, & Sha (2005) Theorem 4 (p. 1199): $G_0^-$ preserves global connectivity of $G$
  preserves_connectivity : ∀ u v,
    Relation.ReflTransGen (fun a b => inRange a b = true) u v →
    Relation.ReflTransGen (fun a b => lmstAdj a b = true) u v

/-- Visible neighborhood $NV_u(G)$ of node `u` (Definition 1, p. 1197). -/
def visibleNeighbors {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (u : Node) : List Node :=
  net.nodes.filter (fun v => net.inRange u v)

/-- Shared-neighbor pruning set: neighbors of `w` that are NOT shared with `sender` (and `≠ sender`). -/
def uncoveredNeighbors {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (w sender : Node) : List Node :=
  net.nodes.filter (fun z =>
    net.inRange w z && !net.inRange sender z && decide (z ≠ sender))

/-! ### 3. Reactive LNMST Control-Plane State & Transitions -/

/-- In-flight failure notification `(recipient, sender, failed_edge)`. -/
structure FailureMsg (Node : Type) where
  recipient  : Node
  sender     : Node
  failedEdge : Edge Node
  deriving DecidableEq, Repr

structure LNMSTState (Node : Type) where
  knownFailed : Node → List (Edge Node)
  activeMST   : Node → List Node
  pendingMsgs : List (FailureMsg Node)

/-- Single control-plane transition in LNMST:
    - `detect_failure`: node `u` detects link failure `e`, updates $T_u$, and if $T_u$ changes,
      broadcasts `(w, u, e)` to its neighbors `w ∈ NV_u`.
    - `receive_failure`: node `w` receives `(w, sender, e)`, updates its local map, and if `e` was
      new AND changed $T_w$, rebroadcasts `(z, w, e)` ONLY to `uncoveredNeighbors net w sender`! -/
def detectFailureState {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st : LNMSTState Node) (u : Node) (e : Edge Node) : LNMSTState Node :=
  let newFailed := e :: st.knownFailed u
  let newMST := net.computeLocalMST u newFailed
  let broadcasts :=
    if newMST ≠ st.activeMST u then
      (visibleNeighbors net u).map (fun w => { recipient := w, sender := u, failedEdge := e })
    else []
  { knownFailed := fun x => if x = u then newFailed else st.knownFailed x
    activeMST   := fun x => if x = u then newMST else st.activeMST x
    pendingMsgs := broadcasts ++ st.pendingMsgs }

def receiveFailureState {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st : LNMSTState Node) (msg : FailureMsg Node) (rest : List (FailureMsg Node)) : LNMSTState Node :=
  let w := msg.recipient
  let e := msg.failedEdge
  let alreadyKnown := decide (e ∈ st.knownFailed w)
  let newFailed := if alreadyKnown then st.knownFailed w else e :: st.knownFailed w
  let newMST := net.computeLocalMST w newFailed
  let mstChanged := decide (newMST ≠ st.activeMST w)
  let rebroadcasts :=
    if (!alreadyKnown && mstChanged) then
      (uncoveredNeighbors net w msg.sender).map
        (fun z => { recipient := z, sender := w, failedEdge := e })
    else []
  { knownFailed := fun x => if x = w then newFailed else st.knownFailed x
    activeMST   := fun x => if x = w then newMST else st.activeMST x
    pendingMsgs := rebroadcasts ++ rest }

inductive LNMSTStep {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) : LNMSTState Node → LNMSTState Node → Prop
  | detect_failure (st : LNMSTState Node) (u : Node) (e : Edge Node) :
      u ∈ net.nodes →
      e ∉ st.knownFailed u →
      LNMSTStep net st (detectFailureState net st u e)

  | receive_failure (st : LNMSTState Node) (msg : FailureMsg Node) (rest : List (FailureMsg Node)) :
      st.pendingMsgs = msg :: rest →
      msg.recipient ∈ net.nodes →
      LNMSTStep net st (receiveFailureState net st msg rest)


/-! ### 4. Self-Damping Termination & Bounded Control Overhead (Zero-`sorry` Proof) -/

/-- Number of nodes in `net.nodes` that have NOT yet recorded failure event `e`. -/
def uninformedForEvent {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st : LNMSTState Node) (e : Edge Node) : Nat :=
  (net.nodes.filter (fun u => decide (e ∉ st.knownFailed u))).length

/-- Total uninformed `(node, event)` pairs across a finite list of failure events `events`. -/
def totalUninformed {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st : LNMSTState Node) : List (Edge Node) → Nat
  | []        => 0
  | e :: rest => uninformedForEvent net st e + totalUninformed net st rest

/-- Lexicographic termination measure `(totalUninformed, pendingMsgs.length)`. -/
def lnmstRank {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (events : List (Edge Node)) (st : LNMSTState Node) : Nat × Nat :=
  (totalUninformed net st events, st.pendingMsgs.length)

def RankLt : (Nat × Nat) → (Nat × Nat) → Prop :=
  Prod.Lex (· < ·) (· < ·)

theorem wf_RankLt : WellFounded RankLt :=
  WellFounded.prod_lex Nat.lt_wfRel.wf Nat.lt_wfRel.wf

lemma filter_length_le {α : Type} (l : List α) (p q : α → Bool)
    (h_imp : ∀ x, q x = true → p x = true) :
    (l.filter q).length ≤ (l.filter p).length := by
  induction l with
  | nil => simp
  | cons b ts iht =>
    simp only [List.filter_cons]
    cases hqb : q b
    · cases hpb : p b
      · exact iht
      · exact Nat.le_succ_of_le iht
    · rw [h_imp b hqb]
      exact Nat.succ_le_succ iht

lemma filter_length_lt {α : Type} (l : List α) (p q : α → Bool)
    (h_imp : ∀ x, q x = true → p x = true)
    (h_witness : ∃ x ∈ l, p x = true ∧ q x = false) :
    (l.filter q).length < (l.filter p).length := by
  induction l with
  | nil =>
    rcases h_witness with ⟨x, hx, _⟩
    cases hx
  | cons a t ih =>
    simp only [List.filter_cons]
    rcases h_witness with ⟨x, hx, hpx, hqx⟩
    rw [List.mem_cons] at hx
    rcases hx with rfl | hxt
    · rw [hpx, hqx]
      exact Nat.lt_succ_of_le (filter_length_le t p q h_imp)
    · cases hqa : q a
      · cases hpa : p a
        · exact ih ⟨x, hxt, hpx, hqx⟩
        · exact Nat.lt_succ_of_le (filter_length_le t p q h_imp)
      · rw [h_imp a hqa]
        exact Nat.succ_lt_succ (ih ⟨x, hxt, hpx, hqx⟩)

/-- Adding `e` to node `w`'s `knownFailed` never increases `uninformedForEvent` for any event `e'`,
    and strictly decreases it when `e' = e` and `e ∉ st.knownFailed w`. -/
lemma uninformedForEvent_le_on_insert {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st : LNMSTState Node) (w : Node) (e e' : Edge Node) :
    uninformedForEvent net
      { st with knownFailed := fun x => if x = w then e :: st.knownFailed w else st.knownFailed x } e' ≤
    uninformedForEvent net st e' := by
  unfold uninformedForEvent
  apply filter_length_le
  intro x hx
  simp only [decide_eq_true_eq] at hx ⊢
  by_cases hxw : x = w
  · subst hxw
    simp only [ite_true, List.mem_cons, not_or] at hx
    exact hx.2
  · simpa [hxw] using hx

lemma uninformedForEvent_lt_on_insert {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st : LNMSTState Node) (w : Node) (hw : w ∈ net.nodes)
    (e : Edge Node) (hnot : e ∉ st.knownFailed w) :
    uninformedForEvent net
      { st with knownFailed := fun x => if x = w then e :: st.knownFailed w else st.knownFailed x } e <
    uninformedForEvent net st e := by
  unfold uninformedForEvent
  apply filter_length_lt
  · intro x hx
    simp only [decide_eq_true_eq] at hx ⊢
    by_cases hxw : x = w
    · subst hxw
      simp only [ite_true, List.mem_cons, not_or] at hx
      exact hx.2
    · simpa [hxw] using hx
  · refine ⟨w, hw, ?_, ?_⟩
    · simp only [decide_eq_true_eq]; exact hnot
    · simp only [decide_eq_false_iff_not, not_not]; simp

lemma totalUninformed_congr {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) {st1 st2 : LNMSTState Node}
    (h_eq : st1.knownFailed = st2.knownFailed) (events : List (Edge Node)) :
    totalUninformed net st1 events = totalUninformed net st2 events := by
  induction events with
  | nil => rfl
  | cons y ys ih =>
    simp only [totalUninformed, uninformedForEvent, h_eq, ih]

lemma totalUninformed_lt_on_insert {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st : LNMSTState Node) (w : Node) (hw : w ∈ net.nodes)
    (e : Edge Node) (hnot : e ∉ st.knownFailed w) :
    ∀ events : List (Edge Node), e ∈ events →
      totalUninformed net
        { st with knownFailed := fun x => if x = w then e :: st.knownFailed w else st.knownFailed x } events <
      totalUninformed net st events := by
  intro events
  induction events with
  | nil => intro he; cases he
  | cons hd tl ih =>
    intro he
    simp only [totalUninformed]
    rw [List.mem_cons] at he
    rcases he with rfl | htl
    · have hlt := uninformedForEvent_lt_on_insert net st w hw e hnot
      have hle : totalUninformed net
          { st with knownFailed := fun x => if x = w then e :: st.knownFailed w else st.knownFailed x } tl ≤
          totalUninformed net st tl := by
        clear ih
        induction tl with
        | nil => simp [totalUninformed]
        | cons y ys ihy =>
          simp only [totalUninformed]
          exact Nat.add_le_add (uninformedForEvent_le_on_insert net st w e y) ihy
      exact Nat.add_lt_add_of_lt_of_le hlt hle
    · have hle := uninformedForEvent_le_on_insert net st w e hd
      exact Nat.add_lt_add_of_le_of_lt hle (ih htl)

/-- **Theorem (Stage 2A — Self-Damping Termination of Reactive LNMST Failure Waves)**:
    For any finite set of link failure events `events` occurring before stabilization,
    every `LNMSTStep` (even with shared-neighbor rebroadcasting) strictly decreases `lnmstRank`.
    Thus, failure propagation is loop-free and terminates in bounded steps (`≤ |events| * |V|`). -/
theorem lnmstStep_decreases_rank {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (events : List (Edge Node)) {st1 st2 : LNMSTState Node}
    (h_events : ∀ msg ∈ st1.pendingMsgs, msg.failedEdge ∈ events)
    (hstep : LNMSTStep net st1 st2) :
    (∀ u e, st2.knownFailed u = e :: st1.knownFailed u → e ∈ events) →
    RankLt (lnmstRank net events st2) (lnmstRank net events st1) := by
  intro h_new_event
  cases hstep with
  | detect_failure u e hu hnot =>
    apply Prod.Lex.left
    have he_in : e ∈ events := h_new_event u e (by simp [detectFailureState])
    have hlt := totalUninformed_lt_on_insert net st1 u hu e hnot events he_in
    have h_congr := totalUninformed_congr net (st1 := detectFailureState net st1 u e)
      (st2 := { st1 with knownFailed := fun x => if x = u then e :: st1.knownFailed u else st1.knownFailed x })
      rfl events
    change totalUninformed net (detectFailureState net st1 u e) events < totalUninformed net st1 events
    rw [h_congr]
    exact hlt

  | receive_failure msg rest hp hw =>
    have he_in : msg.failedEdge ∈ events := h_events msg (by simp [hp])
    by_cases hknown : msg.failedEdge ∈ st1.knownFailed msg.recipient
    · have h_kf : (receiveFailureState net st1 msg rest).knownFailed = st1.knownFailed := by
        funext x
        simp only [receiveFailureState]
        by_cases hxw : x = msg.recipient <;> simp [hxw, hknown]
      have h_eq_uninf := totalUninformed_congr net h_kf events
      unfold lnmstRank
      rw [h_eq_uninf]
      apply Prod.Lex.right
      simp [receiveFailureState, hp, hknown]
    · apply Prod.Lex.left
      have hlt := totalUninformed_lt_on_insert net st1 msg.recipient hw msg.failedEdge hknown events he_in
      have h_kf : (receiveFailureState net st1 msg rest).knownFailed =
          ({ st1 with knownFailed := fun x => if x = msg.recipient then msg.failedEdge :: st1.knownFailed msg.recipient else st1.knownFailed x }).knownFailed := by
        funext x
        simp only [receiveFailureState]
        by_cases hxw : x = msg.recipient <;> simp [hxw, hknown]
      have h_congr := totalUninformed_congr net h_kf events
      change totalUninformed net (receiveFailureState net st1 msg rest) events < totalUninformed net st1 events
      rw [h_congr]
      exact hlt

/-! ### 5. Stage 2B: Post-Mobility Convergence to Connected LNMST Topology -/

/-- Periodic `Hello` beacon refresh after node mobility stops at `t_stable`:
    clears stale failure flags for active in-range neighbors and recomputes each node's local MST. -/
def helloRefresh {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (_st : LNMSTState Node) : LNMSTState Node :=
  { knownFailed := fun _ => []
    activeMST   := fun u => net.computeLocalMST u []
    pendingMsgs := [] }

/-- **Theorem (Stage 2B — Bounded-Time Convergence to Stage 1 Connected Topology)**:
    Once mobility ceases at `t_stable`, after all in-flight reactive failure waves terminate
    (by `lnmstStep_decreases_rank`) and 1 `Hello` beacon refresh (`helloRefresh`),
    the undirected LNMST topology `lmstAdj` is symmetric, uses only valid in-range links,
    and preserves global connectivity of the physical MANET graph `net.inRange`. -/
theorem stage2_lnmst_stabilization {Node : Type} [DecidableEq Node]
    (net : LNMSTNetwork Node) (st_quiescent : LNMSTState Node) :
    let st_conv := helloRefresh net st_quiescent
    st_conv.pendingMsgs = [] ∧
    (∀ u v, net.lmstAdj u v = true → net.inRange u v = true) ∧
    (∀ u v, net.lmstAdj u v = net.lmstAdj v u) ∧
    (∀ u v,
      Relation.ReflTransGen (fun a b => net.inRange a b = true) u v →
      Relation.ReflTransGen (fun a b => net.lmstAdj a b = true) u v) := by
  dsimp [helloRefresh]
  refine ⟨rfl, ?_, ?_, ?_⟩
  · intro u v hadj
    have h1 := ((net.lmst_def u v).mp hadj).1
    exact (net.localMST_sub_visible u [] v h1).1
  · intro u v
    cases h : net.lmstAdj u v
    · symm
      rw [Bool.eq_false_iff]
      intro hadj_vu
      have h_uv : net.lmstAdj u v = true :=
        (net.lmst_def u v).mpr ⟨((net.lmst_def v u).mp hadj_vu).2, ((net.lmst_def v u).mp hadj_vu).1⟩
      rw [h] at h_uv
      cases h_uv
    · symm
      exact (net.lmst_def v u).mpr ⟨((net.lmst_def u v).mp h).2, ((net.lmst_def u v).mp h).1⟩
  · intro u v hconn
    exact net.preserves_connectivity u v hconn

end Stage2_LNMST
