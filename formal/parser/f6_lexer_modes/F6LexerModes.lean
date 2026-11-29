/-!
  F6 Slice 29 (`SPEC-0531`): Phase 1 Lexer `Mode` stack, string/interpolation nesting,
  interpolation brace depth, escape classification, and char literal finish rules.

  Covers:
  1. `lexerModeStack_preserves_bottom_and_alternation` (unbounded over `List ModeEvent`)
  2. `interpolationCloseBrace_exact` (unbounded over `Nat`)
  3. `charLiteralFinish_spec` (unbounded over `Bool × Bool × Nat × Bool`)
  4. `interpolationBraceBalance_spec` (unbounded over `List BraceOp`)
  5. `eofModeDiagnostic_spec` (complete finite domain)
  6. `stringEscape_and_commonEscape_spec` (complete finite domain)

  Evidence classification:
  - 4 theorems: `proved (model, unbounded)`
  - 2 theorems: `proved (model, complete finite domain)`
  - Does NOT claim full-input production G4.
-/

namespace F6LexerModes

/-! ### 1. Lexer Mode stack alternation & bottom preservation -/

inductive LexerMode where
  | normal
  | string
  | interpolation (braceDepth : Nat)
  deriving DecidableEq, Repr

inductive ModeEvent where
  | openString
  | closeOrTerminateString
  | openInterpolation
  | openInterpBrace
  | closeInterpBrace
  deriving DecidableEq, Repr

inductive InterpolationBraceAction where
  | closeInterpolation
  | decrementBrace (nextDepth : Nat)
  deriving DecidableEq, Repr

def interpolationCloseBraceAction (depth : Nat) : InterpolationBraceAction :=
  if depth == 0 then .closeInterpolation
  else .decrementBrace (depth - 1)

def stepModeStack (stack : List LexerMode) (ev : ModeEvent) : List LexerMode :=
  match stack, ev with
  | .normal :: rest, .openString => .string :: .normal :: rest
  | .interpolation d :: rest, .openString => .string :: .interpolation d :: rest
  | .string :: rest, .closeOrTerminateString => rest
  | .string :: rest, .openInterpolation => .interpolation 0 :: .string :: rest
  | .interpolation d :: rest, .openInterpBrace => .interpolation (d + 1) :: rest
  | .interpolation d :: rest, .closeInterpBrace =>
      match interpolationCloseBraceAction d with
      | .closeInterpolation => rest
      | .decrementBrace nextDepth => .interpolation nextDepth :: rest
  | s, _ => s

def runModeStack (stack : List LexerMode) (evs : List ModeEvent) : List LexerMode :=
  evs.foldl stepModeStack stack

/-- Valid mode stack stored top-first: bottom is `[.normal]`, and above it `.string` and
    `.interpolation _` strictly alternate. -/
def validModeStack : List LexerMode → Prop
  | [.normal] => True
  | .string :: .normal :: [] => True
  | .string :: .interpolation d :: rest => validModeStack (.interpolation d :: rest)
  | .interpolation _ :: .string :: rest => validModeStack (.string :: rest)
  | _ => False

def hasBottomNormal (s : List LexerMode) : Prop :=
  ∃ prefix_, s = prefix_ ++ [.normal]

private theorem validModeStack_hasBottomNormal :
    ∀ {s : List LexerMode}, validModeStack s → hasBottomNormal s
  | [.normal], _ => ⟨[], rfl⟩
  | [.string, .normal], _ => ⟨[.string], rfl⟩
  | .string :: .interpolation d :: rest, hv =>
      let ⟨p, hp⟩ := validModeStack_hasBottomNormal (s := .interpolation d :: rest) hv
      ⟨.string :: p, by simp [hp]⟩
  | .interpolation d :: .string :: rest, hv =>
      let ⟨p, hp⟩ := validModeStack_hasBottomNormal (s := .string :: rest) hv
      ⟨.interpolation d :: p, by simp [hp]⟩
  | [], hv => False.elim hv
  | [.string], hv => False.elim hv
  | [.interpolation _], hv => False.elim hv
  | .normal :: _ :: _, hv => False.elim hv
  | .string :: .normal :: _ :: _, hv => False.elim hv
  | .string :: .string :: _, hv => False.elim hv
  | .interpolation _ :: .normal :: _, hv => False.elim hv
  | .interpolation _ :: .interpolation _ :: _, hv => False.elim hv

