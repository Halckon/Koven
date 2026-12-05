namespace F6CliBuildPlanArgs

inductive NativeBuildArgsKind where
  | delegateProject
  | sourceOutput
  | sourceRootOutput
  | sourceEntryOutput
  | sourceRootEntryOutput
  | unknownOption
  | invalidUsage
  deriving DecidableEq, Repr

inductive NativeRunArgsKind where
  | delegateProject
  | sourceOnly
  | sourceRoot
  | sourceEntry
  | sourceRootEntry
  | unknownOption
  | invalidUsage
  deriving DecidableEq, Repr

def classifyBuild (argc : Nat) (firstIsProject firstIsUnknown v7 v5r v5e v3 : Bool) : NativeBuildArgsKind :=
  if firstIsProject then
    .delegateProject
  else if argc == 7 && v7 then
    .sourceRootEntryOutput
  else if argc == 5 && v5r then
    .sourceRootOutput
  else if argc == 5 && v5e then
    .sourceEntryOutput
  else if argc == 3 && v3 then
    .sourceOutput
  else if argc >= 1 && firstIsUnknown then
    .unknownOption
  else
    .invalidUsage

def classifyRun (argc : Nat) (firstIsProject firstIsUnknown v5 v3r v3e v1 : Bool) : NativeRunArgsKind :=
  if firstIsProject then
    .delegateProject
  else if argc == 5 && v5 then
    .sourceRootEntry
  else if argc == 3 && v3r then
    .sourceRoot
  else if argc == 3 && v3e then
    .sourceEntry
  else if argc == 1 && v1 then
    .sourceOnly
  else if argc >= 1 && firstIsUnknown then
    .unknownOption
  else
    .invalidUsage

theorem classifyBuild_project_delegates (argc : Nat) (u v7 v5r v5e v3 : Bool) :
    classifyBuild argc true u v7 v5r v5e v3 = .delegateProject := by
  rfl

theorem classifyBuild_ge_eight_invalid (k : Nat) (v7 v5r v5e v3 : Bool) :
    classifyBuild (k + 8) false false v7 v5r v5e v3 = .invalidUsage := by
  have h7 : (k + 8 == 7) = false := by simp
  have h5 : (k + 8 == 5) = false := by simp
  have h3 : (k + 8 == 3) = false := by simp
  simp [classifyBuild, h7, h5, h3]

theorem classifyBuild_zero_invalid (u v7 v5r v5e v3 : Bool) :
    classifyBuild 0 false u v7 v5r v5e v3 = .invalidUsage := by
  cases u <;> cases v7 <;> cases v5r <;> cases v5e <;> cases v3 <;> rfl

theorem classifyRun_project_delegates (argc : Nat) (u v5 v3r v3e v1 : Bool) :
    classifyRun argc true u v5 v3r v3e v1 = .delegateProject := by
  rfl

theorem classifyRun_ge_six_invalid (k : Nat) (v5 v3r v3e v1 : Bool) :
    classifyRun (k + 6) false false v5 v3r v3e v1 = .invalidUsage := by
  have h5 : (k + 6 == 5) = false := by simp
  have h3 : (k + 6 == 3) = false := by simp
  have h1 : (k + 6 == 1) = false := by simp
  simp [classifyRun, h5, h3, h1]

theorem classifyRun_single_source (u v5 v3r v3e : Bool) :
    classifyRun 1 false u v5 v3r v3e true = .sourceOnly := by
  cases u <;> cases v5 <;> cases v3r <;> cases v3e <;> rfl

end F6CliBuildPlanArgs
