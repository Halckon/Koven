namespace F6CodegenRootExchangeGate

def exactProvenanceValid (nonempty rootsEqual exactPath : Bool) : Bool :=
  nonempty && rootsEqual && exactPath

def fieldExchangeLoanConflicts (sameLoan overlapsOwner disjoint : Bool) : Bool :=
  !sameLoan && overlapsOwner && !disjoint

def rootSwapOperandsDisjoint (uniqueCount loanCount : Nat) (hasOverlap : Bool) : Bool :=
  (uniqueCount == loanCount) && !hasOverlap

theorem exactProvenanceValid_iff (ne eq path : Bool) :
    exactProvenanceValid ne eq path = true ↔
      ne = true ∧ eq = true ∧ path = true := by
  cases ne <;> cases eq <;> cases path <;> simp [exactProvenanceValid]

theorem exactProvenanceValid_empty_false (eq path : Bool) :
    exactProvenanceValid false eq path = false := by
  simp [exactProvenanceValid]

theorem fieldExchangeLoanConflicts_same_false (overlaps disjoint : Bool) :
    fieldExchangeLoanConflicts true overlaps disjoint = false := by
  simp [fieldExchangeLoanConflicts]

theorem fieldExchangeLoanConflicts_disjoint_false (same overlaps : Bool) :
    fieldExchangeLoanConflicts same overlaps true = false := by
  cases same <;> cases overlaps <;> simp [fieldExchangeLoanConflicts]

theorem rootSwapOperandsDisjoint_iff (u c : Nat) (ov : Bool) :
    rootSwapOperandsDisjoint u c ov = true ↔ u = c ∧ ov = false := by
  cases ov <;> simp [rootSwapOperandsDisjoint]

theorem rootSwapOperandsDisjoint_overlap_false (u c : Nat) :
    rootSwapOperandsDisjoint u c true = false := by
  simp [rootSwapOperandsDisjoint]

end F6CodegenRootExchangeGate
