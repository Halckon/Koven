namespace F6CliBuildCleanupStatus

def diagExitCode : Nat := 1
def operationalExitCode : Nat := 2

def statusAfterBuildCleanup (baseStatus : Nat) (cleanupFailed : Bool) : Nat :=
  if cleanupFailed then operationalExitCode else baseStatus

theorem buildCleanup_failed_is_two (baseStatus : Nat) :
    statusAfterBuildCleanup baseStatus true = 2 := by
  rfl

theorem buildCleanup_ok_preserves (baseStatus : Nat) :
    statusAfterBuildCleanup baseStatus false = baseStatus := by
  rfl

theorem buildCleanup_diag_ok_is_one :
    statusAfterBuildCleanup diagExitCode false = 1 := by
  rfl

theorem buildCleanup_diag_failed_escalates :
    statusAfterBuildCleanup diagExitCode true = 2 := by
  rfl

theorem buildCleanup_nonzero_when_base_nonzero (baseStatus : Nat) (cleanupFailed : Bool)
    (h : baseStatus ≠ 0) :
    statusAfterBuildCleanup baseStatus cleanupFailed ≠ 0 := by
  cases cleanupFailed <;> simp [statusAfterBuildCleanup, operationalExitCode, h]

theorem buildCleanup_diag_ne_operational :
    diagExitCode ≠ operationalExitCode := by
  decide

end F6CliBuildCleanupStatus
