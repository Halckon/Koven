namespace F6CodegenStringOperand

inductive Verdict where
  | valid
  | valueUnavailable
  | ownerLoanConflict
  | loanInactive
  deriving DecidableEq

def checkValueOperand (valueAvailable hasExclusiveLoan : Bool) : Verdict :=
  if !valueAvailable then .valueUnavailable
  else if hasExclusiveLoan then .ownerLoanConflict
  else .valid

def checkLoanOperand (loanActive : Bool) : Verdict :=
  if loanActive then .valid else .loanInactive

theorem valueOperand_valid_iff (avail excl : Bool) :
    checkValueOperand avail excl = .valid ↔ avail = true ∧ excl = false := by
  cases avail <;> cases excl <;> simp [checkValueOperand]

theorem valueOperand_unavailable_priority (excl : Bool) :
    checkValueOperand false excl = .valueUnavailable := by
  simp [checkValueOperand]

theorem valueOperand_exclusiveLoan_conflict :
    checkValueOperand true true = .ownerLoanConflict := rfl

theorem loanOperand_active_valid : checkLoanOperand true = .valid := rfl

theorem loanOperand_inactive_rejected : checkLoanOperand false = .loanInactive := rfl

theorem loanOperand_never_valueUnavailable (active : Bool) :
    checkLoanOperand active ≠ .valueUnavailable := by
  cases active <;> simp [checkLoanOperand]

end F6CodegenStringOperand
