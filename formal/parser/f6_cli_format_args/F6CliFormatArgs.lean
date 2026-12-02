/-!
F6 (`SPEC-0587`): `lang-cli-kernel/format_args` CLI argument classifier
and `--check` outcome/exit-code state machine.

Evidence level: `proved (model, unbounded)` for Theorems 1–2;
`proved (model, complete finite domain)` for Theorems 3–6 (zero Mathlib, zero `sorry`).
-/

namespace F6CliFormatArgs

inductive FormatArgsDecision where
  | formatSingle
  | checkSingle
  | unknownOption
  | expectedSinglePath
  deriving DecidableEq, Repr

def classifyFormatArgs (n : Nat) (firstOpt firstCheck secondOpt : Bool) : FormatArgsDecision :=
  if n == 1 && !firstCheck && !firstOpt then
    .formatSingle
  else if n == 2 && firstCheck && !secondOpt then
    .checkSingle
  else if n ≥ 1 && firstOpt && !firstCheck then
    .unknownOption
  else
    .expectedSinglePath

inductive FormatOutcome where
  | checkClean
  | checkDiffers
  | emitFormatted
  deriving DecidableEq, Repr

def decideFormatOutcome (checkMode unchanged : Bool) : FormatOutcome × Nat :=
  if !checkMode then
    (.emitFormatted, 0)
  else if unchanged then
    (.checkClean, 0)
  else
    (.checkDiffers, 1)

/-- Theorem 1 (unbounded): 0 arguments always yields `.expectedSinglePath`. -/
theorem classifyFormatArgs_zero (fo fc so : Bool) :
    classifyFormatArgs 0 fo fc so = .expectedSinglePath := by
  cases fo <;> cases fc <;> cases so <;> rfl

/-- Theorem 2 (unbounded): 3 or more arguments never succeeds as `.formatSingle` or `.checkSingle`. -/
theorem classifyFormatArgs_ge_three_fails (k : Nat) (fo fc so : Bool) :
    classifyFormatArgs (k + 3) fo fc so ≠ .formatSingle ∧
    classifyFormatArgs (k + 3) fo fc so ≠ .checkSingle := by
  unfold classifyFormatArgs
  have h1 : ((k + 3 == 1) = false) := by simp
  have h2 : ((k + 3 == 2) = false) := by simp
  have h3 : k + 3 ≥ 1 := by omega
  cases fo <;> cases fc <;> cases so <;> simp [h1, h2, h3]

/-- Theorem 3 (complete finite domain): 1 non-option argument yields `.formatSingle`. -/
theorem classifyFormatArgs_single_file (so : Bool) :
    classifyFormatArgs 1 false false so = .formatSingle := by
  cases so <;> rfl

/-- Theorem 4 (complete finite domain): `["--check", path]` yields `.checkSingle`. -/
theorem classifyFormatArgs_check_file :
    classifyFormatArgs 2 true true false = .checkSingle := by
  rfl

/-- Theorem 5 (complete finite domain): exit code 1 occurs iff `checkMode = true ∧ unchanged = false`. -/
theorem decideFormatOutcome_exit_one_iff (checkMode unchanged : Bool) :
    (decideFormatOutcome checkMode unchanged).2 = 1 ↔ checkMode = true ∧ unchanged = false := by
  cases checkMode <;> cases unchanged <;> decide

/-- Theorem 6 (complete finite domain): non-check mode always emits formatted output with exit code 0. -/
theorem decideFormatOutcome_emit_mode (unchanged : Bool) :
    decideFormatOutcome false unchanged = (.emitFormatted, 0) := by
  cases unchanged <;> rfl

end F6CliFormatArgs
