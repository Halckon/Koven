namespace F6CliRootSegmentGuard

inductive RootSegmentCheck where
  | missing
  | symlink
  | notDirectory
  | ok
  deriving DecidableEq, Repr

def classifySegment (existsOnDisk isSymlink isDir : Bool) : RootSegmentCheck :=
  if !existsOnDisk then .missing
  else if isSymlink then .symlink
  else if !isDir then .notDirectory
  else .ok

theorem segment_missing_precedence (isSymlink isDir : Bool) :
    classifySegment false isSymlink isDir = .missing := by
  rfl

theorem segment_symlink_precedence (isDir : Bool) :
    classifySegment true true isDir = .symlink := by
  rfl

theorem segment_not_dir_rejected :
    classifySegment true false false = .notDirectory := by
  rfl

theorem segment_ok_valid :
    classifySegment true false true = .ok := by
  rfl

theorem segment_ok_iff (existsOnDisk isSymlink isDir : Bool) :
    classifySegment existsOnDisk isSymlink isDir = .ok ↔
      existsOnDisk = true ∧ isSymlink = false ∧ isDir = true := by
  cases existsOnDisk <;> cases isSymlink <;> cases isDir <;> simp [classifySegment]

theorem segment_symlink_never_ok (existsOnDisk isDir : Bool) :
    classifySegment existsOnDisk true isDir ≠ .ok := by
  cases existsOnDisk <;> cases isDir <;> decide

end F6CliRootSegmentGuard
