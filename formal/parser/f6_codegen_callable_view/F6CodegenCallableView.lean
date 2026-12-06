namespace F6CodegenCallableView

inductive ParamKind where
  | sharedLoan
  | exclusiveLoan
  | value
  | place
  deriving DecidableEq

inductive SlotKind where
  | ret
  | aggregateField
  | taggedUnionVariant
  | sequentialElement
  | mapKeyOrValue
  | nullableInner
  | heapOwnerPayload
  | sharedOwnerPayload
  | ownedClosureCapture
  | sharedClosureCapture
  deriving DecidableEq

def isParamAllowed : ParamKind → Bool
  | .sharedLoan => true
  | _ => false

def isReturnAllowed : Bool := false

def isSlotAllowed : SlotKind → Bool
  | .sharedClosureCapture => true
  | _ => false

theorem param_sharedLoan_allowed : isParamAllowed .sharedLoan = true := rfl

theorem param_exclusiveLoan_rejected : isParamAllowed .exclusiveLoan = false := rfl

theorem param_value_rejected : isParamAllowed .value = false := rfl

theorem param_place_rejected : isParamAllowed .place = false := rfl

theorem return_always_rejected : isReturnAllowed = false := rfl

theorem slot_iff_sharedClosureCapture (s : SlotKind) :
    isSlotAllowed s = true ↔ s = .sharedClosureCapture := by
  cases s <;> simp [isSlotAllowed]

end F6CodegenCallableView
