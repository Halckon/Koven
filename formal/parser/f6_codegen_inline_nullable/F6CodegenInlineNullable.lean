namespace F6CodegenInlineNullable

inductive InnerKind where
  | scalarOrUninhabited
  | aggregate
  | taggedUnion
  | nichePointerOwner
  | unsupported
  deriving DecidableEq, Repr

def classifyNiche (kind : InnerKind) (hasPresence : Bool) : Option Bool :=
  match kind with
  | .scalarOrUninhabited => some false
  | .taggedUnion => some false
  | .aggregate => if hasPresence then none else some false
  | .nichePointerOwner => some true
  | .unsupported => none

def validRangeEndpoint (isSigned : Bool) (bits : Nat) : Bool :=
  isSigned && (bits == 32 || bits == 64)

theorem niche_true_iff_pointer_owner (kind : InnerKind) (hasPresence : Bool) :
    classifyNiche kind hasPresence = some true ↔ kind = .nichePointerOwner := by
  cases kind <;> cases hasPresence <;> simp [classifyNiche]

theorem niche_aggregate_with_presence_none :
    classifyNiche .aggregate true = none := by
  rfl

theorem niche_unsupported_always_none (hasPresence : Bool) :
    classifyNiche .unsupported hasPresence = none := by
  rfl

theorem rangeEndpoint_unsigned_false (bits : Nat) :
    validRangeEndpoint false bits = false := by
  rfl

theorem rangeEndpoint_32_64_valid :
    validRangeEndpoint true 32 = true ∧ validRangeEndpoint true 64 = true := by
  decide

theorem rangeEndpoint_iff (isSigned : Bool) (bits : Nat) :
    validRangeEndpoint isSigned bits = true ↔ isSigned = true ∧ (bits = 32 ∨ bits = 64) := by
  cases isSigned with
  | false => simp [validRangeEndpoint]
  | true =>
    by_cases h32 : bits = 32 <;> by_cases h64 : bits = 64 <;>
      simp [validRangeEndpoint, h32, h64]

end F6CodegenInlineNullable
