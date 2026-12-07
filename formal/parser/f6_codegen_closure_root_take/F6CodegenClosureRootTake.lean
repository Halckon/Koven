namespace F6CodegenClosureRootTake

inductive RootTakeVerdict where
  | ready
  | ambiguousCaptures
  | loanInactive
  | ownerLoanConflict
  deriving DecidableEq

inductive SharedCaptureVerdict where
  | valid
  | loanInactive
  | ownerLoanConflict
  deriving DecidableEq

def checkRootTake (diff overlap inactive holder : Bool) : RootTakeVerdict :=
  if diff && overlap then .ambiguousCaptures
  else if inactive then .loanInactive
  else if diff && holder then .ownerLoanConflict
  else .ready

def checkSharedCapture (active holder : Bool) : SharedCaptureVerdict :=
  if !active then .loanInactive
  else if holder then .ownerLoanConflict
  else .valid

theorem rootTake_ready_iff (diff overlap inactive holder : Bool) :
    checkRootTake diff overlap inactive holder = .ready ↔
      (diff = false ∨ overlap = false) ∧ inactive = false ∧ (diff = false ∨ holder = false) := by
  cases diff <;> cases overlap <;> cases inactive <;> cases holder <;> simp [checkRootTake]

theorem rootTake_ambiguous_priority (inactive holder : Bool) :
    checkRootTake true true inactive holder = .ambiguousCaptures := by
  simp [checkRootTake]

theorem rootTake_sameOwner_ignores_overlap_and_holder (overlap inactive holder : Bool) :
    checkRootTake false overlap inactive holder =
      if inactive then .loanInactive else .ready := by
  cases overlap <;> cases inactive <;> cases holder <;> simp [checkRootTake]

theorem sharedCapture_valid_iff (active holder : Bool) :
    checkSharedCapture active holder = .valid ↔
      active = true ∧ holder = false := by
  cases active <;> cases holder <;> simp [checkSharedCapture]

theorem sharedCapture_inactive_priority (holder : Bool) :
    checkSharedCapture false holder = .loanInactive := by
  simp [checkSharedCapture]

theorem sharedCapture_active_holder_conflict :
    checkSharedCapture true true = .ownerLoanConflict := rfl

end F6CodegenClosureRootTake
