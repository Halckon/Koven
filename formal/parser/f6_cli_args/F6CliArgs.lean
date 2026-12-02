/-!
F6 (`SPEC-0583`): `lang-cli-kernel/cli_args` global `--message-format` parser
and stdout/stderr I/O exit-code guard.

Evidence level: `proved (model, unbounded)` for Theorems 5–6;
`proved (model, complete finite domain)` for Theorems 1–4 (zero Mathlib, zero `sorry`).
-/

namespace F6CliArgs

inductive MessageFormat where
  | human
  | json
  deriving DecidableEq, Repr

inductive GlobalOptError where
  | missingValue
  | unknownFormat
  | duplicateOption
  deriving DecidableEq, Repr

inductive FirstArgClass where
  | none
  | bareFlag
  | humanFlag
  | jsonFlag
  | unknownFlag
  | command
  deriving DecidableEq, Repr

def parseGlobalOpt (first : FirstArgClass) (secondIsFlag : Bool) :
    Except GlobalOptError (MessageFormat × Nat) :=
  match first with
  | .none | .command => .ok (.human, 0)
  | .bareFlag => .error .missingValue
  | .unknownFlag => .error .unknownFormat
  | .humanFlag =>
      if secondIsFlag then .error .duplicateOption else .ok (.human, 1)
  | .jsonFlag =>
      if secondIsFlag then .error .duplicateOption else .ok (.json, 1)

def exitCodeAfterIo (writeOk flushOk : Bool) (status : Nat) : Nat :=
  if writeOk && flushOk then status else 2

/-- Theorem 1 (complete finite domain): missing or non-flag first argument defaults to `.human` and consumes 0 args. -/
theorem parseGlobalOpt_default_consumes_zero (secondIsFlag : Bool) :
    parseGlobalOpt .none secondIsFlag = .ok (.human, 0) ∧
    parseGlobalOpt .command secondIsFlag = .ok (.human, 0) := by
  cases secondIsFlag <;> exact ⟨rfl, rfl⟩

/-- Theorem 2 (complete finite domain): bare `--message-format` and unknown value fail regardless of second arg. -/
theorem parseGlobalOpt_malformed_precedence (secondIsFlag : Bool) :
    parseGlobalOpt .bareFlag secondIsFlag = .error .missingValue ∧
    parseGlobalOpt .unknownFlag secondIsFlag = .error .unknownFormat := by
  cases secondIsFlag <;> exact ⟨rfl, rfl⟩

/-- Theorem 3 (complete finite domain): duplicate `--message-format` is always rejected for valid first flags. -/
theorem parseGlobalOpt_duplicate_rejected :
    parseGlobalOpt .humanFlag true = .error .duplicateOption ∧
    parseGlobalOpt .jsonFlag true = .error .duplicateOption := by
  exact ⟨rfl, rfl⟩

/-- Theorem 4 (complete finite domain): every successful parse consumes at most 1 argument. -/
theorem parseGlobalOpt_consumed_le_one (first : FirstArgClass) (secondIsFlag : Bool)
    (fmt : MessageFormat) (consumed : Nat)
    (h : parseGlobalOpt first secondIsFlag = .ok (fmt, consumed)) :
    consumed ≤ 1 := by
  cases first <;> cases secondIsFlag <;> simp [parseGlobalOpt] at h
  all_goals
    rcases h with ⟨_, rfl⟩
    decide

/-- Theorem 5 (unbounded): any write or flush failure forces exit code 2 for arbitrary command status. -/
theorem exitCodeAfterIo_io_failure_is_two (status : Nat) :
    exitCodeAfterIo false true status = 2 ∧
    exitCodeAfterIo true false status = 2 ∧
    exitCodeAfterIo false false status = 2 := by
  exact ⟨rfl, rfl, rfl⟩

/-- Theorem 6 (unbounded): clean write and flush preserve arbitrary command status verbatim. -/
theorem exitCodeAfterIo_clean_preserves_status (status : Nat) :
    exitCodeAfterIo true true status = status := by
  rfl

end F6CliArgs
