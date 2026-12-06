namespace F6CodegenScopedEffect

def isSingleUnitExitHeader (blockCount : Nat)
    (neverRet hasRecv retEmpty hasBorrowRet hasCarrierRet hasAbort retValsEmpty : Bool) : Bool :=
  (blockCount == 1) && (!neverRet) && (!hasRecv) && retEmpty &&
    (!hasBorrowRet) && (!hasCarrierRet) && (!hasAbort) && retValsEmpty

def isAcyclicVisitComplete (visited total : Nat) : Bool :=
  visited == total

def isFiniteListThunkComplete (called openLoansEmpty : Bool) : Bool :=
  called && openLoansEmpty

def isSourcePacksCertified (foundAnyPack : Bool) : Bool :=
  foundAnyPack

theorem singleUnitExit_iff_all_eight (bc : Nat) (nr hr re hb hc ha rv : Bool) :
    isSingleUnitExitHeader bc nr hr re hb hc ha rv = true ↔
      bc = 1 ∧ nr = false ∧ hr = false ∧ re = true ∧
        hb = false ∧ hc = false ∧ ha = false ∧ rv = true := by
  simp [isSingleUnitExitHeader, Bool.and_eq_true, and_assoc]

theorem singleUnitExit_multiBlock_false (bc : Nat) (h : bc ≠ 1)
    (nr hr re hb hc ha rv : Bool) :
    isSingleUnitExitHeader bc nr hr re hb hc ha rv = false := by
  have hne : (bc == 1) = false := beq_false_of_ne h
  simp [isSingleUnitExitHeader, hne]

theorem singleUnitExit_abort_false (bc : Nat) (nr hr re hb hc rv : Bool) :
    isSingleUnitExitHeader bc nr hr re hb hc true rv = false := by
  simp [isSingleUnitExitHeader]

theorem acyclicVisit_iff_eq (visited total : Nat) :
    isAcyclicVisitComplete visited total = true ↔ visited = total := by
  simp [isAcyclicVisitComplete]

theorem finiteListThunk_iff_both (called openLoansEmpty : Bool) :
    isFiniteListThunkComplete called openLoansEmpty = true ↔
      called = true ∧ openLoansEmpty = true := by
  cases called <;> cases openLoansEmpty <;> simp [isFiniteListThunkComplete]

theorem sourcePacks_empty_false : isSourcePacksCertified false = false := rfl

end F6CodegenScopedEffect
