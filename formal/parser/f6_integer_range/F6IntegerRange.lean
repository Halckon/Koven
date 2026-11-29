/-!
# F6 Slice 38: Integer Builtin & Integer Range Operation Selection Kernel

Zero-Mathlib Lean 4 (`v4.14.0`) model mirroring
`crates/lang-frontend/src/type_checking/integer.rs` and
`crates/lang-frontend/src/type_checking/integer_range.rs`.
-/

namespace F6IntegerRange

inductive BuiltinType where
  | byte | short | int | long
  | ubyte | ushort | uint | ulong
  | float | double | boolean | char | string | unit | nothing | any
  | intRange | longRange
  deriving DecidableEq, Repr

inductive BinaryOperator where
  | multiply | divide | remainder | add | subtract
  | shl | shr | ushr | bitwiseAnd | bitwiseXor | bitwiseOr
  | inclusiveRange | exclusiveRange | toOp | elvis
  | inOp | notIn | less | greater | lessEqual | greaterEqual
  | equal | notEqual | logicalAnd | logicalOr
  deriving DecidableEq, Repr

inductive RangeOpKind where
  | inclusive
  | exclusive
  | contains
  | notContains
  | equal
  | notEqual
  deriving DecidableEq, Repr

def isIntegerBuiltin : BuiltinType → Bool
  | .byte | .short | .int | .long | .ubyte | .ushort | .uint | .ulong => true
  | _ => false

def rangeEndpoint : BuiltinType → Option BuiltinType
  | .intRange => some .int
  | .longRange => some .long
  | _ => none

def rangeOpOperator : RangeOpKind → BinaryOperator
  | .inclusive => .inclusiveRange
  | .exclusive => .exclusiveRange
  | .contains => .inOp
  | .notContains => .notIn
  | .equal => .equal
  | .notEqual => .notEqual

def selectRangeOp
    (op : BinaryOperator) (left right : Option BuiltinType) :
    Option (Option (RangeOpKind × BuiltinType)) :=
  match op with
  | .inclusiveRange =>
      match left, right with
      | some .int, some .int => some (some (.inclusive, .intRange))
      | some .long, some .long => some (some (.inclusive, .longRange))
      | _, _ => some none
  | .exclusiveRange =>
      match left, right with
      | some .int, some .int => some (some (.exclusive, .intRange))
      | some .long, some .long => some (some (.exclusive, .longRange))
      | _, _ => some none
  | .inOp =>
      match right.bind rangeEndpoint with
      | some ep => if left == some ep then some (some (.contains, .boolean)) else some none
      | none => none
  | .notIn =>
      match right.bind rangeEndpoint with
      | some ep => if left == some ep then some (some (.notContains, .boolean)) else some none
      | none => none
  | .equal =>
      if (left.bind rangeEndpoint).isSome || (right.bind rangeEndpoint).isSome then
        if left == right then some (some (.equal, .boolean)) else some none
      else
        none
  | .notEqual =>
      if (left.bind rangeEndpoint).isSome || (right.bind rangeEndpoint).isSome then
        if left == right then some (some (.notEqual, .boolean)) else some none
      else
        none
  | _ => none

/-- Theorem 1 (`complete finite domain`): `rangeEndpoint` maps only `intRange`/`longRange` to
    strictly-integer endpoints, and integer builtins are disjoint from range types. -/
theorem isIntegerBuiltin_and_rangeEndpoint_sound (b : BuiltinType) :
    (∀ ep, rangeEndpoint b = some ep → isIntegerBuiltin ep = true ∧ isIntegerBuiltin b = false) ∧
    (rangeEndpoint b = some .int ↔ b = .intRange) ∧
    (rangeEndpoint b = some .long ↔ b = .longRange) := by
  cases b <;> simp [rangeEndpoint, isIntegerBuiltin]

