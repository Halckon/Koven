/-!
  F6 Slice 30 (`SPEC-0530`): Phase 1 Lexer numeric literal digit/underscore state machine,
  numeric suffix classification, identifier byte hierarchy, compound word boundary guard,
  and fixed-symbol longest-match / keyword-reserved-word disjointness invariants.

  Covers:
  1. `digitScanState_accepts_iff_wellFormed` (unbounded over `List DigitChar`)
  2. `digitScanState_invalidUnderscore_monotone` (unbounded over `List DigitChar`)
  3. `digitScanState_digitsOnly_nonempty_valid` (unbounded over `Nat`)
  4. `classifyNumericSuffix_spec` (complete finite domain)
  5. `identifierByte_subset_and_compoundWordBoundary_spec` (complete finite domain)
  6. `fixedSymbol_longestMatch_and_wordDisjoint_spec` (complete finite domain)

  Evidence classification:
  - 3 theorems: `proved (model, unbounded)`
  - 3 theorems: `proved (model, complete finite domain)`
  - Does NOT claim full-input production G4.
-/

namespace F6LexerNumericWords

/-! ### 1–3. Numeric digit/underscore state machine (unbounded) -/

inductive DigitChar where
  | digit
  | underscore
  deriving DecidableEq, Repr

structure DigitScanState where
  hasDigits : Bool
  lastWasDigit : Bool
  invalidUnderscore : Bool
  deriving DecidableEq, Repr

def DigitScanState.init : DigitScanState :=
  { hasDigits := false, lastWasDigit := false, invalidUnderscore := false }

def stepDigitScan (s : DigitScanState) : DigitChar → DigitScanState
  | .digit => { s with hasDigits := true, lastWasDigit := true }
  | .underscore =>
      { s with
        lastWasDigit := false
        invalidUnderscore := s.invalidUnderscore || !s.lastWasDigit }

def runDigitScan (s : DigitScanState) (xs : List DigitChar) : DigitScanState :=
  xs.foldl stepDigitScan s

def finishValid (s : DigitScanState) : Bool :=
  s.hasDigits && !s.invalidUnderscore && s.lastWasDigit

/-- Independent declarative specification of well-formed digit/underscore runs:
    non-empty, starts with `.digit`, ends with `.digit`, no consecutive `.underscore`. -/
def noDoubleUnderscore : List DigitChar → Bool
  | [] => true
  | [_] => true
  | .underscore :: .underscore :: _ => false
  | _ :: b :: rest => noDoubleUnderscore (b :: rest)

def wellFormedDigits : List DigitChar → Bool
  | [] => false
  | .underscore :: _ => false
  | .digit :: rest =>
      noDoubleUnderscore (.digit :: rest) &&
      ((.digit :: rest).getLast? == some .digit)

private theorem runDigitScan_invalidUnderscore_stays_true (s : DigitScanState)
    (xs : List DigitChar) (h : s.invalidUnderscore = true) :
    (runDigitScan s xs).invalidUnderscore = true := by
  induction xs generalizing s with
  | nil => exact h
  | cons x rest ih =>
      apply ih
      cases x <;> simp [stepDigitScan, h]

/-- Theorem 2 (unbounded): Once `invalidUnderscore = true`, no subsequent digits or underscores
    can ever clear it, so `finishValid` is permanently `false`. -/
theorem digitScanState_invalidUnderscore_monotone (s : DigitScanState) (xs : List DigitChar)
    (h : s.invalidUnderscore = true) :
    (runDigitScan s xs).invalidUnderscore = true ∧
    finishValid (runDigitScan s xs) = false := by
  have hinv := runDigitScan_invalidUnderscore_stays_true s xs h
  exact ⟨hinv, by simp [finishValid, hinv]⟩

private theorem runDigitScan_from_after_digit :
    ∀ (rest : List DigitChar),
      finishValid (runDigitScan { hasDigits := true, lastWasDigit := true, invalidUnderscore := false } rest) =
      (noDoubleUnderscore (.digit :: rest) && ((.digit :: rest).getLast? == some .digit))
  | [] => rfl
  | .digit :: tl => by
      have ih := runDigitScan_from_after_digit tl
      simpa [runDigitScan, stepDigitScan, noDoubleUnderscore] using ih
  | .underscore :: [] => by
      simp [runDigitScan, stepDigitScan, finishValid, noDoubleUnderscore]
  | .underscore :: .underscore :: tl => by
      have hbad := digitScanState_invalidUnderscore_monotone
        { hasDigits := true, lastWasDigit := false, invalidUnderscore := true } tl rfl
      simpa [runDigitScan, stepDigitScan, noDoubleUnderscore] using hbad.2
  | .underscore :: .digit :: tl => by
      have ih := runDigitScan_from_after_digit tl
      simpa [runDigitScan, stepDigitScan, noDoubleUnderscore] using ih

