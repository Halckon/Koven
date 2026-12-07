namespace F6CodegenRangeView

inductive SlotKind where
  | aggregateField
  | sequentialElement
  | mapKeyOrValue
  | sharedReferenceTarget
  | sharedOwnerPayload
  | closureCapture
  | callableSignatureValueOrReturn
  | other
  deriving DecidableEq

def isSlotForbidden : SlotKind → Bool
  | .other => false
  | _ => true

def isValidRangeSource (isLocalList : Bool) : Bool := isLocalList

theorem forbidden_iff_not_other (s : SlotKind) :
    isSlotForbidden s = true ↔ s ≠ .other := by
  cases s <;> simp [isSlotForbidden]

theorem other_slot_allowed : isSlotForbidden .other = false := rfl

theorem aggregateField_forbidden : isSlotForbidden .aggregateField = true := rfl

theorem closureCapture_forbidden : isSlotForbidden .closureCapture = true := rfl

theorem callableSignature_forbidden :
    isSlotForbidden .callableSignatureValueOrReturn = true := rfl

theorem rangeSource_iff_localList (b : Bool) :
    isValidRangeSource b = true ↔ b = true := by
  simp [isValidRangeSource]

end F6CodegenRangeView
