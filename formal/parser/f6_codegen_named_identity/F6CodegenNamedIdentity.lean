namespace F6CodegenNamedIdentity

structure NamedIdentityReport where
  emptyName : Bool
  duplicateName : Bool
  indexMismatch : Bool
  deriving DecidableEq

def isValid (r : NamedIdentityReport) : Bool :=
  (!r.emptyName) && (!r.duplicateName) && (!r.indexMismatch)

def boolToNat : Bool → Nat
  | true => 1
  | false => 0

def errorCount (r : NamedIdentityReport) : Nat :=
  boolToNat r.emptyName + boolToNat r.duplicateName + boolToNat r.indexMismatch

def checkNamedIdentity (nameLen : Nat) (alreadySeen indexMatches : Bool) : NamedIdentityReport :=
  { emptyName := nameLen == 0
    duplicateName := alreadySeen
    indexMismatch := !indexMatches }

theorem valid_iff_all_conditions (nameLen : Nat) (alreadySeen indexMatches : Bool) :
    isValid (checkNamedIdentity nameLen alreadySeen indexMatches) = true ↔
      nameLen > 0 ∧ alreadySeen = false ∧ indexMatches = true := by
  cases alreadySeen <;> cases indexMatches <;> cases nameLen <;>
    simp [checkNamedIdentity, isValid]

theorem emptyName_invalid (alreadySeen indexMatches : Bool) :
    isValid (checkNamedIdentity 0 alreadySeen indexMatches) = false := by
  simp [checkNamedIdentity, isValid]

theorem duplicateName_invalid (nameLen : Nat) (indexMatches : Bool) :
    isValid (checkNamedIdentity nameLen true indexMatches) = false := by
  simp [checkNamedIdentity, isValid]

theorem indexMismatch_invalid (nameLen : Nat) (alreadySeen : Bool) :
    isValid (checkNamedIdentity nameLen alreadySeen false) = false := by
  simp [checkNamedIdentity, isValid]

theorem valid_errorCount_zero (r : NamedIdentityReport) :
    isValid r = true ↔ errorCount r = 0 := by
  cases r with
  | mk e d m =>
    cases e <;> cases d <;> cases m <;> simp [isValid, errorCount, boolToNat]

theorem errorCount_le_three (r : NamedIdentityReport) :
    errorCount r ≤ 3 := by
  cases r with
  | mk e d m =>
    cases e <;> cases d <;> cases m <;> simp [errorCount, boolToNat]

end F6CodegenNamedIdentity
