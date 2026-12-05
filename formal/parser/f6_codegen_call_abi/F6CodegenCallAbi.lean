namespace F6CodegenCallAbi

inductive ResultShape where
  | void
  | value
  | borrowAddr
  | rangeCarrier
  deriving DecidableEq, Repr

inductive DirectCheck where
  | okVoid
  | okValue
  | multipleResults
  | roleMismatch
  deriving DecidableEq, Repr

def checkDirect (shape : ResultShape) (resCount : Nat) : DirectCheck :=
  if resCount >= 2 then .multipleResults
  else match shape, resCount with
  | .void, 0 => .okVoid
  | .value, 1 => .okValue
  | _, _ => .roleMismatch

def validBorrowSource (srcParam paramCount : Nat) (isLoan matchesSrc : Bool) : Bool :=
  (srcParam < paramCount) && isLoan && matchesSrc

theorem direct_ge_two_multiple (shape : ResultShape) (k : Nat) :
    checkDirect shape (k + 2) = .multipleResults := by
  simp [checkDirect]

theorem direct_void_zero_ok :
    checkDirect .void 0 = .okVoid := by
  rfl

theorem direct_value_one_ok :
    checkDirect .value 1 = .okValue := by
  rfl

theorem direct_borrow_never_ok (resCount : Nat) :
    checkDirect .borrowAddr resCount ≠ .okVoid ∧
    checkDirect .borrowAddr resCount ≠ .okValue := by
  by_cases h : resCount >= 2
  · simp [checkDirect, h]
  · cases resCount with
    | zero => simp [checkDirect]
    | succ n => cases n <;> simp [checkDirect]

theorem borrowSource_valid_iff (srcParam paramCount : Nat) (isLoan matchesSrc : Bool) :
    validBorrowSource srcParam paramCount isLoan matchesSrc = true ↔
      srcParam < paramCount ∧ isLoan = true ∧ matchesSrc = true := by
  cases isLoan <;> cases matchesSrc <;> simp [validBorrowSource]

theorem borrowSource_oob_false (paramCount k : Nat) (isLoan matchesSrc : Bool) :
    validBorrowSource (paramCount + k) paramCount isLoan matchesSrc = false := by
  have h : ¬(paramCount + k < paramCount) := by omega
  cases isLoan <;> cases matchesSrc <;> simp [validBorrowSource, h]

end F6CodegenCallAbi
