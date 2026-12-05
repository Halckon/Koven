namespace F6CliNativeArgs

/-- Pure model of `child_exit_status_from_raw` over `Nat` exit codes and signals. -/
def childExitStatus (code signal : Option Nat) : Nat :=
  match code with
  | some c => if c <= 255 then c else 1
  | none =>
      match signal with
      | some s => if s <= 127 then 128 + s else 255
      | none => 1

/-- Pure model of `status_after_run_cleanup`. -/
def cleanupStatus (current : Nat) (cleanupOk : Bool) : Nat :=
  if !cleanupOk && current == 0 then 2 else current

/-- Theorem 1 (unbounded): valid `0..=255` exit code is preserved identically. -/
theorem childExitStatus_code_in_u8 (c : Nat) (h : c <= 255) (sig : Option Nat) :
    childExitStatus (some c) sig = c := by
  simp [childExitStatus, h]

/-- Theorem 2 (unbounded): POSIX signal `0..=127` maps to `128 + signal`. -/
theorem childExitStatus_signal_in_range (s : Nat) (h : s <= 127) :
    childExitStatus none (some s) = 128 + s := by
  simp [childExitStatus, h]

/-- Theorem 3 (complete finite domain): missing code and signal defaults to `1`. -/
theorem childExitStatus_none_is_one :
    childExitStatus none none = 1 := by
  rfl

/-- Theorem 4 (unbounded): non-zero exit status is never overwritten by cleanup failure. -/
theorem cleanupStatus_preserves_nonzero (k : Nat) (cleanupOk : Bool) :
    cleanupStatus (k + 1) cleanupOk = k + 1 := by
  cases cleanupOk <;> simp [cleanupStatus]

/-- Theorem 5 (complete finite domain): exit status `0` with cleanup failure becomes `2`. -/
theorem cleanupStatus_zero_failure_is_two :
    cleanupStatus 0 false = 2 := by
  rfl

/-- Theorem 6 (unbounded): successful cleanup preserves any exit status. -/
theorem cleanupStatus_ok_preserves (s : Nat) :
    cleanupStatus s true = s := by
  simp [cleanupStatus]

end F6CliNativeArgs
