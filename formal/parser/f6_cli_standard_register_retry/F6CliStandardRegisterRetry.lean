namespace F6CliStandardRegisterRetry

def maxAttempts (existing : Nat) : Nat :=
  existing + 1

def shouldRetry (isDup : Bool) (suffix existing : Nat) : Bool :=
  isDup && (1 <= suffix) && (suffix <= existing)

theorem maxAttempts_gt_existing (existing : Nat) :
    existing < maxAttempts existing := by
  unfold maxAttempts
  omega

theorem maxAttempts_zero_is_one :
    maxAttempts 0 = 1 := by
  rfl

theorem shouldRetry_non_dup_false (suffix existing : Nat) :
    shouldRetry false suffix existing = false := by
  rfl

theorem shouldRetry_zero_suffix_false (isDup : Bool) (existing : Nat) :
    shouldRetry isDup 0 existing = false := by
  cases isDup <;> rfl

theorem shouldRetry_past_existing_false (isDup : Bool) (existing k : Nat) :
    shouldRetry isDup (existing + k + 1) existing = false := by
  cases isDup with
  | false => rfl
  | true =>
    have h : ¬(existing + k + 1 <= existing) := by omega
    simp [shouldRetry, h]

theorem shouldRetry_in_range_true (suffix existing : Nat)
    (h1 : 1 <= suffix) (h2 : suffix <= existing) :
    shouldRetry true suffix existing = true := by
  simp [shouldRetry, h1, h2]

end F6CliStandardRegisterRetry
