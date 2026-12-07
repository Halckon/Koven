/-!
# F6 Codegen Ownership Consume & Live-In Dominance Gate — Machine-Checked Proofs (SPEC-0673)
-/

namespace F6CodegenOwnershipConsumeGate

inductive ConsumeValueStatus where
  | allowedCopyable
  | consumedMoveOnly
  | valueUnavailable
  | ownerLoanConflict
  deriving DecidableEq

def checkConsumeValue (isMoveOnly valueAvailable hasConflictingLoan : Bool) : ConsumeValueStatus :=
  if !isMoveOnly then
    .allowedCopyable
  else if !valueAvailable then
    .valueUnavailable
  else if hasConflictingLoan then
    .ownerLoanConflict
  else
    .consumedMoveOnly

def isHiddenLinearLiveIn (isLinear isEntryLoanParam defEqUse : Bool) : Bool :=
  isLinear && !isEntryLoanParam && !defEqUse

def shouldRetainLoanAtExit (isDerived rootedInEntryParam : Bool) : Bool :=
  isDerived || !rootedInEntryParam

theorem consumeValue_copyable_always_allowed (a c : Bool) :
    checkConsumeValue false a c = .allowedCopyable := rfl

theorem consumeValue_unavailable_precedes_loanConflict (c : Bool) :
    checkConsumeValue true false c = .valueUnavailable := rfl

theorem consumeValue_consumed_iff (mo a c : Bool) :
    checkConsumeValue mo a c = .consumedMoveOnly ↔
      mo = true ∧ a = true ∧ c = false := by
  cases mo <;> cases a <;> cases c <;> simp [checkConsumeValue]

theorem hiddenLinearLiveIn_same_block_false (lin el : Bool) :
    isHiddenLinearLiveIn lin el true = false := by
  cases lin <;> cases el <;> rfl

theorem hiddenLinearLiveIn_entry_loan_param_false (lin de : Bool) :
    isHiddenLinearLiveIn lin true de = false := by
  cases lin <;> cases de <;> rfl

theorem retainLoanAtExit_derived_always_true (r : Bool) :
    shouldRetainLoanAtExit true r = true := rfl

end F6CodegenOwnershipConsumeGate
