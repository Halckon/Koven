/-
  F6 Slice 39: Constant Value Arithmetic, Bitwise Width/Sign Restoration,
  Operator/Type Domain Matrix, and String Byte-Length Guard
  (mirrors `crates/lang-frontend/src/type_checking/constant_value_kernel.rs`).
-/

namespace F6ConstantValue

def maxStringByteLength : Nat := 2147483647

def checkedStringLength (left right : Nat) : Option Nat :=
  let sum := left + right
  if sum ≤ maxStringByteLength then some sum else none

inductive BuiltinType where
  | int | byte | short | long
  | ubyte | ushort | uint | ulong
  | float | double | boolean | char | string
  | unit | nothing | intRange | longRange | any
  deriving DecidableEq, Repr

inductive PrefixOperator where
  | not | plus | minus
  deriving DecidableEq, Repr

inductive BinaryOperator where
  | assign | elvis | rangeInclusive | rangeExclusive | inOp | notIn
  | logicalOr | logicalAnd
  | equal | notEqual | less | lessEqual | greater | greaterEqual
  | bitwiseOr | bitwiseXor | bitwiseAnd | shl | shr | ushr
  | add | subtract | multiply | divide | remainder
  deriving DecidableEq, Repr

def integerSpec : BuiltinType → Option (Nat × Bool)
  | .byte   => some (8, true)
  | .short  => some (16, true)
  | .int    => some (32, true)
  | .long   => some (64, true)
  | .ubyte  => some (8, false)
  | .ushort => some (16, false)
  | .uint   => some (32, false)
  | .ulong  => some (64, false)
  | _       => none

def integerBounds (ty : BuiltinType) : Option (Int × Int) :=
  match integerSpec ty with
  | none => none
  | some (w, true)  => some (-(Int.ofNat (2 ^ (w - 1))), Int.ofNat (2 ^ (w - 1)) - 1)
  | some (w, false) => some (0, Int.ofNat (2 ^ w) - 1)

def isIntegerType (ty : BuiltinType) : Bool :=
  (integerBounds ty).isSome

/-- Guide 05 §36.2（v0.58）：Float/Double 常量只经字面量、引用与前缀 `+`/`-` 求值。 -/
def isFloatType (ty : BuiltinType) : Bool :=
  ty == .float || ty == .double

def evalIntegerDivRem (ty : BuiltinType) (isDiv : Bool) (left right : Int) : Option Int :=
  match integerBounds ty with
  | none => none
  | some (minB, _) =>
      if right = 0 ∨ (left = minB ∧ right = -1) then none
      else some (if isDiv then Int.tdiv left right else Int.tmod left right)

def restoreSigned (minB maxB bits : Int) : Int :=
  let mask := maxB - minB
  if bits > maxB then bits - (mask + 1) else bits

def shiftMask (width : Nat) (right : Nat) : Nat :=
  right % width

def acceptsPrefixOperand (op : PrefixOperator) (ty : BuiltinType) : Bool :=
  match op with
  | .not => ty == .boolean
  | .plus | .minus => isIntegerType ty || isFloatType ty

def acceptsBinaryOperand (op : BinaryOperator) (ty : BuiltinType) : Bool :=
  match op with
  | .logicalAnd | .logicalOr => ty == .boolean
  | .add | .equal | .notEqual => isIntegerType ty || ty == .string
  | .subtract | .multiply | .divide | .remainder
  | .less | .greater | .lessEqual | .greaterEqual
  | .bitwiseAnd | .bitwiseOr | .bitwiseXor | .shl | .shr | .ushr => isIntegerType ty
  | _ => false

def acceptsConstantType (ty : BuiltinType) : Bool :=
  isIntegerType ty || isFloatType ty || ty == .boolean || ty == .char || ty == .string

/-- Theorem 1 (`unbounded`): `checkedStringLength` is exact, bounded, and commutative. -/
theorem checkedStringLength_exact_and_bounded (left right : Nat) :
    checkedStringLength left right = checkedStringLength right left ∧
    (∀ s, checkedStringLength left right = some s ↔
      left + right = s ∧ s ≤ maxStringByteLength) := by
  constructor
  · simp [checkedStringLength, Nat.add_comm]
  · intro s
    unfold checkedStringLength
    by_cases h : left + right ≤ maxStringByteLength
    · simp only [h, ↓reduceIte, Option.some.injEq]
      constructor
      · intro heq; exact ⟨heq, heq ▸ h⟩
      · rintro ⟨heq, _⟩; exact heq
    · simp only [h, ↓reduceIte, reduceCtorEq, false_iff]
      rintro ⟨heq, hle⟩
      exact h (heq ▸ hle)

