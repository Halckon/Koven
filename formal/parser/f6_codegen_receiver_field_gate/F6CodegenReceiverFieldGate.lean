namespace F6CodegenReceiverFieldGate

inductive ReadVerdict where
  | valid
  | loanInactive
  | loanDependencyActive
  deriving DecidableEq

inductive LoanPrecheck where
  | loanInactive
  | sharedPassthrough
  | invalidInoutBase
  | checkDependents
  deriving DecidableEq

inductive ExchangeProvenance where
  | valid
  | missingFieldProjection
  | notCurrentReceiver
  deriving DecidableEq

def checkRead (active excl hasDep : Bool) : ReadVerdict :=
  if !active then .loanInactive
  else if excl && hasDep then .loanDependencyActive
  else .valid

def checkPrecheck (active isShared isInout : Bool) : LoanPrecheck :=
  if !active then .loanInactive
  else if isShared then .sharedPassthrough
  else if !isInout then .invalidInoutBase
  else .checkDependents

def checkProvenance (hasParents allCurrent : Bool) : ExchangeProvenance :=
  if !hasParents then .missingFieldProjection
  else if !allCurrent then .notCurrentReceiver
  else .valid

theorem read_valid_iff (active excl dep : Bool) :
    checkRead active excl dep = .valid ↔
      active = true ∧ (excl = false ∨ dep = false) := by
  cases active <;> cases excl <;> cases dep <;> simp [checkRead]

theorem read_shared_active_valid (dep : Bool) :
    checkRead true false dep = .valid := by
  simp [checkRead]

theorem precheck_inactive_priority (isShared isInout : Bool) :
    checkPrecheck false isShared isInout = .loanInactive := by
  simp [checkPrecheck]

theorem precheck_shared_passthrough (isInout : Bool) :
    checkPrecheck true true isInout = .sharedPassthrough := by
  simp [checkPrecheck]

theorem precheck_checkDependents_iff (active isShared isInout : Bool) :
    checkPrecheck active isShared isInout = .checkDependents ↔
      active = true ∧ isShared = false ∧ isInout = true := by
  cases active <;> cases isShared <;> cases isInout <;> simp [checkPrecheck]

theorem provenance_valid_iff (hasParents allCurrent : Bool) :
    checkProvenance hasParents allCurrent = .valid ↔
      hasParents = true ∧ allCurrent = true := by
  cases hasParents <;> cases allCurrent <;> simp [checkProvenance]

end F6CodegenReceiverFieldGate
