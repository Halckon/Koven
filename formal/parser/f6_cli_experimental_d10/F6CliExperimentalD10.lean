namespace F6CliExperimentalD10

inductive D10ArgsKind where
  | valid
  | invalidUsage
  deriving DecidableEq, Repr

inductive D10OutputCheck where
  | ok
  | alreadyExists
  | invalidName
  | parentNotDir
  | overlapsSource
  | resolvedExists
  deriving DecidableEq, Repr

def classifyD10 (argc : Nat) (e o v : Bool) : D10ArgsKind :=
  if argc == 5 && e && o && v then .valid else .invalidUsage

def d10ExitCode (isDiag : Bool) : Nat :=
  if isDiag then 1 else 2

def d10OutputGuard (init name dir ov res : Bool) : D10OutputCheck :=
  if init then .alreadyExists
  else if !name then .invalidName
  else if !dir then .parentNotDir
  else if ov then .overlapsSource
  else if res then .resolvedExists
  else .ok

theorem classifyD10_exact_five :
    classifyD10 5 true true true = .valid := by
  rfl

theorem classifyD10_ge_six_rejected (k : Nat) (e o v : Bool) :
    classifyD10 (k + 6) e o v = .invalidUsage := by
  have hne : (k + 6 == 5) = false := by simp
  simp [classifyD10, hne]

theorem d10ExitCode_partition (isDiag : Bool) :
    d10ExitCode isDiag = 1 ∨ d10ExitCode isDiag = 2 := by
  cases isDiag <;> decide

theorem d10OutputGuard_initial_exists_precedence (name dir ov res : Bool) :
    d10OutputGuard true name dir ov res = .alreadyExists := by
  rfl

theorem d10OutputGuard_overlap_rejected (res : Bool) :
    d10OutputGuard false true true true res = .overlapsSource := by
  rfl

theorem d10OutputGuard_ok_iff (init name dir ov res : Bool) :
    d10OutputGuard init name dir ov res = .ok ↔
      init = false ∧ name = true ∧ dir = true ∧ ov = false ∧ res = false := by
  cases init <;> cases name <;> cases dir <;> cases ov <;> cases res <;> decide

end F6CliExperimentalD10
