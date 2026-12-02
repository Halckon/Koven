/-!
F6 (`SPEC-0588`): `lang-cli-kernel/check_args` CLI argument classifier
and exit-code bijection.

Evidence level: `proved (model, unbounded)` for Theorems 1–2;
`proved (model, complete finite domain)` for Theorems 3–6 (zero Mathlib, zero `sorry`).
-/

namespace F6CliCheckArgs

inductive CheckArgsDecision where
  | projectManifest
  | singleSource
  | singleSourceWithRoot
  | unknownOption
  | invalidUsage
  deriving DecidableEq, Repr

def classifyCheckArgs (n : Nat)
    (firstOpt firstProj firstRoot secondOpt secondRoot thirdOpt : Bool) : CheckArgsDecision :=
  if n == 2 && firstProj && !secondOpt then
    .projectManifest
  else if n == 1 && !firstOpt then
    .singleSource
  else if n == 3 && !firstOpt && secondRoot && !thirdOpt then
    .singleSourceWithRoot
  else if n ≥ 1 && firstOpt && !firstProj && !firstRoot then
    .unknownOption
  else
    .invalidUsage

inductive CheckOutcomeKind where
  | clean
  | diagnostics
  | operational
  deriving DecidableEq, Repr

def checkExitCode : CheckOutcomeKind → Nat
  | .clean => 0
  | .diagnostics => 1
  | .operational => 2

/-- Theorem 1 (unbounded): 0 arguments always yields `.invalidUsage`. -/
theorem classifyCheckArgs_zero (fo fp fr so sr to_ : Bool) :
    classifyCheckArgs 0 fo fp fr so sr to_ = .invalidUsage := by
  cases fo <;> cases fp <;> cases fr <;> cases so <;> cases sr <;> cases to_ <;> rfl

/-- Theorem 2 (unbounded): 4 or more arguments never succeeds as any valid check command form. -/
theorem classifyCheckArgs_ge_four_rejects (k : Nat) (fo fp fr so sr to_ : Bool) :
    classifyCheckArgs (k + 4) fo fp fr so sr to_ = .unknownOption ∨
    classifyCheckArgs (k + 4) fo fp fr so sr to_ = .invalidUsage := by
  unfold classifyCheckArgs
  have h1 : ((k + 4 == 1) = false) := by simp
  have h2 : ((k + 4 == 2) = false) := by simp
  have h3 : ((k + 4 == 3) = false) := by simp
  have hge : k + 4 ≥ 1 := by omega
  cases fo <;> cases fp <;> cases fr <;> cases so <;> cases sr <;> cases to_ <;> simp [h1, h2, h3, hge]

/-- Theorem 3 (complete finite domain): `["--project", manifest]` yields `.projectManifest`. -/
theorem classifyCheckArgs_project (fo fr sr to_ : Bool) :
    classifyCheckArgs 2 fo true fr false sr to_ = .projectManifest := by
  cases fo <;> cases fr <;> cases sr <;> cases to_ <;> rfl

/-- Theorem 4 (complete finite domain): `[source, "--source-root", dir]` yields `.singleSourceWithRoot`. -/
theorem classifyCheckArgs_source_with_root (fp fr so : Bool) :
    classifyCheckArgs 3 false fp fr so true false = .singleSourceWithRoot := by
  cases fp <;> cases fr <;> cases so <;> rfl

/-- Theorem 5 (complete finite domain): `checkExitCode` is injective on `CheckOutcomeKind`. -/
theorem checkExitCode_injective (a b : CheckOutcomeKind) :
    checkExitCode a = checkExitCode b ↔ a = b := by
  cases a <;> cases b <;> decide

/-- Theorem 6 (complete finite domain): `checkExitCode` always lies in `{0, 1, 2}`. -/
theorem checkExitCode_le_two (k : CheckOutcomeKind) :
    checkExitCode k ≤ 2 := by
  cases k <;> decide

end F6CliCheckArgs
