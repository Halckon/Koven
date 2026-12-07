namespace F6CodegenMapAdmission

inductive MapValueKind where
  | storableOwner
  | sharedReference
  deriving DecidableEq

inductive NullableInnerKind where
  | heapOwner
  | sharedOwner
  | other
  deriving DecidableEq

def isValidMapValue : MapValueKind → Bool
  | .storableOwner => true
  | .sharedReference => false

def isValidNullableMapEntry (validLocal overlapsResult uniqueInner : Bool) : Bool :=
  validLocal && (!overlapsResult) && uniqueInner

def isValidNullableHandleInner (sameModule defined : Bool) (kind : NullableInnerKind) : Bool :=
  sameModule && defined &&
    match kind with
    | .heapOwner => true
    | .sharedOwner => true
    | .other => false

theorem mapValue_storableOwner_valid : isValidMapValue .storableOwner = true := rfl

theorem mapValue_sharedRef_rejected : isValidMapValue .sharedReference = false := rfl

theorem nullableMap_iff_all_three (v o u : Bool) :
    isValidNullableMapEntry v o u = true ↔ v = true ∧ o = false ∧ u = true := by
  cases v <;> cases o <;> cases u <;> simp [isValidNullableMapEntry]

theorem nullableMap_overlap_rejected (v u : Bool) :
    isValidNullableMapEntry v true u = false := by
  simp [isValidNullableMapEntry]

theorem nullableHandle_iff_defined_local_owner (sameModule defined : Bool)
    (kind : NullableInnerKind) :
    isValidNullableHandleInner sameModule defined kind = true ↔
      sameModule = true ∧ defined = true ∧ (kind = .heapOwner ∨ kind = .sharedOwner) := by
  cases sameModule <;> cases defined <;> cases kind <;> simp [isValidNullableHandleInner]

theorem nullableHandle_other_rejected (sameModule defined : Bool) :
    isValidNullableHandleInner sameModule defined .other = false := by
  simp [isValidNullableHandleInner]

end F6CodegenMapAdmission