/-- Theorem 2 (`complete finite domain`): `rangeOpOperator` is injective on `RangeOpKind`. -/
theorem rangeOpOperator_injective (k1 k2 : RangeOpKind) :
    rangeOpOperator k1 = rangeOpOperator k2 → k1 = k2 := by
  cases k1 <;> cases k2 <;> decide

/-- Theorem 3 (`complete finite domain`): Range construction operators (`..` / `..<`) always
    claim dispatch and succeed iff both sides are `(Int, Int)` or `(Long, Long)`. -/
theorem selectRangeOp_construction_exact
    (isInclusive : Bool) (left right : Option BuiltinType) :
    let op := if isInclusive then BinaryOperator.inclusiveRange else BinaryOperator.exclusiveRange
    let k := if isInclusive then RangeOpKind.inclusive else RangeOpKind.exclusive
    (selectRangeOp op left right = some (some (k, .intRange)) ↔
      left = some .int ∧ right = some .int) ∧
    (selectRangeOp op left right = some (some (k, .longRange)) ↔
      left = some .long ∧ right = some .long) ∧
    (selectRangeOp op left right ≠ none) := by
  cases isInclusive <;> cases left with
  | none => cases right with | none => decide | some r => cases r <;> decide
  | some l => cases l <;> cases right with | none => decide | some r => cases r <;> decide

/-- Theorem 4 (`complete finite domain`): `in` / `!in` claim dispatch iff RHS is a range type
    and succeed with `Boolean` iff LHS matches its endpoint type. -/
theorem selectRangeOp_membership_exact
    (isIn : Bool) (left right : Option BuiltinType) :
    let op := if isIn then BinaryOperator.inOp else BinaryOperator.notIn
    let k := if isIn then RangeOpKind.contains else RangeOpKind.notContains
    (selectRangeOp op left right = none ↔ (right.bind rangeEndpoint).isNone) ∧
    (selectRangeOp op left right = some (some (k, .boolean)) ↔
      (right.bind rangeEndpoint).isSome ∧ left = right.bind rangeEndpoint) := by
  cases isIn <;> cases left with
  | none => cases right with | none => decide | some r => cases r <;> decide
  | some l => cases l <;> cases right with | none => decide | some r => cases r <;> decide

/-- Theorem 5 (`complete finite domain`): `==` / `!=` claim range dispatch iff either operand
    is a range type and succeed with `Boolean` iff both sides have identical range type. -/
theorem selectRangeOp_equality_exact
    (isEq : Bool) (left right : Option BuiltinType) :
    let op := if isEq then BinaryOperator.equal else BinaryOperator.notEqual
    let k := if isEq then RangeOpKind.equal else RangeOpKind.notEqual
    (selectRangeOp op left right = none ↔
      (left.bind rangeEndpoint).isNone ∧ (right.bind rangeEndpoint).isNone) ∧
    (selectRangeOp op left right = some (some (k, .boolean)) ↔
      ((left.bind rangeEndpoint).isSome ∨ (right.bind rangeEndpoint).isSome) ∧ left = right) := by
  cases isEq <;> cases left with
  | none => cases right with | none => decide | some r => cases r <;> decide
  | some l => cases l <;> cases right with | none => decide | some r => cases r <;> decide

/-- Theorem 6 (`complete finite domain`): Every accepted `selectRangeOp` result round-trips
    back to the exact input `BinaryOperator`. -/
theorem selectRangeOp_operator_roundtrip
    (op : BinaryOperator) (left right : Option BuiltinType) :
    ∀ k ty, selectRangeOp op left right = some (some (k, ty)) → rangeOpOperator k = op := by
  intro k ty h
  cases op <;> simp only [selectRangeOp] at h
  all_goals first
    | cases h
    | (split at h <;> try (cases h; done)
       all_goals (try (split at h <;> try (cases h; done)))
       all_goals (simp only [Option.some.injEq, Prod.mk.injEq] at h; rcases h with ⟨rfl, _⟩; rfl))

end F6IntegerRange
