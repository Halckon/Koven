namespace F6CliSelectorGuard

def validSelector (segCount : Nat) (allValid : Bool) : Bool :=
  (segCount >= 1) && allValid

theorem selector_zero_rejected (allValid : Bool) :
    validSelector 0 allValid = false := by
  rfl

theorem selector_invalid_segment_rejected (segCount : Nat) :
    validSelector segCount false = false := by
  simp [validSelector]

theorem selector_single_valid :
    validSelector 1 true = true := by
  rfl

theorem selector_positive_valid (k : Nat) :
    validSelector (k + 1) true = true := by
  simp [validSelector]

theorem selector_valid_iff (segCount : Nat) (allValid : Bool) :
    validSelector segCount allValid = true ↔ segCount >= 1 ∧ allValid = true := by
  cases segCount <;> cases allValid <;> simp [validSelector]

theorem selector_nonempty_of_valid (segCount : Nat) (allValid : Bool)
    (h : validSelector segCount allValid = true) : segCount ≥ 1 := by
  have hiff := (selector_valid_iff segCount allValid).mp h
  exact hiff.1

end F6CliSelectorGuard
