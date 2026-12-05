namespace F6CliManifestHeader

inductive ManifestHeaderCheck where
  | ok
  | unsupportedSchema
  | unsupportedVersion
  | emptySourceRoots
  deriving DecidableEq, Repr

def validateHeader (schemaOk : Bool) (version roots : Nat) : ManifestHeaderCheck :=
  if !schemaOk then .unsupportedSchema
  else if version != 1 then .unsupportedVersion
  else if roots == 0 then .emptySourceRoots
  else .ok

theorem manifestHeader_schema_precedence (version roots : Nat) :
    validateHeader false version roots = .unsupportedSchema := by
  rfl

theorem manifestHeader_version_ge_two_rejected (k roots : Nat) :
    validateHeader true (k + 2) roots = .unsupportedVersion := by
  have hne : (k + 2 != 1) = true := by simp
  simp [validateHeader, hne]

theorem manifestHeader_version_zero_rejected (roots : Nat) :
    validateHeader true 0 roots = .unsupportedVersion := by
  rfl

theorem manifestHeader_empty_roots_rejected :
    validateHeader true 1 0 = .emptySourceRoots := by
  rfl

theorem manifestHeader_valid_nonzero_roots (k : Nat) :
    validateHeader true 1 (k + 1) = .ok := by
  have hne : (k + 1 == 0) = false := by simp
  simp [validateHeader, hne]

theorem manifestHeader_ok_iff (schemaOk : Bool) (version roots : Nat) :
    validateHeader schemaOk version roots = .ok ↔
      schemaOk = true ∧ version = 1 ∧ roots ≠ 0 := by
  cases schemaOk with
  | false => simp [validateHeader]
  | true =>
    by_cases hv : version = 1 <;> by_cases hr : roots = 0 <;> simp [validateHeader, hv, hr]

end F6CliManifestHeader
