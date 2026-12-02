/-!
F6 (`SPEC-0584`): `lang-cli-kernel/diagnostic_escape` source-name single-line escaping
length bounds and severity label bijection.

Evidence level: `proved (model, unbounded)` for Theorems 1–5;
`proved (model, complete finite domain)` for Theorem 6 (zero Mathlib, zero `sorry`).
-/

namespace F6CliDiagnosticEscape

inductive NameByte where
  | backslash
  | cr
  | lf
  | plain
  deriving DecidableEq, Repr

def isSpecial : NameByte → Bool
  | .plain => false
  | _ => true

def byteEscapedLen : NameByte → Nat
  | .plain => 1
  | _ => 2

def escapedLen : List NameByte → Nat
  | [] => 0
  | b :: rest => byteEscapedLen b + escapedLen rest

def hasSpecial : List NameByte → Bool
  | [] => false
  | b :: rest => isSpecial b || hasSpecial rest

def severityLabel (isError : Bool) : String :=
  if isError then "error" else "warning"

/-- Theorem 1 (unbounded): escaped length is always at least input length. -/
theorem escapedLen_ge_length : ∀ (xs : List NameByte), xs.length ≤ escapedLen xs
  | [] => Nat.le_refl 0
  | b :: rest => by
      have ih := escapedLen_ge_length rest
      cases b <;> simp only [escapedLen, byteEscapedLen, List.length_cons] <;> omega

/-- Theorem 2 (unbounded): escaped length never exceeds twice the input length. -/
theorem escapedLen_le_twice_length : ∀ (xs : List NameByte), escapedLen xs ≤ 2 * xs.length
  | [] => Nat.le_refl 0
  | b :: rest => by
      have ih := escapedLen_le_twice_length rest
      cases b <;> simp only [escapedLen, byteEscapedLen, List.length_cons] <;> omega

/-- Theorem 3 (unbounded): `escapedLen` is additive over list concatenation. -/
theorem escapedLen_append :
    ∀ (xs ys : List NameByte), escapedLen (xs ++ ys) = escapedLen xs + escapedLen ys
  | [], ys => by simp [escapedLen]
  | b :: rest, ys => by
      have ih := escapedLen_append rest ys
      simp [escapedLen, ih, Nat.add_assoc]

/-- Theorem 4 (unbounded): escaped length equals input length iff no special byte occurs. -/
theorem escapedLen_eq_length_iff_noSpecial :
    ∀ (xs : List NameByte), escapedLen xs = xs.length ↔ hasSpecial xs = false
  | [] => by simp [escapedLen, hasSpecial]
  | b :: rest => by
      have hge := escapedLen_ge_length rest
      have ih := escapedLen_eq_length_iff_noSpecial rest
      cases b <;> simp only [escapedLen, byteEscapedLen, hasSpecial, isSpecial, List.length_cons, Bool.false_or, Bool.true_or]
      · constructor
        · intro h; omega
        · intro h; cases h
      · constructor
        · intro h; omega
        · intro h; cases h
      · constructor
        · intro h; omega
        · intro h; cases h
      · constructor
        · intro h; exact ih.mp (by omega)
        · intro h; have := ih.mpr h; omega

/-- Theorem 5 (unbounded): empty input has escaped length 0. -/
theorem escapedLen_nil : escapedLen [] = 0 := rfl

/-- Theorem 6 (complete finite domain): `severityLabel` is injective on `Bool`. -/
theorem severityLabel_injective (a b : Bool) :
    severityLabel a = severityLabel b ↔ a = b := by
  cases a <;> cases b <;> decide

end F6CliDiagnosticEscape