private theorem stepModeStack_preserves_valid :
    ∀ (s : List LexerMode) (ev : ModeEvent),
      validModeStack s → validModeStack (stepModeStack s ev) := by
  intro s ev hv
  match s, ev with
  | [.normal], .openString => exact trivial
  | [.normal], .closeOrTerminateString => exact hv
  | [.normal], .openInterpolation => exact hv
  | [.normal], .openInterpBrace => exact hv
  | [.normal], .closeInterpBrace => exact hv
  | [.string, .normal], .openString => exact hv
  | [.string, .normal], .closeOrTerminateString => exact trivial
  | [.string, .normal], .openInterpolation => exact hv
  | [.string, .normal], .openInterpBrace => exact hv
  | [.string, .normal], .closeInterpBrace => exact hv
  | .string :: .interpolation d :: rest, .openString => exact hv
  | .string :: .interpolation d :: rest, .closeOrTerminateString => exact hv
  | .string :: .interpolation d :: rest, .openInterpolation => exact hv
  | .string :: .interpolation d :: rest, .openInterpBrace => exact hv
  | .string :: .interpolation d :: rest, .closeInterpBrace => exact hv
  | .interpolation d :: .string :: rest, .openString => exact hv
  | .interpolation d :: .string :: rest, .closeOrTerminateString => exact hv
  | .interpolation d :: .string :: rest, .openInterpolation => exact hv
  | .interpolation d :: .string :: rest, .openInterpBrace => exact hv
  | .interpolation d :: .string :: rest, .closeInterpBrace =>
      cases d with
      | zero => exact hv
      | succ k => exact hv

/-- Theorem 1 (unbounded): Starting from `[.normal]`, any sequence of lexer mode transitions
    preserves strict `Normal / String / Interpolation` alternation and never pops `.normal`. -/
theorem lexerModeStack_preserves_bottom_and_alternation (evs : List ModeEvent) :
    let final := runModeStack [.normal] evs
    validModeStack final ∧ hasBottomNormal final := by
  suffices h : ∀ (s : List LexerMode) (evs : List ModeEvent),
      validModeStack s → validModeStack (runModeStack s evs) by
    have hv := h [.normal] evs trivial
    exact ⟨hv, validModeStack_hasBottomNormal hv⟩
  intro s evs
  induction evs generalizing s with
  | nil => intro hv; exact hv
  | cons ev rest ih =>
      intro hv
      exact ih (stepModeStack s ev) (stepModeStack_preserves_valid s ev hv)

/-! ### 2. `interpolationCloseBraceAction` exactness -/

/-- Theorem 2 (unbounded): Closing `}` ends the interpolation iff `depth = 0`,
    and otherwise decrements `depth` by 1. -/
theorem interpolationCloseBrace_exact (depth : Nat) :
    (depth = 0 → interpolationCloseBraceAction depth = .closeInterpolation) ∧
    (depth > 0 → interpolationCloseBraceAction depth = .decrementBrace (depth - 1)) := by
  constructor
  · intro hz; subst hz; rfl
  · intro hpos
    have hne : (depth == 0) = false := by
      simp only [beq_eq_false_iff_ne]; omega
    simp [interpolationCloseBraceAction, hne]

/-! ### 3. Char literal finish & terminal EOF -/

def isValidCharLiteralFinish (closed valid : Bool) (scalarCount : Nat) : Bool :=
  closed && valid && (scalarCount == 1)

def charLiteralSetsTerminalEof (closed atEof : Bool) : Bool :=
  !closed && atEof

/-- Theorem 3 (unbounded): Char literal acceptance requires `closed`, `valid`, and exact
    `scalarCount = 1`; terminal EOF is set iff `!closed ∧ atEof`. -/
theorem charLiteralFinish_spec (closed valid atEof : Bool) (scalarCount : Nat) :
    (isValidCharLiteralFinish closed valid scalarCount = true ↔
      (closed = true ∧ valid = true ∧ scalarCount = 1)) ∧
    (charLiteralSetsTerminalEof closed atEof = true ↔
      (closed = false ∧ atEof = true)) := by
  constructor
  · cases closed <;> cases valid <;> simp [isValidCharLiteralFinish]
  · cases closed <;> cases atEof <;> simp [charLiteralSetsTerminalEof]

/-! ### 4. Interpolation brace depth tracking -/

inductive BraceOp where
  | openBrace
  | closeBrace
  deriving DecidableEq, Repr

