namespace F6CodegenInoutAlias

def isExclusiveLoanDisjoint (sameLoan aliasesOverlap directFieldsDisjoint : Bool) : Bool :=
  (!sameLoan) && ((!aliasesOverlap) || directFieldsDisjoint)

def requiresLocalRootWriteback (targetMoveOnly isParamLoan usesHeapStorage : Bool) : Bool :=
  targetMoveOnly && (!isParamLoan) && (!usesHeapStorage)

def canActivateWriteback (valueAvail placeAvail alreadyPending : Bool) : Bool :=
  valueAvail && placeAvail && (!alreadyPending)

def isValueBlocked (hasPending pendingMatchesTake : Bool) : Bool :=
  hasPending && (!pendingMatchesTake)

theorem disjoint_sameLoan_false (aliasesOverlap directFieldsDisjoint : Bool) :
    isExclusiveLoanDisjoint true aliasesOverlap directFieldsDisjoint = false := by
  simp [isExclusiveLoanDisjoint]

theorem disjoint_nonOverlapping_true (directFieldsDisjoint : Bool) :
    isExclusiveLoanDisjoint false false directFieldsDisjoint = true := by
  simp [isExclusiveLoanDisjoint]

theorem disjoint_overlap_iff_directFieldsDisjoint (directFieldsDisjoint : Bool) :
    isExclusiveLoanDisjoint false true directFieldsDisjoint = true ↔
      directFieldsDisjoint = true := by
  simp [isExclusiveLoanDisjoint]

theorem requiresWriteback_iff_localMoveOnly (m p h : Bool) :
    requiresLocalRootWriteback m p h = true ↔ m = true ∧ p = false ∧ h = false := by
  cases m <;> cases p <;> cases h <;> simp [requiresLocalRootWriteback]

theorem activateWriteback_iff_available_and_fresh (v p a : Bool) :
    canActivateWriteback v p a = true ↔ v = true ∧ p = true ∧ a = false := by
  cases v <;> cases p <;> cases a <;> simp [canActivateWriteback]

theorem valueBlocked_iff_pending_and_not_take (p t : Bool) :
    isValueBlocked p t = true ↔ p = true ∧ t = false := by
  cases p <;> cases t <;> simp [isValueBlocked]

end F6CodegenInoutAlias
