namespace F6CliExperimentalD10Split

inductive D10SplitArgsKind where
  | valid
  | invalidUsage
  deriving DecidableEq, Repr

def classifySplit (argc : Nat) (e o v : Bool) : D10SplitArgsKind :=
  if argc == 6 && e && o && v then .valid else .invalidUsage

def sourcesDistinct (same : Bool) : Bool :=
  !same

theorem classifySplit_exact_six :
    classifySplit 6 true true true = .valid := by
  rfl

theorem classifySplit_ge_seven_rejected (k : Nat) (e o v : Bool) :
    classifySplit (k + 7) e o v = .invalidUsage := by
  have hne : (k + 7 == 6) = false := by simp
  simp [classifySplit, hne]

theorem classifySplit_zero_rejected (e o v : Bool) :
    classifySplit 0 e o v = .invalidUsage := by
  cases e <;> cases o <;> cases v <;> rfl

theorem classifySplit_valid_iff (argc : Nat) (e o v : Bool) :
    classifySplit argc e o v = .valid ↔ argc = 6 ∧ e = true ∧ o = true ∧ v = true := by
  cases e <;> cases o <;> cases v <;> simp [classifySplit]

theorem sourcesDistinct_iff (same : Bool) :
    sourcesDistinct same = true ↔ same = false := by
  cases same <;> decide

theorem sourcesDistinct_same_false :
    sourcesDistinct true = false := by
  rfl

end F6CliExperimentalD10Split
