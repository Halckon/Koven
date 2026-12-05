namespace F6CliProjectArgs

inductive ProjectArgsKind where
  | valid
  | invalidUsage
  deriving DecidableEq, Repr

/-- Pure model of `classify_project_build_args`. -/
def classifyProjectBuild (argc : Nat) (a0 a1 a2 a3 a4 a5 : Bool) : ProjectArgsKind :=
  if argc == 6 && a0 && a1 && a2 && a3 && a4 && a5 then
    .valid
  else
    .invalidUsage

/-- Pure model of `classify_project_run_args`. -/
def classifyProjectRun (argc : Nat) (a0 a1 a2 a3 : Bool) : ProjectArgsKind :=
  if argc == 4 && a0 && a1 && a2 && a3 then
    .valid
  else
    .invalidUsage

/-- Pure model of `status_after_project_cleanup`. -/
def projectCleanupStatus (current : Nat) (cleanupOk : Bool) : Nat :=
  if !cleanupOk && current == 0 then 1 else current

/-- Theorem 1 (complete finite domain): exact 6-arg project build form is valid. -/
theorem classifyProjectBuild_exact_six :
    classifyProjectBuild 6 true true true true true true = .valid := by
  rfl

/-- Theorem 2 (unbounded): project build with `argc >= 7` is always rejected. -/
theorem classifyProjectBuild_ge_seven_rejected (k : Nat) (a0 a1 a2 a3 a4 a5 : Bool) :
    classifyProjectBuild (k + 7) a0 a1 a2 a3 a4 a5 = .invalidUsage := by
  have hne : (k + 7 == 6) = false := by simp
  simp [classifyProjectBuild, hne]

/-- Theorem 3 (complete finite domain): exact 4-arg project run form is valid. -/
theorem classifyProjectRun_exact_four :
    classifyProjectRun 4 true true true true = .valid := by
  rfl

/-- Theorem 4 (unbounded): project run with `argc >= 5` is always rejected. -/
theorem classifyProjectRun_ge_five_rejected (k : Nat) (a0 a1 a2 a3 : Bool) :
    classifyProjectRun (k + 5) a0 a1 a2 a3 = .invalidUsage := by
  have hne : (k + 5 == 4) = false := by simp
  simp [classifyProjectRun, hne]

/-- Theorem 5 (unbounded): non-zero exit status is never overwritten by project cleanup failure. -/
theorem projectCleanupStatus_preserves_nonzero (k : Nat) (cleanupOk : Bool) :
    projectCleanupStatus (k + 1) cleanupOk = k + 1 := by
  cases cleanupOk <;> simp [projectCleanupStatus]

/-- Theorem 6 (complete finite domain): exit status `0` with project cleanup failure becomes `1`. -/
theorem projectCleanupStatus_zero_failure_is_one :
    projectCleanupStatus 0 false = 1 := by
  rfl

end F6CliProjectArgs
