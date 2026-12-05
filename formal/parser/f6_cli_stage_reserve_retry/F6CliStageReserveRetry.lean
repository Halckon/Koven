namespace F6CliStageReserveRetry

inductive StageReserveAction where
  | created
  | retry
  | exhausted
  | propagateError
  deriving DecidableEq, Repr

def classifyAttempt (ok alreadyExists : Bool) (attempt maxAttempts : Nat) : StageReserveAction :=
  if ok then .created
  else if !alreadyExists then .propagateError
  else if attempt + 1 < maxAttempts then .retry
  else .exhausted

theorem stage_ok_always_created (alreadyExists : Bool) (attempt maxAttempts : Nat) :
    classifyAttempt true alreadyExists attempt maxAttempts = .created := by
  rfl

theorem stage_other_error_propagates (attempt maxAttempts : Nat) :
    classifyAttempt false false attempt maxAttempts = .propagateError := by
  rfl

theorem stage_retries_while_under_bound (attempt maxAttempts : Nat)
    (h : attempt + 1 < maxAttempts) :
    classifyAttempt false true attempt maxAttempts = .retry := by
  simp [classifyAttempt, h]

theorem stage_exhausted_at_bound (attempt maxAttempts : Nat)
    (h : maxAttempts <= attempt + 1) :
    classifyAttempt false true attempt maxAttempts = .exhausted := by
  have hnot : ¬(attempt + 1 < maxAttempts) := by omega
  simp [classifyAttempt, hnot]

theorem stage_last_of_128_exhausted :
    classifyAttempt false true 127 128 = .exhausted := by
  rfl

theorem stage_zero_max_never_retries (ok alreadyExists : Bool) (attempt : Nat) :
    classifyAttempt ok alreadyExists attempt 0 ≠ .retry := by
  cases ok <;> cases alreadyExists <;> simp [classifyAttempt]

end F6CliStageReserveRetry