/-- Theorem 1 (unbounded): `DigitScanState` accepts an arbitrary finite sequence of digits and
    underscores iff it is non-empty, starts and ends with `.digit`, and has no adjacent `__`. -/
theorem digitScanState_accepts_iff_wellFormed (xs : List DigitChar) :
    finishValid (runDigitScan DigitScanState.init xs) = wellFormedDigits xs := by
  cases xs with
  | nil => rfl
  | cons hd tl =>
      cases hd with
      | underscore =>
          have hbad := digitScanState_invalidUnderscore_monotone
            { hasDigits := false, lastWasDigit := false, invalidUnderscore := true } tl rfl
          simpa [runDigitScan, DigitScanState.init, stepDigitScan, wellFormedDigits] using hbad.2
      | digit =>
          simpa [runDigitScan, DigitScanState.init, stepDigitScan, wellFormedDigits] using
            runDigitScan_from_after_digit tl

/-- Theorem 3 (unbounded): Any non-empty run of `n + 1` consecutive digits (without underscores)
    always finishes valid. -/
theorem digitScanState_digitsOnly_nonempty_valid (n : Nat) :
    finishValid (runDigitScan DigitScanState.init (List.replicate (n + 1) .digit)) = true := by
  suffices h : ∀ (k : Nat) (s : DigitScanState),
      s.hasDigits = true → s.lastWasDigit = true → s.invalidUnderscore = false →
      finishValid (runDigitScan s (List.replicate k .digit)) = true by
    exact h n { hasDigits := true, lastWasDigit := true, invalidUnderscore := false } rfl rfl rfl
  intro k
  induction k with
  | zero =>
      intro s h1 h2 h3
      simp [runDigitScan, finishValid, h1, h2, h3]
  | succ m ih =>
      intro s h1 h2 h3
      exact ih (stepDigitScan s .digit) rfl rfl h3

/-! ### 4. Numeric suffix classification (complete finite domain) -/

inductive SuffixByte where
  | capL
  | uAny
  | fAny
  | other
  deriving DecidableEq, Repr

inductive IntSuffix where
  | none_
  | long
  | unsigned
  | unsignedLong
  deriving DecidableEq, Repr

inductive FloatSuffix where
  | none_
  | float
  deriving DecidableEq, Repr

inductive NumericKind where
  | int (s : IntSuffix)
  | float (s : FloatSuffix)
  deriving DecidableEq, Repr

def classifyRadixIntSuffix (first second : Option SuffixByte) : IntSuffix × Nat :=
  match first with
  | some .capL => (.long, 1)
  | some .uAny =>
      match second with
      | some .capL => (.unsignedLong, 2)
      | _ => (.unsigned, 1)
  | _ => (.none_, 0)

def classifyDecimalNumericKind (hasFraction : Bool) (first second : Option SuffixByte) :
    NumericKind × Nat :=
  if hasFraction then
    match first with
    | some .fAny => (.float .float, 1)
    | _ => (.float .none_, 0)
  else
    match first with
    | some .fAny => (.float .float, 1)
    | _ =>
        let (s, n) := classifyRadixIntSuffix first second
        (.int s, n)

def isFloatNumericKind : NumericKind → Bool
  | .float _ => true
  | .int _ => false

/-- Theorem 4 (complete finite domain): Exact suffix classification and consumed byte count `≤ 2`;
    fractional literals always classify as `.float` and never consume `L`/`u`. -/
theorem classifyNumericSuffix_spec (hasFraction : Bool) (first second : Option SuffixByte) :
    (classifyRadixIntSuffix first second).2 ≤ 2 ∧
    (classifyDecimalNumericKind hasFraction first second).2 ≤ 2 ∧
    (hasFraction = true →
      isFloatNumericKind (classifyDecimalNumericKind hasFraction first second).1 = true) ∧
    (hasFraction = false → first ≠ some .fAny →
      classifyDecimalNumericKind hasFraction first second =
        (.int (classifyRadixIntSuffix first second).1, (classifyRadixIntSuffix first second).2)) := by
  cases hasFraction <;> cases first with
  | none =>
      cases second with
      | none => decide
      | some b => cases b <;> decide
  | some a =>
      cases a <;> cases second with
      | none => decide
      | some b => cases b <;> decide