def stepInterpDepth : Option Nat → BraceOp → Option Nat
  | none, _ => none
  | some d, .openBrace => some (d + 1)
  | some d, .closeBrace =>
      match interpolationCloseBraceAction d with
      | .closeInterpolation => none
      | .decrementBrace next => some next

def runInterpDepth (d : Option Nat) (ops : List BraceOp) : Option Nat :=
  ops.foldl stepInterpDepth d

/-- Theorem 4 (unbounded): Once an interpolation closes (`none`), further brace operations
    stay closed; and a matched `{` followed by `}` preserves the surrounding brace depth. -/
theorem interpolationBraceBalance_spec (d : Nat) (ops : List BraceOp) :
    runInterpDepth none ops = none ∧
    runInterpDepth (some d) [.openBrace, .closeBrace] = some d := by
  constructor
  · induction ops with
    | nil => rfl
    | cons op rest ih => exact ih
  · simp [runInterpDepth, stepInterpDepth, interpolationCloseBraceAction]

/-! ### 5. EOF mode diagnostic (complete finite domain) -/

inductive LexerModeTag where
  | normal
  | string
  | interpolation
  deriving DecidableEq, Repr

inductive EofDiagnosticKind where
  | unterminatedString
  | unterminatedInterpolation
  deriving DecidableEq, Repr

def eofModeDiagnostic (mode : LexerModeTag) (terminalErrorAtEof : Bool) :
    Option EofDiagnosticKind :=
  if terminalErrorAtEof then none
  else match mode with
    | .normal => none
    | .string => some .unterminatedString
    | .interpolation => some .unterminatedInterpolation

/-- Theorem 5 (complete finite domain): Exact EOF diagnostic contract — never duplicates
    when `terminalErrorAtEof = true`, never errors in `normal`, and distinguishes
    `string` vs `interpolation`. -/
theorem eofModeDiagnostic_spec (mode : LexerModeTag) (terminalErrorAtEof : Bool) :
    (terminalErrorAtEof = true → eofModeDiagnostic mode terminalErrorAtEof = none) ∧
    (mode = .normal → eofModeDiagnostic mode terminalErrorAtEof = none) ∧
    (eofModeDiagnostic mode terminalErrorAtEof = some .unterminatedString ↔
      (mode = .string ∧ terminalErrorAtEof = false)) ∧
    (eofModeDiagnostic mode terminalErrorAtEof = some .unterminatedInterpolation ↔
      (mode = .interpolation ∧ terminalErrorAtEof = false)) := by
  cases mode <;> cases terminalErrorAtEof <;> decide

/-! ### 6. Escape classification & superset relation (complete finite domain) -/

inductive EscapeCharClass where
  | commonEscape    -- \, ', ", n, r, t, 0
  | dollar          -- $
  | lineBreak       -- \r, \n
  | other
  deriving DecidableEq, Repr

inductive StringEscapeAction where
  | validEscape
  | terminalAtEof
  | terminateOnNewline
  | invalidInPlace
  deriving DecidableEq, Repr

def isCommonEscape : EscapeCharClass → Bool
  | .commonEscape => true
  | _ => false

def isStringEscape (c : EscapeCharClass) : Bool :=
  isCommonEscape c || c == .dollar

def classifyStringEscape : Option EscapeCharClass → StringEscapeAction
  | none => .terminalAtEof
  | some .lineBreak => .terminateOnNewline
  | some c => if isStringEscape c then .validEscape else .invalidInPlace

/-- Theorem 6 (complete finite domain): `isStringEscape` extends `isCommonEscape` by
    exactly `.dollar`, and `classifyStringEscape` partitions `Option EscapeCharClass` into
    4 disjoint outcomes. -/
theorem stringEscape_and_commonEscape_spec (c : EscapeCharClass)
    (opt : Option EscapeCharClass) :
    (isStringEscape c = true ↔ (isCommonEscape c = true ∨ c = .dollar)) ∧
    (classifyStringEscape opt = .terminalAtEof ↔ opt = none) ∧
    (classifyStringEscape opt = .terminateOnNewline ↔ opt = some .lineBreak) ∧
    (classifyStringEscape opt = .validEscape ↔
      (opt = some .commonEscape ∨ opt = some .dollar)) ∧
    (classifyStringEscape opt = .invalidInPlace ↔ opt = some .other) := by
  cases c <;> cases opt with
  | none => decide
  | some x => cases x <;> decide

end F6LexerModes
