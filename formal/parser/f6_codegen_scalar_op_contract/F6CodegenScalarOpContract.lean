/-!
# F6 Codegen Scalar Operation Contract — Machine-Checked Proofs (SPEC-0664)
-/

namespace F6CodegenScalarOpContract

inductive FloatOpKind where
  | negate
  | binary
  deriving DecidableEq

inductive ScalarComparisonKind where
  | equality
  | ordering
  deriving DecidableEq

inductive BinaryOpKind where
  | arithmetic
  | equal
  | lessThan
  deriving DecidableEq

def floatContractHolds (op : FloatOpKind) (isFloatLeft resultMatchesLeft hasRight rightMatchesLeft : Bool) : Bool :=
  if !isFloatLeft || !resultMatchesLeft then
    false
  else
    match op with
    | .negate => !hasRight
    | .binary => hasRight && rightMatchesLeft

def comparisonContractHolds (op : ScalarComparisonKind) (operandsMatch resultIsBool isEq isOrd : Bool) : Bool :=
  if !operandsMatch || !resultIsBool then
    false
  else
    match op with
    | .equality => isEq
    | .ordering => isOrd

def binaryContractHolds (op : BinaryOpKind) (operandsMatch resultMatchesLeft resultIsInt resultIsBool isEq isInt : Bool) : Bool :=
  if !operandsMatch then
    false
  else
    match op with
    | .arithmetic => resultMatchesLeft && resultIsInt
    | .equal => isEq && resultIsBool
    | .lessThan => isInt && resultIsBool

def checkedArithmeticHolds (operandsMatch resultMatchesLeft isInt failedIsBool : Bool) : Bool :=
  operandsMatch && resultMatchesLeft && isInt && failedIsBool

theorem floatContract_negate_rejects_rhs (fl rm rml : Bool) :
    floatContractHolds .negate fl rm true rml = false := by
  cases fl <;> cases rm <;> rfl

theorem floatContract_binary_requires_matching_rhs (fl rm hr rml : Bool) :
    floatContractHolds .binary fl rm hr rml = true →
      fl = true ∧ rm = true ∧ hr = true ∧ rml = true := by
  cases fl <;> cases rm <;> cases hr <;> cases rml <;> simp [floatContractHolds]

theorem comparisonContract_requires_matching_bool (op : ScalarComparisonKind) (om rb ie io : Bool) :
    comparisonContractHolds op om rb ie io = true → om = true ∧ rb = true := by
  cases op <;> cases om <;> cases rb <;> simp [comparisonContractHolds]

theorem comparisonContract_ordering_requires_ordered (om rb ie io : Bool) :
    comparisonContractHolds .ordering om rb ie io = true → io = true := by
  cases om <;> cases rb <;> cases io <;> simp [comparisonContractHolds]

theorem binaryContract_arith_requires_int_result (om rm ri rb ie ii : Bool) :
    binaryContractHolds .arithmetic om rm ri rb ie ii = true → rm = true ∧ ri = true := by
  cases om <;> cases rm <;> cases ri <;> simp [binaryContractHolds]

theorem checkedArith_iff (om rm ii fb : Bool) :
    checkedArithmeticHolds om rm ii fb = true ↔
      om = true ∧ rm = true ∧ ii = true ∧ fb = true := by
  cases om <;> cases rm <;> cases ii <;> cases fb <;> simp [checkedArithmeticHolds]

end F6CodegenScalarOpContract
