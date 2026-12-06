namespace F6CodegenAggUnionGate

inductive Ownership where
  | copyable
  | moveOnly
  deriving DecidableEq

def deriveOwnership (anyMoveOnly : Bool) : Ownership :=
  if anyMoveOnly then .moveOnly else .copyable

def isValidAggregate (declared : Ownership) (anyFieldMoveOnly : Bool) : Bool :=
  declared == deriveOwnership anyFieldMoveOnly

def isValidTaggedUnion (variantCount : Nat) (declared : Ownership) (anyVariantMoveOnly : Bool) : Bool :=
  (variantCount > 0) && isValidAggregate declared anyVariantMoveOnly

theorem derive_moveOnly_iff (b : Bool) :
    deriveOwnership b = .moveOnly ↔ b = true := by
  cases b <;> simp [deriveOwnership]

theorem aggregate_valid_iff_eq_derived (d : Ownership) (b : Bool) :
    isValidAggregate d b = true ↔ d = deriveOwnership b := by
  simp [isValidAggregate]

theorem taggedUnion_empty_invalid (d : Ownership) (b : Bool) :
    isValidTaggedUnion 0 d b = false := by
  simp [isValidTaggedUnion]

theorem taggedUnion_valid_iff (n : Nat) (d : Ownership) (b : Bool) :
    isValidTaggedUnion n d b = true ↔ n > 0 ∧ d = deriveOwnership b := by
  simp [isValidTaggedUnion, isValidAggregate, Bool.and_eq_true]

theorem copyable_fields_derive_copyable :
    deriveOwnership false = .copyable := rfl

theorem moveOnly_field_forces_moveOnly :
    deriveOwnership true = .moveOnly := rfl

end F6CodegenAggUnionGate
