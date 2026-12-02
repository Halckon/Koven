/-!
F6 Slice 73 (`SPEC-0575`): `lang-lsp/scope_query` best-expression strict partial order,
span bounds/containment guards, and backward generic angle-bracket depth stepping.

Evidence level: `proved (model, unbounded)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspScopeQuery

def replaceSpanBoundsValid (start stop textLen : Nat) : Bool :=
  decide (start ≤ stop ∧ stop ≤ textLen)

def spanContainsOffset (start stop offset : Nat) : Bool :=
  decide (start ≤ offset ∧ offset ≤ stop)

def shouldReplaceBestExpr (best : Option (Bool × Nat)) (exactStart : Bool) (len : Nat) : Bool :=
  match best with
  | none => true
  | some (bestExact, bestLen) =>
      (exactStart && !bestExact) || (exactStart == bestExact && decide (len > bestLen))

inductive AngleScanToken where
  | greater
  | less
  | allowedInner
  | disallowed
  deriving DecidableEq, Repr

def stepAngleBrackets (depth : Nat) (tok : AngleScanToken) : Option Nat :=
  match tok with
  | .greater => some (depth + 1)
  | .less => some (depth - 1)
  | .allowedInner => some depth
  | .disallowed => none

/-- Theorem 1 (unbounded): `shouldReplaceBestExpr` is irreflexive on `some (e, l)`. -/
theorem bestExpr_irrefl (e : Bool) (l : Nat) :
    shouldReplaceBestExpr (some (e, l)) e l = false := by
  cases e <;> simp [shouldReplaceBestExpr]

/-- Theorem 2 (unbounded): `shouldReplaceBestExpr` is transitive on `some` states. -/
theorem bestExpr_trans (e1 e2 e3 : Bool) (l1 l2 l3 : Nat)
    (h1 : shouldReplaceBestExpr (some (e1, l1)) e2 l2 = true)
    (h2 : shouldReplaceBestExpr (some (e2, l2)) e3 l3 = true) :
    shouldReplaceBestExpr (some (e1, l1)) e3 l3 = true := by
  cases e1 <;> cases e2 <;> cases e3 <;>
    simp [shouldReplaceBestExpr] at h1 h2 ⊢ <;> omega

/-- Theorem 3 (unbounded): an exact-start match strictly beats any non-exact-start match
regardless of span length. -/
theorem bestExpr_exact_precedence (l1 l2 : Nat) :
    shouldReplaceBestExpr (some (false, l1)) true l2 = true ∧
    shouldReplaceBestExpr (some (true, l1)) false l2 = false := by
  simp [shouldReplaceBestExpr]

/-- Theorem 4 (unbounded): valid span bounds + offset containment guarantees `offset ≤ textLen`. -/
theorem validBounds_and_contains_le_textLen (start stop textLen offset : Nat)
    (hb : replaceSpanBoundsValid start stop textLen = true)
    (hc : spanContainsOffset start stop offset = true) :
    offset ≤ textLen := by
  simp only [replaceSpanBoundsValid, spanContainsOffset, decide_eq_true_eq] at hb hc
  omega

/-- Theorem 5 (unbounded): stepping backward across `>` then `<` cancels for any depth `d`. -/
theorem stepAngleBrackets_cancel (d : Nat) :
    stepAngleBrackets d .greater = some (d + 1) ∧
    stepAngleBrackets (d + 1) .less = some d := by
  simp [stepAngleBrackets]

/-- Theorem 6 (unbounded): `.disallowed` always aborts angle-bracket scanning with `none`. -/
theorem stepAngleBrackets_disallowed_none (d : Nat) :
    stepAngleBrackets d .disallowed = none := by
  rfl

end F6LspScopeQuery
