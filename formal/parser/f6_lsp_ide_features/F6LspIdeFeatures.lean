/-!
F6 (`SPEC-0579`): `lang-lsp/ide_features` range-containment endpoints,
type-formatting depth cutoff, and declaration-header scanner state machine.

Evidence level: `proved (model, unbounded)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspIdeFeatures

def posLe (a b : Nat × Nat) : Bool :=
  decide (a.1 < b.1 ∨ (a.1 = b.1 ∧ a.2 ≤ b.2))

def posInRange (pos start stop : Nat × Nat) : Bool :=
  posLe start pos && posLe pos stop

def typeFormatDepthExceeded (depth : Nat) : Bool :=
  decide (depth > 16)

structure DeclHeaderState where
  paren : Nat
  angle : Nat
  isValueDecl : Bool
  seenDeclKw : Bool
  deriving DecidableEq, Repr

def DeclHeaderState.atTopLevel (s : DeclHeaderState) : Bool :=
  decide (s.paren = 0 ∧ s.angle = 0)

inductive DeclHeaderToken where
  | valueDeclKw
  | callableOrTypeDeclKw
  | leftParen
  | rightParen
  | less
  | greater
  | leftBrace
  | equal
  | semicolon
  | newlineTrivia
  | other
  deriving DecidableEq, Repr

def stepDeclHeader (s : DeclHeaderState) (tok : DeclHeaderToken) : DeclHeaderState × Bool :=
  match tok with
  | .valueDeclKw =>
      if !s.seenDeclKw then
        ({ s with isValueDecl := true, seenDeclKw := true }, false)
      else
        (s, false)
  | .callableOrTypeDeclKw =>
      if !s.seenDeclKw then
        ({ s with seenDeclKw := true }, false)
      else
        (s, false)
  | .leftParen => ({ s with paren := s.paren + 1 }, false)
  | .rightParen => ({ s with paren := s.paren - 1 }, false)
  | .less => ({ s with angle := s.angle + 1 }, false)
  | .greater => ({ s with angle := s.angle - 1 }, false)
  | .leftBrace => (s, s.atTopLevel)
  | .equal => (s, !s.isValueDecl && s.atTopLevel)
  | .semicolon => (s, s.atTopLevel)
  | .newlineTrivia => (s, s.isValueDecl && s.atTopLevel)
  | .other => (s, false)

/-- Theorem 1 (unbounded): any well-formed range (`start ≤ stop`) contains both endpoints. -/
theorem posInRange_endpoints (start stop : Nat × Nat) (h : posLe start stop = true) :
    posInRange start start stop = true ∧ posInRange stop start stop = true := by
  have hrefl : ∀ p : Nat × Nat, posLe p p = true := by
    intro p
    simp [posLe]
  simp [posInRange, h, hrefl]

/-- Theorem 2 (unbounded): an inverted range (`stop < start`) contains no position. -/
theorem posInRange_inverted_empty (pos start stop : Nat × Nat) (h : posLe start stop = false) :
    posInRange pos start stop = false := by
  simp only [posLe, decide_eq_false_iff_not] at h
  unfold posInRange posLe
  by_cases h1 : start.1 < pos.1 ∨ (start.1 = pos.1 ∧ start.2 ≤ pos.2)
  · have h2 : ¬ (pos.1 < stop.1 ∨ (pos.1 = stop.1 ∧ pos.2 ≤ stop.2)) := by omega
    simp [h1, h2]
  · simp [h1]

/-- Theorem 3 (unbounded): `typeFormatDepthExceeded` triggers iff `17 ≤ depth`. -/
theorem typeFormatDepthExceeded_iff (depth : Nat) :
    typeFormatDepthExceeded depth = true ↔ 17 ≤ depth := by
  simp only [typeFormatDepthExceeded, decide_eq_true_eq]
  omega

/-- Theorem 4 (unbounded): when nested (`atTopLevel = false`), no token stops declaration header scanning. -/
theorem stepDeclHeader_nested_never_stops (s : DeclHeaderState) (tok : DeclHeaderToken)
    (h : s.atTopLevel = false) :
    (stepDeclHeader s tok).2 = false := by
  cases tok <;> simp [stepDeclHeader, h]
  all_goals
    cases s.seenDeclKw <;> rfl

/-- Theorem 5 (unbounded): at top level, `=` stops non-value declarations and continues value declarations. -/
theorem stepDeclHeader_equal_partition (s : DeclHeaderState) (h : s.atTopLevel = true) :
    (stepDeclHeader s .equal).2 = !s.isValueDecl := by
  simp [stepDeclHeader, h]

/-- Theorem 6 (unbounded): at top level, newline trivia stops value declarations and continues non-value declarations. -/
theorem stepDeclHeader_newline_partition (s : DeclHeaderState) (h : s.atTopLevel = true) :
    (stepDeclHeader s .newlineTrivia).2 = s.isValueDecl := by
  simp [stepDeclHeader, h]

end F6LspIdeFeatures
