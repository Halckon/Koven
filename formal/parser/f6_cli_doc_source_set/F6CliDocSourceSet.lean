namespace F6CliDocSourceSet

inductive DocArgsKind where
  | sourcePath
  | unknownOption
  | expectedOnePath
  deriving DecidableEq, Repr

inductive SourceSetArgsKind where
  | projectManifest
  | invalidUsage
  deriving DecidableEq, Repr

/-- Pure model of `classify_doc_args`. -/
def classifyDocArgs (argc : Nat) (firstIsOption : Bool) : DocArgsKind :=
  if argc != 1 then
    .expectedOnePath
  else if firstIsOption then
    .unknownOption
  else
    .sourcePath

/-- Pure model of `classify_source_set_args`. -/
def classifySourceSetArgs (argc : Nat) (firstIsProject secondIsOption : Bool) : SourceSetArgsKind :=
  if argc == 2 && firstIsProject && !secondIsOption then
    .projectManifest
  else
    .invalidUsage

/-- Pure model of `is_absolute_posix_file_uri_path` (slash = 47). -/
def isAbsolutePosixPath (bytes : List Nat) : Bool :=
  match bytes with
  | 47 :: _ => true
  | _ => false

/-- Theorem 1 (complete finite domain): single non-option doc arg is accepted. -/
theorem classifyDocArgs_valid_single :
    classifyDocArgs 1 false = .sourcePath := by
  rfl

/-- Theorem 2 (complete finite domain): single option-shaped doc arg is rejected as unknown option. -/
theorem classifyDocArgs_option_rejected :
    classifyDocArgs 1 true = .unknownOption := by
  rfl

/-- Theorem 3 (unbounded): doc command with `argc >= 2` always fails with `expectedOnePath`. -/
theorem classifyDocArgs_ge_two_rejected (k : Nat) (firstIsOption : Bool) :
    classifyDocArgs (k + 2) firstIsOption = .expectedOnePath := by
  have hne : (k + 2 != 1) = true := by simp
  simp [classifyDocArgs, hne]

/-- Theorem 4 (complete finite domain): exact `--project <path>` pair is accepted. -/
theorem classifySourceSetArgs_valid_pair :
    classifySourceSetArgs 2 true false = .projectManifest := by
  rfl

/-- Theorem 5 (unbounded): source-set command with `argc >= 3` is always rejected. -/
theorem classifySourceSetArgs_ge_three_rejected (k : Nat) (firstIsProject secondIsOption : Bool) :
    classifySourceSetArgs (k + 3) firstIsProject secondIsOption = .invalidUsage := by
  have hne : (k + 3 == 2) = false := by simp
  simp [classifySourceSetArgs, hne]

/-- Theorem 6 (unbounded): POSIX absolute path guard holds iff the first byte is `/` (47). -/
theorem isAbsolutePosixPath_iff_starts_slash (b : Nat) (rest : List Nat) :
    isAbsolutePosixPath (b :: rest) = true ↔ b = 47 := by
  by_cases h : b = 47
  · subst h
    simp [isAbsolutePosixPath]
  · simp [isAbsolutePosixPath, h]

end F6CliDocSourceSet
