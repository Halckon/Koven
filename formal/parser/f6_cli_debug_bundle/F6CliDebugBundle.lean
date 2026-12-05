namespace F6CliDebugBundle

def dsymSuffixLen : Nat := 5

def isValidDir (existsOnDisk isDir : Bool) : Bool :=
  existsOnDisk && isDir

def isValidFile (existsOnDisk isFile : Bool) (byteLen : Nat) : Bool :=
  existsOnDisk && isFile && (byteLen > 0)

def bundlePathLen (baseLen : Nat) : Nat :=
  baseLen + dsymSuffixLen

theorem dirEntry_valid_iff (existsOnDisk isDir : Bool) :
    isValidDir existsOnDisk isDir = true ↔ existsOnDisk = true ∧ isDir = true := by
  cases existsOnDisk <;> cases isDir <;> simp [isValidDir]

theorem dirEntry_missing_false (isDir : Bool) :
    isValidDir false isDir = false := by
  rfl

theorem fileEntry_empty_false (existsOnDisk isFile : Bool) :
    isValidFile existsOnDisk isFile 0 = false := by
  cases existsOnDisk <;> cases isFile <;> rfl

theorem fileEntry_valid_iff (existsOnDisk isFile : Bool) (byteLen : Nat) :
    isValidFile existsOnDisk isFile byteLen = true ↔
      existsOnDisk = true ∧ isFile = true ∧ byteLen > 0 := by
  cases existsOnDisk <;> cases isFile <;> simp [isValidFile]

theorem bundleSuffix_adds_five (baseLen : Nat) :
    bundlePathLen baseLen = baseLen + 5 := by
  rfl

theorem bundleSuffix_gt_base (baseLen : Nat) :
    baseLen < bundlePathLen baseLen := by
  unfold bundlePathLen dsymSuffixLen
  omega

end F6CliDebugBundle