/-! ### 5. Identifier byte hierarchy & compound word boundary (complete finite domain) -/

inductive IdentByteClass where
  | alpha
  | underscore
  | digit
  | other
  deriving DecidableEq, Repr

def isIdentStart : IdentByteClass → Bool
  | .alpha | .underscore => true
  | _ => false

def isIdentContinue : IdentByteClass → Bool
  | .alpha | .underscore | .digit => true
  | .other => false

def compoundWordBoundaryAllows : Option IdentByteClass → Bool
  | some b => !isIdentContinue b
  | none => true

/-- Theorem 5 (complete finite domain): `isIdentStart` is a strict subset of `isIdentContinue`
    whose exact complement in `isIdentContinue` is `.digit`, and `compoundWordBoundaryAllows`
    rejects iff the following byte is an identifier continuation byte. -/
theorem identifierByte_subset_and_compoundWordBoundary_spec (b : IdentByteClass)
    (next : Option IdentByteClass) :
    (isIdentStart b = true → isIdentContinue b = true) ∧
    ((isIdentContinue b = true ∧ isIdentStart b = false) ↔ b = .digit) ∧
    (compoundWordBoundaryAllows next = false ↔
      ∃ nb, next = some nb ∧ isIdentContinue nb = true) := by
  cases b <;> cases next with
  | none => decide
  | some nb => cases nb <;> decide

/-! ### 6. Fixed-symbol prefix ordering & keyword/reserved-word disjointness (complete finite domain) -/

inductive WordCategory where
  | keyword
  | reserved
  | identifier
  deriving DecidableEq, Repr

def isKeywordCat : WordCategory → Bool
  | .keyword => true
  | _ => false

def isReservedCat : WordCategory → Bool
  | .reserved => true
  | _ => false

/-- Prefix-sensitive symbol families in `FIXED_SYMBOLS`: longer spelling strictly precedes
    its shorter prefix. -/
inductive PrefixFamilySymbol where
  | dotDotLess   -- ..<
  | dotDot       -- ..
  | dot          -- .
  | qDot         -- ?.
  | qColon       -- ?:
  | question     -- ?
  | bangBang     -- !!
  | bangEqual    -- !=
  | bang         -- !
  | colonColon   -- ::
  | colon        -- :
  | arrow        -- ->
  | minusEqual   -- -=
  | minus        -- -
  | lessEqual    -- <=
  | less         -- <
  | greaterEqual -- >=
  | greater      -- >
  | eqEq         -- ==
  | eq           -- =
  | andAnd       -- &&
  | ampersand    -- &
  deriving DecidableEq, Repr

def symbolTableOrder : PrefixFamilySymbol → Nat
  | .dotDotLess => 0
  | .qDot => 1
  | .qColon => 2
  | .bangBang => 3
  | .colonColon => 4
  | .arrow => 5
  | .dotDot => 6
  | .lessEqual => 7
  | .greaterEqual => 8
  | .eqEq => 9
  | .bangEqual => 10
  | .andAnd => 11
  | .minusEqual => 14
  | .colon => 25
  | .dot => 28
  | .question => 29
  | .bang => 30
  | .minus => 35
  | .less => 36
  | .greater => 37
  | .ampersand => 38
  | .eq => 39

def isStrictPrefixOf : PrefixFamilySymbol → PrefixFamilySymbol → Bool
  | .dot, .dotDot | .dot, .dotDotLess | .dotDot, .dotDotLess => true
  | .question, .qDot | .question, .qColon => true
  | .bang, .bangBang | .bang, .bangEqual => true
  | .colon, .colonColon => true
  | .minus, .arrow | .minus, .minusEqual => true
  | .less, .lessEqual => true
  | .greater, .greaterEqual => true
  | .eq, .eqEq => true
  | .ampersand, .andAnd => true
  | _, _ => false

/-- Theorem 6 (complete finite domain): Keyword and reserved-word categories are disjoint,
    and whenever symbol `short` is a strict prefix of `long`, `long` appears strictly earlier
    in `FIXED_SYMBOLS` (`symbolTableOrder long < symbolTableOrder short`). -/
theorem fixedSymbol_longestMatch_and_wordDisjoint_spec (wc : WordCategory)
    (short long : PrefixFamilySymbol) :
    !(isKeywordCat wc && isReservedCat wc) = true ∧
    (isStrictPrefixOf short long = true → symbolTableOrder long < symbolTableOrder short) := by
  cases wc <;> cases short <;> cases long <;> decide

end F6LexerNumericWords
