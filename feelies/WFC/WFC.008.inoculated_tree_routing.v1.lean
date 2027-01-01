import Mathlib.Data.List.Basic
import Mathlib.Order.Prod.Lex.Basic
import Mathlib.Order.WellFounded

namespace Stage4_InoculatedTreeRouting

/-! ### 1. Base-4 Branch, Bucket, and Sub-Branch Hierarchy -/

/-- A base-4 symbol in {0, 1, 2, 3}. -/
abbrev QuadDigit := Fin 4

/-- A Branch is a base-4 address prefix (root `""` is `[]` at Layer 0). -/
abbrev Branch := List QuadDigit

/-- Layer of a Branch is its prefix length (0 = root `""`, up to `L_max`). -/
def Branch.layer (b : Branch) : Nat := b.length

/-- A Bucket for Branch `b` holds designated representatives for its 4 child Sub-branches. -/
structure Bucket (Node : Type) where
  reps : QuadDigit → Option Node

/-- Local `DistributedDict` for node `u`: maps each ancestral Branch containing `u` to its Bucket. -/
structure DistributedDict (Node : Type) where
  myAddress : List QuadDigit
  buckets   : Branch → Option (Bucket Node)

/-- Local physical topology sub-graph ("Guru Knowledge") storing known physical next-hops/paths. -/
structure GuruKnowledge (Node : Type) where
  nextHopToward : Node → Node → Option Node
  hasValidPath  : Node → Node → Bool

/-! ### 2. Ascent Routing vs. Laminar Forest Routing State -/

inductive RoutingMode
  | AscentRouting
  | LaminarForestFallback
  deriving DecidableEq, Repr

/-- Combined ITR Packet carrying either an Ascent target or Laminar Forest DFS state. -/
structure ITRPacket (Node TreeId : Type) where
  mode         : RoutingMode
  currNode     : Node
  destAddr     : List QuadDigit
  destNode     : Node
  targetRep    : Option Node
  -- Laminar Forest Routing state (invoked on Guru Knowledge miss)
  currTree     : TreeId
  visitedTrees : List TreeId
  currentPath  : List Node
  remNodes     : Nat
  remTrees     : Nat
  higherTrees  : Nat

/-! ### 3. Longest Common Prefix (Shared Branch Depth) -/

def sharedPrefixLen : List QuadDigit → List QuadDigit → Nat
  | [], _ => 0
  | _, [] => 0
  | x :: xs, y :: ys =>
      if x = y then 1 + sharedPrefixLen xs ys else 0

theorem sharedPrefixLen_le_left (a b : List QuadDigit) :
    sharedPrefixLen a b ≤ a.length := by
  induction a generalizing b with
  | nil => simp [sharedPrefixLen]
  | cons x xs ih =>
    cases b with
    | nil => simp [sharedPrefixLen]
    | cons y ys =>
      simp only [sharedPrefixLen, List.length_cons]
      split
      · have := ih ys
        omega
      · exact Nat.zero_le _

/-! ### 4. Ascent Routing & Laminar Forest Fallback Transitions -/

/-- State of the Inoculated Tree Routing network. -/
structure ITRNetworkState (Node TreeId : Type) where
  addrOf        : Node → List QuadDigit
  dictOf        : Node → DistributedDict Node
  guruOf        : Node → GuruKnowledge Node
  branchToTree  : Branch → TreeId
  treeContains  : TreeId → Node → Bool

/-- Single transition step in Inoculated Tree Routing:
    1. `ascent_direct_delivery`: `currNode` has `destNode` in Guru Knowledge and delivers directly.
    2. `ascent_handoff`: `currNode` resolves the child Sub-branch representative `r` at shared
       layer `L`, finds a valid Guru Knowledge path to `r`, and advances toward `r` such that
       the next hop `v` enters a strictly deeper shared prefix with `destAddr` (or moves strictly
       closer along the resolved Guru Knowledge path to `r`).
    3. `fallback_to_laminar_forest`: Guru Knowledge has NO valid path from `currNode` to `r`;
       packet switches permanently from `AscentRouting` to `LaminarForestFallback` on the current
       Branch's Overlay Network (`currTree`). -/
