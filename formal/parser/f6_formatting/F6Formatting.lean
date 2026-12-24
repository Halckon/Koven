/-!
  F6 Slice 32 (`SPEC-0534`): Phase 1 `formatting` conservative formatter delimiter stack
  matching, indentation computation, and horizontal token spacing priority hierarchy.

  Covers:
  1. `delimiterStack_push_pop_balanced` (unbounded over `List DelimKind` and `List DelimToken`)
  2. `delimiterStack_close_mismatch_or_empty_fails` (unbounded over `List DelimKind`)
  3. `indentForTop_exact` (unbounded over `Nat`)
  4. `delimiterOpenClose_disjoint_and_bijection_spec` (complete finite domain)
  5. `spaceBetweenTokens_suppression_priority_spec` (complete finite domain)
  6. `spaceBetweenTokens_fallback_and_contextual_spec` (complete finite domain)

  Evidence classification:
  - 3 theorems: `proved (model, unbounded)`
  - 3 theorems: `proved (model, complete finite domain)`
  - Does NOT claim full-input production G4.
-/

namespace F6Formatting

/-! ### 1–3. Delimiter stack balance, fail-closed mismatch & indentation (unbounded) -/

inductive DelimKind where
  | paren
  | bracket
  | brace
  deriving DecidableEq, Repr

inductive DelimToken where
  | open_ (d : DelimKind)
  | close_ (d : DelimKind)
  | other
  deriving DecidableEq, Repr

def stepDelimStack (stack : List DelimKind) : DelimToken → Option (List DelimKind)
  | .open_ d => some (d :: stack)
  | .close_ c =>
      match stack with
      | top :: rest => if top = c then some rest else none
      | [] => none
  | .other => some stack

def runDelimStack : List DelimKind → List DelimToken → Option (List DelimKind)
  | stack, [] => some stack
  | stack, tok :: rest =>
      match stepDelimStack stack tok with
      | some next => runDelimStack next rest
      | none => none

def indentForTop (depth : Nat) (top : Option DelimKind) (tok : DelimToken) : Nat :=
  match tok, top with
  | .close_ c, some o => if o = c then depth - 1 else depth
  | _, _ => depth

private theorem runDelimStack_append (stack : List DelimKind) (xs ys : List DelimToken)
    (mid : List DelimKind) (h : runDelimStack stack xs = some mid) :
    runDelimStack stack (xs ++ ys) = runDelimStack mid ys := by
  induction xs generalizing stack with
  | nil =>
      simp [runDelimStack] at h
      subst h
      rfl
  | cons tok rest ih =>
      unfold runDelimStack at h
      cases hstep : stepDelimStack stack tok with
      | none =>
          rw [hstep] at h
          cases h
      | some next =>
          rw [hstep] at h
          rw [List.cons_append, runDelimStack, hstep]
          exact ih next h

/-- Theorem 1 (unbounded): Opening `d`, running any balanced inner token sequence that preserves
    `d :: stack`, and then closing `d` restores the exact outer `stack`. -/
theorem delimiterStack_push_pop_balanced (stack : List DelimKind) (d : DelimKind)
    (inner : List DelimToken) (hinner : runDelimStack (d :: stack) inner = some (d :: stack)) :
    runDelimStack stack (.open_ d :: (inner ++ [.close_ d])) = some stack := by
  unfold runDelimStack
  simp only [stepDelimStack]
  rw [runDelimStack_append (d :: stack) inner [.close_ d] (d :: stack) hinner]
  simp [runDelimStack, stepDelimStack]

/-- Theorem 2 (unbounded): Closing on an empty stack or with a mismatched delimiter `c ≠ top`
    always fails closed (`none`). -/
theorem delimiterStack_close_mismatch_or_empty_fails (top c : DelimKind) (rest : List DelimKind)
    (hne : top ≠ c) :
    stepDelimStack [] (.close_ c) = none ∧
    stepDelimStack (top :: rest) (.close_ c) = none := by
  simp [stepDelimStack, hne]

/-- Theorem 3 (unbounded): `indentForTop` never exceeds `depth`, and equals `depth - 1` iff
    the current token closes the exact delimiter on top of the stack. -/
