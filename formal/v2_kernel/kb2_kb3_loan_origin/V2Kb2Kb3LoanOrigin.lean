/-
  V2 Kernel Design-Time Proof — KB2 / KB3: Unified Loan, Place Overlap & Origin Set
  =================================================================================
  Models the core KB2 / KB3 ownership-graph calculus from:
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2, KB2/KB3)
    - docs/proposals/loan-kernel-calculus.md (K1, K3, K4, K10)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb2Kb3LoanOrigin

/-- Arbitrary-depth place: root binding ID + list of field projection indices. -/
structure Place where
  root : Nat
  fields : List Nat
  deriving DecidableEq, Repr

/-- `isPrefix p q` holds iff field path `p` is a prefix of field path `q`. -/
def isPrefix : List Nat → List Nat → Bool
  | [], _ => true
  | _ :: _, [] => false
  | x :: xs, y :: ys => (x == y) && isPrefix xs ys

/-- Two places overlap iff they share a root and one field path is a prefix of the other. -/
def placesOverlap (p q : Place) : Bool :=
  (p.root == q.root) && (isPrefix p.fields q.fields || isPrefix q.fields p.fields)

inductive LoanKind where
  | shared
  | exclusive
  deriving DecidableEq, Repr

inductive AccessKind where
  | read
  | write
  | move
  | drop
  deriving DecidableEq, Repr

/-- K1 compatibility matrix: Shared allows Read only; Exclusive conflicts with all accesses. -/
def accessConflicts : AccessKind → LoanKind → Bool
  | .read, .shared => false
  | _, _ => true

/-- Abstract loan node in the ownership graph. -/
structure Loan where
  id : Nat
  place : Place
  kind : LoanKind
  deriving DecidableEq, Repr

/-- Origin = finite set of loan IDs (represented as `List Nat` with membership semantics). -/
abbrev Origin := List Nat

def originJoin (o1 o2 : Origin) : Origin := o1 ++ o2

def originSub (o1 o2 : Origin) : Prop := ∀ l, l ∈ o1 → l ∈ o2

/-- Holder liveness (K3 + K3-observable): a holder is alive if still used OR has observable deinit. -/
def holderAlive (usedLater : Bool) (observableDeinit : Bool) : Bool :=
  usedLater || observableDeinit

/-- A loan `l` is live if at least one alive holder carries `l` in its origin. -/
def loanLive (holders : List (Bool × Bool × Origin)) (lid : Nat) : Prop :=
  ∃ h ∈ holders, holderAlive h.1 h.2.1 = true ∧ lid ∈ h.2.2

-- ============================================================================
-- Theorem 1–4: Arbitrary-depth Place overlap algebra (structural induction)
-- ============================================================================

theorem isPrefix_refl (xs : List Nat) : isPrefix xs xs = true := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp [isPrefix, ih]

theorem placesOverlap_refl (p : Place) : placesOverlap p p = true := by
  simp [placesOverlap, isPrefix_refl]