inductive ITRStep {Node TreeId : Type} [DecidableEq Node] [DecidableEq TreeId]
    (L_max : Nat) (st : ITRNetworkState Node TreeId) :
    ITRPacket Node TreeId → Option (ITRPacket Node TreeId) → Prop

  -- 1. Direct delivery when destination is within Guru Knowledge
  | ascent_direct_delivery (pkt : ITRPacket Node TreeId) :
      pkt.mode = RoutingMode.AscentRouting →
      (st.guruOf pkt.currNode).hasValidPath pkt.currNode pkt.destNode = true →
      ITRStep L_max st pkt none

  -- 2. Primary Ascent Routing hand-off to a node strictly deeper in the destination's Branch
  | ascent_handoff (pkt : ITRPacket Node TreeId) (nextNode r : Node) :
      pkt.mode = RoutingMode.AscentRouting →
      (st.guruOf pkt.currNode).hasValidPath pkt.currNode pkt.destNode = false →
      (st.guruOf pkt.currNode).hasValidPath pkt.currNode r = true →
      (st.guruOf pkt.currNode).nextHopToward pkt.currNode r = some nextNode →
      sharedPrefixLen (st.addrOf pkt.currNode) pkt.destAddr <
        sharedPrefixLen (st.addrOf nextNode) pkt.destAddr →
      sharedPrefixLen (st.addrOf nextNode) pkt.destAddr ≤ L_max →
      ITRStep L_max st pkt (some {
        pkt with
        currNode  := nextNode
        targetRep := some r
      })

  -- 3. Guru Knowledge miss -> Fallback to Laminar Forest Routing (WFC 005)
  | fallback_to_laminar_forest (pkt : ITRPacket Node TreeId) (r : Node) (b : Branch) :
      pkt.mode = RoutingMode.AscentRouting →
      (st.guruOf pkt.currNode).hasValidPath pkt.currNode pkt.destNode = false →
      (st.guruOf pkt.currNode).hasValidPath pkt.currNode r = false →
      st.treeContains (st.branchToTree b) pkt.currNode = true →
      ITRStep L_max st pkt (some {
        pkt with
        mode        := RoutingMode.LaminarForestFallback
        targetRep   := some r
        currTree    := st.branchToTree b
        currentPath := [pkt.currNode]
      })

/-! ### 5. Unified Termination & Loop-Freedom Rank Combining Ascent + Laminar Forest -/

/-- Mode priority: Ascent Routing (1) strictly precedes Laminar Forest Fallback (0). -/
def modeWeight : RoutingMode → Nat
  | RoutingMode.AscentRouting         => 1
  | RoutingMode.LaminarForestFallback => 0

/-- Remaining prefix layers to climb before reaching `L_max`. -/
def remainingAscentLayers {Node TreeId : Type}
    (L_max : Nat) (st : ITRNetworkState Node TreeId) (pkt : ITRPacket Node TreeId) : Nat :=
  L_max - sharedPrefixLen (st.addrOf pkt.currNode) pkt.destAddr

/-- Combined 5-tuple lexicographic rank covering both Ascent Routing and Laminar Forest Routing:
    `(modeWeight, remainingAscentLayers, remTrees, higherTrees, remNodes)` -/
abbrev ITRRank := Nat × Nat × Nat × Nat × Nat

def itrRank {Node TreeId : Type}
    (L_max : Nat) (st : ITRNetworkState Node TreeId) (pkt : ITRPacket Node TreeId) : ITRRank :=
  ( modeWeight pkt.mode,
    remainingAscentLayers L_max st pkt,
    pkt.remTrees,
    pkt.higherTrees,
    pkt.remNodes )

def ITRRankLt : ITRRank → ITRRank → Prop :=
  Prod.Lex (· < ·) (Prod.Lex (· < ·) (Prod.Lex (· < ·) (Prod.Lex (· < ·) (· < ·))))

theorem wf_ITRRankLt : WellFounded ITRRankLt := by
  unfold ITRRankLt
  exact WellFounded.prod_lex Nat.lt_wfRel.wf
    (WellFounded.prod_lex Nat.lt_wfRel.wf
      (WellFounded.prod_lex Nat.lt_wfRel.wf
        (WellFounded.prod_lex Nat.lt_wfRel.wf Nat.lt_wfRel.wf)))

/-- **Theorem 4.1 (Ascent Routing Progress & Loop-Free Fallback to Laminar Forest)**:
    Every non-terminal `ITRStep` (whether advancing upward via Ascent Routing hand-off or
    transitioning to Laminar Forest Routing on a Guru Knowledge miss) strictly decreases
    the well-founded lexicographic measure `itrRank`.
    Combined with `Stage3_DynamicSystem.stage3_churn_loop_freedom`, the complete dual-mode
    Inoculated Tree Routing protocol is unconditionally loop-free. -/
theorem itrStep_decreases_rank {Node TreeId : Type} [DecidableEq Node] [DecidableEq TreeId]
    (L_max : Nat) (st : ITRNetworkState Node TreeId)
    {pkt1 pkt2 : ITRPacket Node TreeId}
    (hstep : ITRStep L_max st pkt1 (some pkt2)) :
    ITRRankLt (itrRank L_max st pkt2) (itrRank L_max st pkt1) := by
  cases hstep with
  | ascent_handoff nextNode r hmode _ _ _ h_deeper h_bound =>
    apply Prod.Lex.right
    apply Prod.Lex.left
    unfold remainingAscentLayers
    simp only
    omega

  | fallback_to_laminar_forest r b hmode _ _ _ =>
    apply Prod.Lex.left
    simp [modeWeight, hmode]

end Stage4_InoculatedTreeRouting