theorem indentForTop_exact (depth : Nat) (top : Option DelimKind) (tok : DelimToken) :
    indentForTop depth top tok ≤ depth ∧
    (∀ d, tok = .close_ d → top = some d → indentForTop depth top tok = depth - 1) ∧
    ((∀ d, ¬ (tok = .close_ d ∧ top = some d)) → indentForTop depth top tok = depth) := by
  refine ⟨?_, ?_, ?_⟩
  · cases tok <;> cases top <;> simp [indentForTop]
    split <;> omega
  · intro d htok htop
    subst htok; subst htop
    simp [indentForTop]
  · intro hno
    cases tok with
    | open_ _ => rfl
    | other => rfl
    | close_ c =>
        cases top with
        | none => rfl
        | some o =>
            have hne : o ≠ c := by
              intro heq
              subst heq
              exact hno o ⟨rfl, rfl⟩
            simp [indentForTop, hne]

/-! ### 4–6. Delimiter bijection & horizontal spacing priority (complete finite domain) -/

inductive DelimSym where
  | lparen | rparen | lbracket | rbracket | lbrace | rbrace | other
  deriving DecidableEq, Repr

def isOpeningSym : DelimSym → Bool
  | .lparen | .lbracket | .lbrace => true
  | _ => false

def isClosingSym : DelimSym → Bool
  | .rparen | .rbracket | .rbrace => true
  | _ => false

def delimitersMatchSym : DelimSym → DelimSym → Bool
  | .lparen, .rparen => true
  | .lbracket, .rbracket => true
  | .lbrace, .rbrace => true
  | _, _ => false

/-- Theorem 4 (complete finite domain): Opening and closing delimiter symbols are disjoint, and
    `delimitersMatchSym` pairs only opening with closing symbols bijectively. -/
theorem delimiterOpenClose_disjoint_and_bijection_spec (a b c : DelimSym) :
    !(isOpeningSym a && isClosingSym a) = true ∧
    (delimitersMatchSym a b = true → isOpeningSym a = true ∧ isClosingSym b = true) ∧
    (delimitersMatchSym a b = true → delimitersMatchSym a c = true → b = c) ∧
    (delimitersMatchSym a c = true → delimitersMatchSym b c = true → a = b) := by
  cases a <;> cases b <;> cases c <;> decide

def spaceBetweenDecision
    (mustSeparate hardSuppress compactSuppress pendingSpace needsSpace : Bool) : Bool :=
  if mustSeparate then
    true
  else if hardSuppress then
    false
  else if compactSuppress then
    false
  else
    pendingSpace || needsSpace

/-- Theorem 5 (complete finite domain): Token pairs that would merge (`!!`, `?.`, `?:`, `++`, `--`)
    always keep a space; otherwise any hard suppression (string join, suppress before/after,
    postfix open, or unary `+`/`-`) or compact contextual suppression overrides `pendingSpace` and
    `needsSpace`. -/
theorem spaceBetweenTokens_suppression_priority_spec
    (hardSuppress compactSuppress pendingSpace needsSpace : Bool) :
    spaceBetweenDecision true hardSuppress compactSuppress pendingSpace needsSpace = true ∧
    (hardSuppress = true →
      spaceBetweenDecision false hardSuppress compactSuppress pendingSpace needsSpace = false) ∧
    (compactSuppress = true →
      spaceBetweenDecision false hardSuppress compactSuppress pendingSpace needsSpace = false) := by
  cases hardSuppress <;> cases compactSuppress <;> cases pendingSpace <;> cases needsSpace <;> decide

inductive SpacingOpClass where
  | contextualOp   -- <, >, +, -
  | otherOp        -- ==, !=, ->, *, /, in, is, as, ...
  | nonOp
  deriving DecidableEq, Repr

def isContextualOp : SpacingOpClass → Bool
  | .contextualOp => true
  | _ => false

def isOperatorClass : SpacingOpClass → Bool
  | .contextualOp | .otherOp => true
  | .nonOp => false

/-- Theorem 6 (complete finite domain): Without separation or suppression, `spaceBetweenDecision` reduces to
    `pendingSpace || needsSpace`; every contextual-spacing symbol is an operator. -/
theorem spaceBetweenTokens_fallback_and_contextual_spec
    (op : SpacingOpClass) (pendingSpace needsSpace : Bool) :
    spaceBetweenDecision false false false pendingSpace needsSpace = (pendingSpace || needsSpace) ∧
    (isContextualOp op = true → isOperatorClass op = true) := by
  cases op <;> cases pendingSpace <;> cases needsSpace <;> decide

end F6Formatting
