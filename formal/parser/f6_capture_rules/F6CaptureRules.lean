/-!
# F6 Slice 37: Ownership Capture Rules, Span Containment & Transferability Semilattice Kernel

Zero-Mathlib Lean 4 (`v4.14.0`) model mirroring
`crates/lang-frontend/src/ownership_checking/capture_rules_kernel.rs`.
-/

namespace F6CaptureRules

inductive Transferability where
  | transferable
  | notTransferable
  | unknown
  | error
  deriving DecidableEq, Repr

def combine : Transferability → Transferability → Transferability
  | .error, _ => .error
  | _, .error => .error
  | .unknown, _ => .unknown
  | _, .unknown => .unknown
  | .notTransferable, _ => .notTransferable
  | _, .notTransferable => .notTransferable
  | .transferable, .transferable => .transferable

def rank : Transferability → Nat
  | .transferable => 0
  | .notTransferable => 1
  | .unknown => 2
  | .error => 3

structure SpanBounds where
  source : Nat
  startPos : Nat
  endPos : Nat
  deriving DecidableEq, Repr

def spanBoundsContain (outer inner : SpanBounds) : Prop :=
  outer.source = inner.source ∧ outer.startPos ≤ inner.startPos ∧ inner.endPos ≤ outer.endPos

def scopeChainContainsAux (parent : Nat → Option Nat) (target : Nat) : Nat → Nat → Bool
  | 0, _ => false
  | fuel + 1, cur =>
      if cur == target then
        true
      else
        match parent cur with
        | some p => if p < cur then scopeChainContainsAux parent target fuel p else false
        | none => false

def scopeChainContains (parent : Nat → Option Nat) (start target : Nat) : Bool :=
  scopeChainContainsAux parent target (start + 1) start

def chainFrom (parent : Nat → Option Nat) : Nat → Nat → List Nat
  | 0, _ => []
  | fuel + 1, cur =>
      cur :: match parent cur with
             | some p => if p < cur then chainFrom parent fuel p else []
             | none => []

/-- Theorem 1 (`unbounded`): `spanBoundsContain` is a partial order (reflexive, transitive,
    antisymmetric) on spans with identical source identity. -/
theorem spanBoundsContain_partial_order (a b c : SpanBounds) :
    spanBoundsContain a a ∧
    (spanBoundsContain a b → spanBoundsContain b c → spanBoundsContain a c) ∧
    (spanBoundsContain a b → spanBoundsContain b a → a = b) := by
  refine ⟨⟨rfl, Nat.le_refl _, Nat.le_refl _⟩, ?_, ?_⟩
  · rintro ⟨hs1, h1, h2⟩ ⟨hs2, h3, h4⟩
    exact ⟨hs1.trans hs2, Nat.le_trans h1 h3, Nat.le_trans h4 h2⟩
  · rintro ⟨hs1, h1, h2⟩ ⟨_, h3, h4⟩
    cases a; cases b
    simp only [SpanBounds.mk.injEq] at *
    exact ⟨hs1, by omega, by omega⟩

theorem scopeChainContainsAux_iff_mem (parent : Nat → Option Nat) (target : Nat) :
    ∀ fuel cur,
      scopeChainContainsAux parent target fuel cur = true ↔ target ∈ chainFrom parent fuel cur
  | 0, _ => by simp [scopeChainContainsAux, chainFrom]
  | fuel + 1, cur => by
      simp only [scopeChainContainsAux, chainFrom, List.mem_cons]
      by_cases heq : cur = target
      · subst heq; simp
      · have hbf : (cur == target) = false := beq_false_of_ne heq
        simp only [hbf, Bool.false_eq_true, ↓reduceIte]
        cases hp : parent cur with
        | none =>
            have hne : target ≠ cur := fun h => heq h.symm
            simp [hne]
        | some p =>
            by_cases hlt : p < cur
            · have hne : target ≠ cur := fun h => heq h.symm
              simp only [hlt, ↓reduceIte, hne, false_or]
              exact scopeChainContainsAux_iff_mem parent target fuel p
            · have hne : target ≠ cur := fun h => heq h.symm
              simp [hlt, hne]

/-- Theorem 2 (`unbounded`): `scopeChainContains` is reflexive and exact with respect to
    membership in the strictly-decreasing ancestor chain from `start`. -/
theorem scopeChainContains_sound_and_reflexive
    (parent : Nat → Option Nat) (start target : Nat) :
    scopeChainContains parent start start = true ∧
    (scopeChainContains parent start target = true ↔ target ∈ chainFrom parent (start + 1) start) := by
  refine ⟨by simp [scopeChainContains, scopeChainContainsAux], ?_⟩
  exact scopeChainContainsAux_iff_mem parent target (start + 1) start

theorem chainFrom_le_start (parent : Nat → Option Nat) :
    ∀ fuel cur x, x ∈ chainFrom parent fuel cur → x ≤ cur
  | 0, _, _, hx => by cases hx
  | fuel + 1, cur, x, hx => by
      simp only [chainFrom, List.mem_cons] at hx
      rcases hx with rfl | hxRest
      · exact Nat.le_refl _
      · cases hp : parent cur with
        | none => simp [hp] at hxRest
        | some p =>
            simp only [hp] at hxRest
            by_cases hlt : p < cur
            · simp only [hlt, ↓reduceIte] at hxRest
              have hle := chainFrom_le_start parent fuel p x hxRest
              omega
            · simp [hlt] at hxRest

/-- Theorem 3 (`unbounded`): Any ancestor found by `scopeChainContains` satisfies `target ≤ start`,
    guaranteeing antisymmetry on strictly-decreasing lexical scope trees. -/
theorem scopeChainContains_strict_upper_bound
    (parent : Nat → Option Nat) (start target : Nat)
    (h : scopeChainContains parent start target = true) : target ≤ start := by
  have hmem := (scopeChainContainsAux_iff_mem parent target (start + 1) start).mp h
  exact chainFrom_le_start parent (start + 1) start target hmem

/-- Theorem 4 (`complete finite domain`): `combine` forms a commutative, associative, idempotent
    semilattice on `Transferability`. -/
theorem combine_comm_assoc_idem (a b c : Transferability) :
    combine a b = combine b a ∧
    combine (combine a b) c = combine a (combine b c) ∧
    combine a a = a := by
  cases a <;> cases b <;> cases c <;> decide

/-- Theorem 5 (`complete finite domain`): `transferable` is the two-sided identity and `error`
    is the two-sided absorbing element of `combine`. -/
theorem combine_identity_and_absorbing (a : Transferability) :
    combine .transferable a = a ∧
    combine a .transferable = a ∧
    combine .error a = .error ∧
    combine a .error = .error := by
  cases a <;> decide

/-- Theorem 6 (`complete finite domain`): Under `transferable < notTransferable < unknown < error`,
    `combine` computes the exact maximum severity rank. -/
theorem combine_eq_max_rank (a b : Transferability) :
    rank (combine a b) = max (rank a) (rank b) := by
  cases a <;> cases b <;> decide

end F6CaptureRules
