/-!
# F6 Codegen Loan Mutation & Shared Reborrow Contract — Machine-Checked Proofs (SPEC-0678)
-/

namespace F6CodegenLoanMutationContract

inductive LoanWriteOwnership where
  | copyable
  | moveOnly
  | other
  deriving DecidableEq

def loanMutateContractHolds (empty isExcl valMatch firstClass : Bool) (own : LoanWriteOwnership) : Bool :=
  empty && isExcl && valMatch && firstClass && decide (own = .copyable)

def loanReplaceContractHolds (empty isExcl valMatch firstClass : Bool) (own : LoanWriteOwnership) : Bool :=
  empty && isExcl && valMatch && firstClass && decide (own = .moveOnly)

def sharedReborrowTargetAllowed (eq srcString destNiche : Bool) : Bool :=
  eq || (srcString && destNiche)

def consumeOrDropContractHolds (empty isRangeView : Bool) : Bool :=
  empty && !isRangeView

theorem loanMutate_and_loanReplace_disjoint (e x v f : Bool) (o : LoanWriteOwnership) :
    ¬ (loanMutateContractHolds e x v f o = true ∧ loanReplaceContractHolds e x v f o = true) := by
  cases o <;> simp [loanMutateContractHolds, loanReplaceContractHolds]

theorem loanMutate_requires_copyable_exclusive (e x v f : Bool) (o : LoanWriteOwnership) :
    loanMutateContractHolds e x v f o = true → x = true ∧ o = .copyable := by
  cases e <;> cases x <;> cases v <;> cases f <;> cases o <;> simp [loanMutateContractHolds]

theorem loanReplace_requires_moveOnly_exclusive (e x v f : Bool) (o : LoanWriteOwnership) :
    loanReplaceContractHolds e x v f o = true → x = true ∧ o = .moveOnly := by
  cases e <;> cases x <;> cases v <;> cases f <;> cases o <;> simp [loanReplaceContractHolds]

theorem sharedReborrow_equal_types_ok (s n : Bool) :
    sharedReborrowTargetAllowed true s n = true := rfl

theorem sharedReborrow_unequal_requires_string_niche (s n : Bool) :
    sharedReborrowTargetAllowed false s n = true ↔ s = true ∧ n = true := by
  cases s <;> cases n <;> simp [sharedReborrowTargetAllowed]

theorem consumeOrDrop_rejects_rangeView (e : Bool) :
    consumeOrDropContractHolds e true = false := by
  cases e <;> rfl

end F6CodegenLoanMutationContract
