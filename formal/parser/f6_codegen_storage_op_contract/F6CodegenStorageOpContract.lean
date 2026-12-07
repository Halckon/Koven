/-!
# F6 Codegen Storage Operation Contract — Machine-Checked Proofs (SPEC-0665)
-/

namespace F6CodegenStorageOpContract

inductive NullableLoanTargetKind where
  | nullableHandleToSharedOwner
  | nullableHandleOther
  | inlineNullable
  | mapResult
  | nullableString
  | other
  deriving DecidableEq

def isExchangeableStorageType (isFirstClass isUnit isConcreteClosure : Bool) : Bool :=
  (isFirstClass || isUnit) && !isConcreteClosure

def elementSwapResultMatches (loansOk hasRoot rootMatches resMatches empty : Bool) : Bool :=
  if !loansOk then
    false
  else if hasRoot then
    rootMatches && resMatches
  else
    empty

def nullableLoanPresenceAllowed (isShared isExclusive : Bool) (target : NullableLoanTargetKind) (resultIsBool : Bool) : Bool :=
  if !resultIsBool then
    false
  else if isShared then
    match target with
    | .nullableHandleToSharedOwner | .nullableHandleOther | .inlineNullable | .mapResult | .nullableString => true
    | _ => false
  else if isExclusive then
    match target with
    | .nullableHandleToSharedOwner | .nullableString => true
    | _ => false
  else
    false

def fieldExchangeContractHolds (fc unit closure replMatch loanOk resOk : Bool) : Bool :=
  isExchangeableStorageType fc unit closure && replMatch && loanOk && resOk

theorem exchangeableStorage_rejects_closure (fc unit : Bool) :
    isExchangeableStorageType fc unit true = false := by
  cases fc <;> cases unit <;> rfl

theorem exchangeableStorage_unit_nonclosure_ok (fc : Bool) :
    isExchangeableStorageType fc true false = true := by
  cases fc <;> rfl

theorem elementSwap_without_root_requires_empty (loansOk rm resm empty : Bool) :
    elementSwapResultMatches loansOk false rm resm empty = true → empty = true := by
  cases loansOk <;> cases empty <;> simp [elementSwapResultMatches]

theorem elementSwap_with_root_requires_target (loansOk rm resm empty : Bool) :
    elementSwapResultMatches loansOk true rm resm empty = true → rm = true ∧ resm = true := by
  cases loansOk <;> cases rm <;> cases resm <;> simp [elementSwapResultMatches]

theorem nullableLoanPresence_exclusive_rejects_inline (rb : Bool) :
    nullableLoanPresenceAllowed false true .inlineNullable rb = false := by
  cases rb <;> rfl

theorem fieldExchange_requires_exchangeable_and_exclusive (fc u c rm lo ro : Bool) :
    fieldExchangeContractHolds fc u c rm lo ro = true →
      isExchangeableStorageType fc u c = true ∧ lo = true := by
  cases fc <;> cases u <;> cases c <;> cases rm <;> cases lo <;> cases ro <;>
    simp [fieldExchangeContractHolds, isExchangeableStorageType]

end F6CodegenStorageOpContract