/-- Theorem 2 (`complete finite domain`): Every integer builtin has exact `2^w - 1` span,
    contains `0`, and separates signed (`min < 0`) from unsigned (`min = 0`). -/
theorem integerBounds_width_and_signedness (ty : BuiltinType) :
    match integerSpec ty, integerBounds ty with
    | none, none => True
    | some (w, signed), some (minB, maxB) =>
        minB ≤ 0 ∧ 0 ≤ maxB ∧
        maxB - minB = Int.ofNat (2 ^ w) - 1 ∧
        (signed = true ↔ minB < 0) ∧
        (signed = false ↔ minB = 0)
    | _, _ => False := by
  cases ty <;> simp [integerSpec, integerBounds]

/-- Theorem 3 (`unbounded`): `evalIntegerDivRem` rejects zero divisor and `(MIN, -1)`
    for every integer type, and accepts every other `(left, right)` pair. -/
theorem evalIntegerDivRem_rejects_zero_and_min_neg1
    (ty : BuiltinType) (isDiv : Bool) (left right : Int)
    (minB maxB : Int) (hb : integerBounds ty = some (minB, maxB)) :
    (evalIntegerDivRem ty isDiv left right = none ↔
      right = 0 ∨ (left = minB ∧ right = -1)) := by
  unfold evalIntegerDivRem
  rw [hb]
  by_cases h : right = 0 ∨ (left = minB ∧ right = -1)
  · simp [h]
  · simp [h]

/-- Theorem 4 (`unbounded`): Masked bit values `0 ≤ bits ≤ maxB - minB` are always
    restored into `[minB, maxB]`, and `shiftMask` strictly bounds shift counts `< width`. -/
theorem restoreSigned_in_bounds_and_shiftMask_lt_width
    (minB maxB bits : Int) (width right : Nat)
    (hmin : minB ≤ 0) (hmax : 0 ≤ maxB) (h0 : 0 ≤ bits) (hbits : bits ≤ maxB - minB) (hw : 0 < width) :
    minB ≤ restoreSigned minB maxB bits ∧
    restoreSigned minB maxB bits ≤ maxB ∧
    shiftMask width right < width := by
  refine ⟨?_, ?_, Nat.mod_lt right hw⟩
  · unfold restoreSigned
    by_cases h : bits > maxB
    · simp only [h, ↓reduceIte]
      omega
    · simp only [h, ↓reduceIte]
      omega
  · unfold restoreSigned
    by_cases h : bits > maxB
    · simp only [h, ↓reduceIte]
      omega
    · simp only [h, ↓reduceIte]
      omega

/-- Theorem 5 (`complete finite domain`): Exact prefix operand and constant type domains. -/
theorem acceptsPrefix_and_constantType_exact (op : PrefixOperator) (ty : BuiltinType) :
    (acceptsPrefixOperand op ty = true ↔
      (op = .not ∧ ty = .boolean) ∨
      ((op = .plus ∨ op = .minus) ∧ (isIntegerType ty = true ∨ isFloatType ty = true))) ∧
    (acceptsConstantType ty = true ↔
      isIntegerType ty = true ∨ isFloatType ty = true ∨
      ty = .boolean ∨ ty = .char ∨ ty = .string) := by
  cases op <;> cases ty <;> decide

/-- Theorem 6 (`complete finite domain`): Exact binary operand domain partition. -/
theorem acceptsBinary_exact_domain_partition (op : BinaryOperator) (ty : BuiltinType) :
    acceptsBinaryOperand op ty = true ↔
      ((op = .logicalAnd ∨ op = .logicalOr) ∧ ty = .boolean) ∨
      ((op = .add ∨ op = .equal ∨ op = .notEqual) ∧ (isIntegerType ty = true ∨ ty = .string)) ∨
      ((op = .subtract ∨ op = .multiply ∨ op = .divide ∨ op = .remainder ∨
        op = .less ∨ op = .lessEqual ∨ op = .greater ∨ op = .greaterEqual ∨
        op = .bitwiseAnd ∨ op = .bitwiseOr ∨ op = .bitwiseXor ∨
        op = .shl ∨ op = .shr ∨ op = .ushr) ∧ isIntegerType ty = true) := by
  cases op <;> cases ty <;> decide

end F6ConstantValue
