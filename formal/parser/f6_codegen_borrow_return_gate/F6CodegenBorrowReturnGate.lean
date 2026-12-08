namespace F6CodegenBorrowReturnGate

inductive ReturnPrecheck where
  | checkOriginChain
  | returnTypeMismatch
  | loanInactive
  | loanDependencyActive
  deriving DecidableEq

inductive CallLoanVerdict where
  | valid
  | loanInactive
  | loanDependencyActive
  deriving DecidableEq

def checkReturnPrecheck (rootsMatch loanActive hasDep : Bool) : ReturnPrecheck :=
  if !rootsMatch then .returnTypeMismatch
  else if !loanActive then .loanInactive
  else if hasDep then .loanDependencyActive
  else .checkOriginChain

def checkCallLoan (loanActive isExcl hasDep : Bool) : CallLoanVerdict :=
  if !loanActive then .loanInactive
  else if isExcl && hasDep then .loanDependencyActive
  else .valid

theorem returnPrecheck_ok_iff (roots active dep : Bool) :
    checkReturnPrecheck roots active dep = .checkOriginChain ↔
      roots = true ∧ active = true ∧ dep = false := by
  cases roots <;> cases active <;> cases dep <;> simp [checkReturnPrecheck]

theorem returnPrecheck_roots_priority (active dep : Bool) :
    checkReturnPrecheck false active dep = .returnTypeMismatch := by
  simp [checkReturnPrecheck]

theorem returnPrecheck_inactive_priority (dep : Bool) :
    checkReturnPrecheck true false dep = .loanInactive := by
  simp [checkReturnPrecheck]

theorem callLoan_valid_iff (active excl dep : Bool) :
    checkCallLoan active excl dep = .valid ↔
      active = true ∧ (excl = false ∨ dep = false) := by
  cases active <;> cases excl <;> cases dep <;> simp [checkCallLoan]

theorem callLoan_inactive_priority (excl dep : Bool) :
    checkCallLoan false excl dep = .loanInactive := by
  simp [checkCallLoan]

theorem callLoan_shared_active_valid (dep : Bool) :
    checkCallLoan true false dep = .valid := by
  simp [checkCallLoan]

end F6CodegenBorrowReturnGate
