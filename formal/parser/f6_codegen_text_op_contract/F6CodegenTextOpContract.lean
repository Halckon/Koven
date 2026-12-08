/-!
# F6 Codegen Text Operation Contract — Machine-Checked Proofs (SPEC-0666)
-/

namespace F6CodegenTextOpContract

inductive StringOperandRole where
  | value
  | sharedLoan
  | exclusiveLoan
  | place
  deriving DecidableEq

inductive StringScalarSourceKind where
  | boolean
  | char
  | intWidth8
  | intWidth16
  | intWidth32
  | intWidth64
  | float32
  | float64
  | other
  deriving DecidableEq

def stringLiteralContractHolds (isOwner : Bool) (byteLen maxByteLen : Nat) (validUtf8 resultMatches : Bool) : Bool :=
  isOwner && decide (byteLen ≤ maxByteLen) && validUtf8 && resultMatches

def stringFromScalarAllowed (kind : StringScalarSourceKind) (resultIsOwner : Bool) : Bool :=
  match kind with
  | .other => false
  | _ => resultIsOwner

def stringViewOperandAllowed (role : StringOperandRole) (allowNullable isNullableStr isOwner : Bool) : Bool :=
  match role with
  | .place => false
  | .exclusiveLoan => allowNullable && isNullableStr
  | .value | .sharedLoan => (allowNullable && isNullableStr) || isOwner

def stringBinaryResultAllowed (operandsValid returnsBool resultIsBool resultMatchesLeft : Bool) : Bool :=
  if !operandsValid then
    false
  else if returnsBool then
    resultIsBool
  else
    resultMatchesLeft

theorem stringLiteral_rejects_oversize (isOwner : Bool) (byteLen maxByteLen : Nat) (u r : Bool)
    (h : maxByteLen < byteLen) :
    stringLiteralContractHolds isOwner byteLen maxByteLen u r = false := by
  have hnot : ¬ byteLen ≤ maxByteLen := Nat.not_le.mpr h
  simp [stringLiteralContractHolds, hnot]

theorem stringLiteral_requires_utf8_and_owner (isOwner : Bool) (bl ml : Nat) (u r : Bool) :
    stringLiteralContractHolds isOwner bl ml u r = true → isOwner = true ∧ u = true := by
  cases isOwner <;> cases u <;> simp [stringLiteralContractHolds]

theorem stringFromScalar_float32_requires_owner (r : Bool) :
    stringFromScalarAllowed .float32 r = r := rfl

theorem stringFromScalar_float64_requires_owner (r : Bool) :
    stringFromScalarAllowed .float64 r = r := rfl

theorem stringFromScalar_other_false (r : Bool) :
    stringFromScalarAllowed .other r = false := rfl

theorem stringViewOperand_place_false (an ins io : Bool) :
    stringViewOperandAllowed .place an ins io = false := rfl

theorem stringViewOperand_exclusive_nonnullable_false (ins io : Bool) :
    stringViewOperandAllowed .exclusiveLoan false ins io = false := rfl

theorem stringBinaryResult_iff (ov rb risb rml : Bool) :
    stringBinaryResultAllowed ov rb risb rml = true ↔
      ov = true ∧ ((rb = true ∧ risb = true) ∨ (rb = false ∧ rml = true)) := by
  cases ov <;> cases rb <;> cases risb <;> cases rml <;> simp [stringBinaryResultAllowed]

end F6CodegenTextOpContract
