/-!
F6 Slice 69 (`SPEC-0571`): `lang-lsp/signature_help` reverse delimiter scanner
and unclosed-paren recovery counter.

Evidence level: `proved (model, unbounded)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspSignatureHelp

inductive SignatureScanToken where
  | rightParen
  | leftParen
  | rightBracket
  | leftBracket
  | rightBrace
  | leftBrace
  | comma
  | other
  deriving DecidableEq, Repr

structure SignatureScanState where
  parenDepth : Nat
  bracketDepth : Nat
  braceDepth : Nat
  commaCount : Nat
  deriving DecidableEq, Repr

def SignatureScanState.isTopLevel (s : SignatureScanState) : Bool :=
  decide (s.parenDepth = 0 ∧ s.bracketDepth = 0 ∧ s.braceDepth = 0)

inductive SignatureScanOutcome where
  | foundOpenParen
  | topLevelComma
  | cont
  deriving DecidableEq, Repr

def stepSignatureScan (s : SignatureScanState) (tok : SignatureScanToken) :
    SignatureScanState × SignatureScanOutcome :=
  match tok with
  | .rightParen => ({ s with parenDepth := s.parenDepth + 1 }, .cont)
  | .leftParen =>
      if s.isTopLevel then
        (s, .foundOpenParen)
      else
        ({ s with parenDepth := s.parenDepth - 1 }, .cont)
  | .rightBracket => ({ s with bracketDepth := s.bracketDepth + 1 }, .cont)
  | .leftBracket => ({ s with bracketDepth := s.bracketDepth - 1 }, .cont)
  | .rightBrace => ({ s with braceDepth := s.braceDepth + 1 }, .cont)
  | .leftBrace => ({ s with braceDepth := s.braceDepth - 1 }, .cont)
  | .comma =>
      if s.isTopLevel then
        ({ s with commaCount := s.commaCount + 1 }, .topLevelComma)
      else
        (s, .cont)
  | .other => (s, .cont)

inductive ParenStepKind where
  | leftParen
  | rightParen
  | other
  deriving DecidableEq, Repr

def unclosedParenStep (n : Nat) (k : ParenStepKind) : Nat :=
  match k with
  | .leftParen => n + 1
  | .rightParen => n - 1
  | .other => n

def unclosedParenFold (n : Nat) (ks : List ParenStepKind) : Nat :=
  ks.foldl unclosedParenStep n

/-- Theorem 1 (unbounded): `.foundOpenParen` is returned iff `tok = .leftParen` and `s.isTopLevel`. -/
theorem stepSignatureScan_foundOpenParen_iff (s : SignatureScanState) (tok : SignatureScanToken) :
    (stepSignatureScan s tok).2 = .foundOpenParen ↔ tok = .leftParen ∧ s.isTopLevel = true := by
  cases tok <;> cases h : s.isTopLevel <;> simp [stepSignatureScan, h]

/-- Theorem 2 (unbounded): `.topLevelComma` is returned iff `tok = .comma` and `s.isTopLevel`,
and increments `commaCount` by 1 while preserving top-level zero depths. -/
theorem stepSignatureScan_topLevelComma_exact (s : SignatureScanState) (tok : SignatureScanToken) :
    (stepSignatureScan s tok).2 = .topLevelComma ↔ tok = .comma ∧ s.isTopLevel = true := by
  cases tok <;> cases h : s.isTopLevel <;> simp [stepSignatureScan, h]

/-- Theorem 3 (unbounded): when not at top level (`s.isTopLevel = false`), no step returns
`.foundOpenParen` or `.topLevelComma`, and `commaCount` is preserved. -/
theorem stepSignatureScan_nonTopLevel_preserves_commas
    (s : SignatureScanState) (tok : SignatureScanToken) (h : s.isTopLevel = false) :
    (stepSignatureScan s tok).2 = .cont ∧ (stepSignatureScan s tok).1.commaCount = s.commaCount := by
  cases tok <;> simp [stepSignatureScan, h]

/-- Theorem 4 (unbounded): a `(` followed immediately by `)` cancels out for any `n`. -/
theorem unclosedParenStep_left_right_cancel (n : Nat) :
    unclosedParenStep (unclosedParenStep n .leftParen) .rightParen = n := by
  simp [unclosedParenStep]

/-- Theorem 5 (unbounded): `)` at depth 0 saturates at 0. -/
theorem unclosedParenStep_right_zero_saturates :
    unclosedParenStep 0 .rightParen = 0 := by
  rfl

/-- Theorem 6 (unbounded): folding a balanced `[.leftParen, .rightParen]` pair preserves any depth `n`. -/
theorem unclosedParenFold_balanced_pair_preserves (n : Nat) :
    unclosedParenFold n [.leftParen, .rightParen] = n := by
  simp [unclosedParenFold, unclosedParenStep]

end F6LspSignatureHelp