theorem placesOverlap_symm (p q : Place) : placesOverlap p q = placesOverlap q p := by
  unfold placesOverlap
  cases h : (p.root == q.root)
  · have h' : (q.root == p.root) = false := by
      cases hq : (q.root == p.root)
      · rfl
      · have heq : q.root = p.root := beq_iff_eq.mp hq
        rw [heq] at h
        simp at h
    simp [h']
  · have heq : p.root = q.root := beq_iff_eq.mp h
    rw [heq]
    simp [Bool.or_comm]

theorem placesOverlap_root_disjoint (p q : Place) (hne : p.root ≠ q.root) :
    placesOverlap p q = false := by
  unfold placesOverlap
  have h : (p.root == q.root) = false := beq_false_of_ne hne
  simp [h]

/-- Sibling fields at the same depth with distinct field IDs are disjoint for ANY deeper suffixes. -/
theorem placesOverlap_sibling_disjoint (r f1 f2 : Nat) (s1 s2 : List Nat) (hne : f1 ≠ f2) :
    placesOverlap ⟨r, f1 :: s1⟩ ⟨r, f2 :: s2⟩ = false := by
  unfold placesOverlap isPrefix
  have h1 : (f1 == f2) = false := beq_false_of_ne hne
  have h2 : (f2 == f1) = false := beq_false_of_ne (Ne.symm hne)
  simp [h1, h2]

-- ============================================================================
-- Theorem 5–6: K1 access conflict matrix & monotonicity
-- ============================================================================

theorem accessConflicts_exclusive_always (a : AccessKind) :
    accessConflicts a .exclusive = true := by
  cases a <;> rfl

theorem accessConflicts_monotone (a : AccessKind) :
    accessConflicts a .shared = true → accessConflicts a .exclusive = true := by
  intro _
  exact accessConflicts_exclusive_always a

-- ============================================================================
-- Theorem 7–8: Origin join monotonicity & fixed-point inflation
-- ============================================================================

theorem originJoin_upper_bounds (o1 o2 : Origin) :
    originSub o1 (originJoin o1 o2) ∧ originSub o2 (originJoin o1 o2) := by
  constructor
  · intro l hl
    exact List.mem_append_left o2 hl
  · intro l hl
    exact List.mem_append_right o1 hl

/-- Monotone CFG fixed-point step `o ↦ originJoin o delta` is always inflationary:
    no loan learned on an earlier branch/iteration is ever dropped. -/
theorem originJoin_inflationary (o delta : Origin) :
    originSub o (originJoin o delta) :=
  (originJoin_upper_bounds o delta).1

-- ============================================================================
-- Theorem 9: K3 observable-deinit holder keeps every loan in its origin live
-- ============================================================================

theorem observable_holder_keeps_origin_live
    (holders : List (Bool × Bool × Origin)) (usedLater : Bool) (orig : Origin) (lid : Nat)
    (hmem : (usedLater, true, orig) ∈ holders) (hl : lid ∈ orig) :
    loanLive holders lid := by
  refine ⟨(usedLater, true, orig), hmem, ?_, hl⟩
  simp [holderAlive]

-- ============================================================================
-- Theorem 10–15: Prefix order algebra, origin join LUB, and holder monotonicity
-- ============================================================================

theorem isPrefix_trans (xs ys zs : List Nat)
    (hxy : isPrefix xs ys = true) (hyz : isPrefix ys zs = true) :
    isPrefix xs zs = true := by
  induction xs generalizing ys zs with
  | nil => rfl
  | cons x xs ih =>
    cases ys with
    | nil => simp [isPrefix] at hxy
    | cons y ys =>
      cases zs with
      | nil => simp [isPrefix] at hyz
      | cons z zs =>
        simp only [isPrefix, Bool.and_eq_true, beq_iff_eq] at hxy hyz ⊢
        exact ⟨hxy.1.trans hyz.1, ih ys zs hxy.2 hyz.2⟩

theorem isPrefix_antisymm (xs ys : List Nat)
    (hxy : isPrefix xs ys = true) (hyx : isPrefix ys xs = true) :
    xs = ys := by
  induction xs generalizing ys with
  | nil =>
    cases ys with
    | nil => rfl
    | cons _ _ => simp [isPrefix] at hyx
  | cons x xs ih =>
    cases ys with
    | nil => simp [isPrefix] at hxy
    | cons y ys =>
      simp only [isPrefix, Bool.and_eq_true, beq_iff_eq] at hxy hyx
      rw [hxy.1, ih ys hxy.2 hyx.2]

theorem originSub_refl (o : Origin) : originSub o o :=
  fun _ h => h

theorem originSub_trans (o1 o2 o3 : Origin)
    (h12 : originSub o1 o2) (h23 : originSub o2 o3) :
    originSub o1 o3 :=
  fun l hl => h23 l (h12 l hl)

theorem originJoin_lub (o1 o2 o3 : Origin)
    (h1 : originSub o1 o3) (h2 : originSub o2 o3) :
    originSub (originJoin o1 o2) o3 := by
  intro l hl
  rcases List.mem_append.mp hl with hl1 | hl2
  · exact h1 l hl1
  · exact h2 l hl2

theorem loanLive_mono_holders (hs1 hs2 : List (Bool × Bool × Origin)) (lid : Nat)
    (hsub : ∀ h ∈ hs1, h ∈ hs2) (hlive : loanLive hs1 lid) :
    loanLive hs2 lid := by
  rcases hlive with ⟨h, hmem, halive, horig⟩
  exact ⟨h, hsub h hmem, halive, horig⟩

-- ============================================================================
-- Theorem 16–21: Whole-root dominance, origin join laws & `loan::write_error`
-- ============================================================================

theorem placesOverlap_whole_left (r : Nat) (fs : List Nat) :
    placesOverlap ⟨r, []⟩ ⟨r, fs⟩ = true := by
  simp [placesOverlap, isPrefix]

theorem placesOverlap_whole_right (r : Nat) (fs : List Nat) :
    placesOverlap ⟨r, fs⟩ ⟨r, []⟩ = true := by
  rw [placesOverlap_symm]
  exact placesOverlap_whole_left r fs

theorem originJoin_comm_mem (o1 o2 : Origin) (l : Nat) :
    l ∈ originJoin o1 o2 ↔ l ∈ originJoin o2 o1 := by
  simp [originJoin, List.mem_append, Or.comm]

theorem originJoin_assoc_mem (o1 o2 o3 : Origin) (l : Nat) :
    l ∈ originJoin (originJoin o1 o2) o3 ↔ l ∈ originJoin o1 (originJoin o2 o3) := by
  simp [originJoin, List.append_assoc]

inductive RootKind where
  | owned
  | shared
  | exclusive
  | captured
  deriving DecidableEq, Repr

inductive FieldAccessKind where
  | inline
  | payload
  | readOnly
  deriving DecidableEq, Repr

inductive WriteErr where
  | loanImmutable
  | immutableCapture
  deriving DecidableEq, Repr

/-- Static writability rule (`ownership::loan::write_error`). -/
def staticWriteError (root : RootKind) (mutable : Bool)
    (hasElement : Bool) (receiver : Bool) (field : Option FieldAccessKind) : Option WriteErr :=
  let outerWritable :=
    if hasElement then true
    else
      match field with
      | none => if receiver then true else mutable
      | some .inline => mutable
      | some .payload => true
      | some .readOnly => false
  if !outerWritable || root == .shared then
    some .loanImmutable
  else if root == .captured then
    some .immutableCapture
  else
    none

theorem writeError_shared_always_immutable (mutable hasElement receiver : Bool)
    (field : Option FieldAccessKind) :
    staticWriteError .shared mutable hasElement receiver field = some .loanImmutable := by
  cases hasElement
  · cases field with
    | none => cases receiver <;> cases mutable <;> rfl
    | some f => cases f <;> cases receiver <;> cases mutable <;> rfl
  · rfl

theorem writeError_readonly_field_always_immutable (root : RootKind) (mutable receiver : Bool) :
    staticWriteError root mutable false receiver (some .readOnly) = some .loanImmutable := by
  cases root <;> cases mutable <;> cases receiver <;> rfl

theorem writeError_element_overrides_mutability_and_readonly
    (root : RootKind) (mutable receiver : Bool) (field : Option FieldAccessKind) :
    staticWriteError root mutable true receiver field =
      match root with
      | .shared => some .loanImmutable
      | .captured => some .immutableCapture
      | .owned | .exclusive => none := by
  cases root <;> rfl

-- ============================================================================
-- Theorem 22–27: Recursive field-step congruence, conflict & writability laws
-- ============================================================================

theorem placesOverlap_cons_same_field (r f : Nat) (s1 s2 : List Nat) :
    placesOverlap ⟨r, f :: s1⟩ ⟨r, f :: s2⟩ = placesOverlap ⟨r, s1⟩ ⟨r, s2⟩ := by
  simp [placesOverlap, isPrefix]

theorem accessConflicts_shared_iff_not_read (a : AccessKind) :
    accessConflicts a .shared = true ↔ a ≠ .read := by
  cases a <;> decide

theorem holderAlive_false_iff (u obs : Bool) :
    holderAlive u obs = false ↔ u = false ∧ obs = false := by
  cases u <;> cases obs <;> decide

theorem loanLive_nil_false (lid : Nat) : ¬ loanLive [] lid := by
  intro ⟨_, hmem, _, _⟩
  cases hmem

theorem writeError_owned_or_exclusive_receiver_whole_ok (mutable : Bool) :
    staticWriteError .owned mutable false true none = none ∧
    staticWriteError .exclusive mutable false true none = none := by
  cases mutable <;> exact ⟨rfl, rfl⟩

theorem writeError_payload_field_ignores_mutability (mutable receiver : Bool) :
    staticWriteError .owned mutable false receiver (some .payload) = none ∧
    staticWriteError .exclusive mutable false receiver (some .payload) = none := by
  cases mutable <;> cases receiver <;> exact ⟨rfl, rfl⟩

end V2Kb2Kb3LoanOrigin
