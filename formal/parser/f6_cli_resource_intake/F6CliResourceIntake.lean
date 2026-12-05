namespace F6CliResourceIntake

def inPair (id pa pb : Nat) : Bool :=
  (id == pa) || (id == pb)

def allowsCrossFile (callers : Nat) (addCol nom : Bool) (owner body callee pa pb : Nat) : Bool :=
  (callers == 1) && !addCol && nom && (owner != body) &&
    inPair owner pa pb && inPair body pa pb && inPair callee pa pb

theorem inPair_symm (id pa pb : Nat) :
    inPair id pa pb = inPair id pb pa := by
  simp [inPair, Bool.or_comm]

theorem allowsCrossFile_requires_single_caller (k : Nat) (addCol nom : Bool) (o b c pa pb : Nat) :
    allowsCrossFile (k + 2) addCol nom o b c pa pb = false := by
  have hne : (k + 2 == 1) = false := by simp
  simp [allowsCrossFile, hne]

theorem allowsCrossFile_rejects_additional_column (callers : Nat) (nom : Bool) (o b c pa pb : Nat) :
    allowsCrossFile callers true nom o b c pa pb = false := by
  simp [allowsCrossFile]

theorem allowsCrossFile_rejects_non_nominal (callers : Nat) (addCol : Bool) (o b c pa pb : Nat) :
    allowsCrossFile callers addCol false o b c pa pb = false := by
  simp [allowsCrossFile]

theorem allowsCrossFile_rejects_same_owner_body (callers : Nat) (addCol nom : Bool) (o c pa pb : Nat) :
    allowsCrossFile callers addCol nom o o c pa pb = false := by
  simp [allowsCrossFile]

theorem allowsCrossFile_pair_symmetric (callers : Nat) (addCol nom : Bool) (o b c pa pb : Nat) :
    allowsCrossFile callers addCol nom o b c pa pb =
    allowsCrossFile callers addCol nom o b c pb pa := by
  simp [allowsCrossFile, inPair_symm]

end F6CliResourceIntake
