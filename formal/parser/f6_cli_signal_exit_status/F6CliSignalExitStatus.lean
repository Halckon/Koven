namespace F6CliSignalExitStatus

def signalExitBase : Nat := 128

def isStandardSignal (s : Nat) : Bool :=
  1 <= s && s <= 127

def signalExitCode (s : Nat) : Nat :=
  signalExitBase + s

theorem signalExitCode_sigint :
    signalExitCode 2 = 130 := by
  rfl

theorem signalExitCode_sigterm :
    signalExitCode 15 = 143 := by
  rfl

theorem signalExitCode_nonzero (s : Nat) :
    signalExitCode s ≠ 0 := by
  unfold signalExitCode signalExitBase
  omega

theorem signalExitCode_standard_bounds (s : Nat)
    (h1 : 1 <= s) (h2 : s <= 127) :
    129 <= signalExitCode s ∧ signalExitCode s <= 255 := by
  unfold signalExitCode signalExitBase
  omega

theorem signalExitCode_injective (a b : Nat)
    (h : signalExitCode a = signalExitCode b) : a = b := by
  unfold signalExitCode signalExitBase at h
  omega

theorem isStandardSignal_zero_false :
    isStandardSignal 0 = false := by
  rfl

end F6CliSignalExitStatus
