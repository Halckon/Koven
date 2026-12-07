/-!
# F6 Codegen Exclusive Loan Conflict & Nullable Branch Precedence — Machine-Checked Proofs (SPEC-0674)
-/

namespace F6CodegenExclusiveLoanConflict

inductive NullableLoanBranchStatus where
  | ok
  | loanInactive
  | suspendedRootUse
  deriving DecidableEq

def placeExclusiveLoanConflicts (isExclusive aliasesOverlap disjointElements sameOriginOrAncestor : Bool) : Bool :=
  isExclusive && aliasesOverlap && !disjointElements && !sameOriginOrAncestor

def checkNullableLoanBranch (loanActive hasSuspendedRootUse : Bool) : NullableLoanBranchStatus :=
  if !loanActive then
    .loanInactive
  else if hasSuspendedRootUse then
    .suspendedRootUse
  else
    .ok

def terminatorChecksPendingWritebacks (isAbort isUnreachable : Bool) : Bool :=
  !isAbort && !isUnreachable

theorem placeExclusiveConflict_shared_false (ov dj anc : Bool) :
    placeExclusiveLoanConflicts false ov dj anc = false := rfl

theorem placeExclusiveConflict_disjoint_elements_false (ex ov anc : Bool) :
    placeExclusiveLoanConflicts ex ov true anc = false := by
  cases ex <;> cases ov <;> cases anc <;> rfl

theorem placeExclusiveConflict_provider_ancestor_false (ex ov dj : Bool) :
    placeExclusiveLoanConflicts ex ov dj true = false := by
  cases ex <;> cases ov <;> cases dj <;> rfl

theorem nullableLoanBranch_inactive_precedes_suspended (s : Bool) :
    checkNullableLoanBranch false s = .loanInactive := rfl

theorem nullableLoanBranch_ok_iff (a s : Bool) :
    checkNullableLoanBranch a s = .ok ↔ a = true ∧ s = false := by
  cases a <;> cases s <;> simp [checkNullableLoanBranch]

theorem terminatorWritebacks_abort_or_unreachable_false (a u : Bool) (h : a = true ∨ u = true) :
    terminatorChecksPendingWritebacks a u = false := by
  rcases h with rfl | rfl
  · rfl
  · cases a <;> rfl

end F6CodegenExclusiveLoanConflict
