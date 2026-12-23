namespace F6CodegenVerifyTypeRules

def isValidIntBits (bits : Nat) : Bool :=
  1 ≤ bits && bits ≤ 128

inductive SigShapeError where
  | tooManyReturns
  | neverReturnsWithResult
  deriving DecidableEq, Repr

def checkSigShape (returnCount : Nat) (neverReturns : Bool) : Except SigShapeError Unit :=
  if returnCount > 1 then .error .tooManyReturns
  else if neverReturns && returnCount > 0 then .error .neverReturnsWithResult
  else .ok ()

inductive MapKeyKind where
  | stringOwner
  | boolean
  | char
  | signedInt32
  | otherMachineInteger
  | structuralComposite
  | nullableInt32
  | other
  deriving DecidableEq, Repr

def isSupportedMapKey (k : MapKeyKind) : Bool :=
  match k with
  | .stringOwner | .boolean | .char | .signedInt32
  | .otherMachineInteger | .structuralComposite | .nullableInt32 => true
  | .other => false

def requiresMemberCheck (k : MapKeyKind) : Bool :=
  match k with
  | .structuralComposite => true
  | _ => false

theorem validIntBits_iff (bits : Nat) :
    isValidIntBits bits = true ↔ 1 ≤ bits ∧ bits ≤ 128 := by
  simp [isValidIntBits, Bool.and_eq_true]

theorem validIntBits_zero_and_gt128_false (bits : Nat) (h : bits = 0 ∨ bits > 128) :
    isValidIntBits bits = false := by
  rcases h with rfl | hgt
  · decide
  · unfold isValidIntBits
    simp [Nat.not_le_of_gt hgt]

theorem sigShape_tooManyReturns_precedence (returnCount : Nat) (neverReturns : Bool)
    (h : returnCount > 1) :
    checkSigShape returnCount neverReturns = .error .tooManyReturns := by
  simp [checkSigShape, h]

theorem sigShape_neverReturns_rejects_one :
    checkSigShape 1 true = .error .neverReturnsWithResult := by
  rfl

theorem sigShape_ok_iff (returnCount : Nat) (neverReturns : Bool) :
    checkSigShape returnCount neverReturns = .ok () ↔
      returnCount ≤ 1 ∧ (neverReturns = false ∨ returnCount = 0) := by
  unfold checkSigShape
  by_cases h1 : returnCount > 1
  · simp [h1]; omega
  · have hle : returnCount ≤ 1 := Nat.le_of_not_lt h1
    by_cases hn : neverReturns = true
    · subst hn
      by_cases hz : returnCount = 0
      · subst hz; simp
      · have hpos : returnCount > 0 := Nat.pos_of_ne_zero hz
        simp [h1, hpos]; omega
    · have hnf : neverReturns = false := Bool.eq_false_iff.mpr hn
      subst hnf
      simp [h1, hle]

theorem mapKey_supported_iff (k : MapKeyKind) :
    isSupportedMapKey k = true ↔ k ≠ .other := by
  cases k <;> decide

theorem mapKey_memberCheck_iff (k : MapKeyKind) :
    requiresMemberCheck k = true ↔ k = .structuralComposite := by
  cases k <;> decide

end F6CodegenVerifyTypeRules
