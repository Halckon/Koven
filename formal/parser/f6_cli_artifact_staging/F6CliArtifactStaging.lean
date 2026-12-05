namespace F6CliArtifactStaging

inductive StagingCleanupAction where
  | alreadyDisarmed
  | disarmMissing
  | ownershipChanged
  | removeDirectory
  deriving DecidableEq, Repr

def decideCleanup (hasDir existsFlag isDir : Bool) (expDev expIno actDev actIno : Nat) :
    StagingCleanupAction :=
  if !hasDir then
    .alreadyDisarmed
  else if !existsFlag then
    .disarmMissing
  else if !isDir || actDev != expDev || actIno != expIno then
    .ownershipChanged
  else
    .removeDirectory

theorem decideCleanup_disarmed_noop (existsFlag isDir : Bool) (ed ei ad ai : Nat) :
    decideCleanup false existsFlag isDir ed ei ad ai = .alreadyDisarmed := by
  rfl

theorem decideCleanup_missing_disarms (isDir : Bool) (ed ei ad ai : Nat) :
    decideCleanup true false isDir ed ei ad ai = .disarmMissing := by
  rfl

theorem decideCleanup_non_dir_never_removes (hasDir existsFlag : Bool) (ed ei ad ai : Nat) :
    decideCleanup hasDir existsFlag false ed ei ad ai ≠ .removeDirectory := by
  cases hasDir <;> cases existsFlag <;> simp [decideCleanup]

theorem decideCleanup_dev_mismatch_never_removes (hasDir existsFlag isDir : Bool)
    (ed ei ad ai : Nat) (h : ad ≠ ed) :
    decideCleanup hasDir existsFlag isDir ed ei ad ai ≠ .removeDirectory := by
  have hne : (ad != ed) = true := by simp [h]
  cases hasDir <;> cases existsFlag <;> cases isDir <;> simp [decideCleanup, hne]

theorem decideCleanup_ino_mismatch_never_removes (hasDir existsFlag isDir : Bool)
    (ed ei ad ai : Nat) (h : ai ≠ ei) :
    decideCleanup hasDir existsFlag isDir ed ei ad ai ≠ .removeDirectory := by
  have hne : (ai != ei) = true := by simp [h]
  cases hasDir <;> cases existsFlag <;> cases isDir <;> simp [decideCleanup, hne]

theorem decideCleanup_remove_iff (hasDir existsFlag isDir : Bool) (ed ei ad ai : Nat) :
    decideCleanup hasDir existsFlag isDir ed ei ad ai = .removeDirectory ↔
      hasDir = true ∧ existsFlag = true ∧ isDir = true ∧ ad = ed ∧ ai = ei := by
  cases hasDir <;> cases existsFlag <;> cases isDir <;> simp [decideCleanup]

end F6CliArtifactStaging
