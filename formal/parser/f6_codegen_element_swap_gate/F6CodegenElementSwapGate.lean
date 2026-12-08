namespace F6CodegenElementSwapGate

inductive ProviderVerdict where
  | valid
  | loanInactive
  | exclusiveRequiresInoutParam
  deriving DecidableEq

def checkProvider (loanActive isExclusive isParamLoan : Bool) : ProviderVerdict :=
  if !loanActive then .loanInactive
  else if isExclusive && !isParamLoan then .exclusiveRequiresInoutParam
  else .valid

def providerConflicts (providerActive reqExcl providerExcl : Bool) : Bool :=
  !providerActive || (reqExcl && !providerExcl)

def loanConflicts (sameOrigin overlap disjoint reqExcl existingExcl : Bool) : Bool :=
  !sameOrigin && overlap && !disjoint && (reqExcl || existingExcl)

def projectedSwapValid (sameLoan overlap disjoint allMutable : Bool) : Bool :=
  !sameLoan && (!overlap || disjoint) && allMutable

theorem provider_valid_iff (active excl param : Bool) :
    checkProvider active excl param = .valid ↔
      active = true ∧ (excl = false ∨ param = true) := by
  cases active <;> cases excl <;> cases param <;> simp [checkProvider]

theorem provider_inactive_priority (excl param : Bool) :
    checkProvider false excl param = .loanInactive := by
  simp [checkProvider]

theorem providerConflicts_inactive_true (reqExcl provExcl : Bool) :
    providerConflicts false reqExcl provExcl = true := by
  simp [providerConflicts]

theorem loanConflicts_disjoint_false (sameOrigin overlap reqExcl exExcl : Bool) :
    loanConflicts sameOrigin overlap true reqExcl exExcl = false := by
  cases sameOrigin <;> cases overlap <;> cases reqExcl <;> cases exExcl <;> simp [loanConflicts]

theorem loanConflicts_shared_pair_false (sameOrigin overlap disjoint : Bool) :
    loanConflicts sameOrigin overlap disjoint false false = false := by
  cases sameOrigin <;> cases overlap <;> cases disjoint <;> simp [loanConflicts]

theorem projectedSwapValid_sameLoan_false (overlap disjoint allMut : Bool) :
    projectedSwapValid true overlap disjoint allMut = false := by
  simp [projectedSwapValid]

end F6CodegenElementSwapGate
