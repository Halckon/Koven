namespace F6CliDiscoveryFilter

inductive DiscoveryEntryAction where
  | skip
  | recurseDirectory
  | collectSourceFile
  deriving DecidableEq, Repr

def classifyEntry (isSymlink isDir isFile isKo : Bool) : DiscoveryEntryAction :=
  if isSymlink then .skip
  else if isDir then .recurseDirectory
  else if isFile && isKo then .collectSourceFile
  else .skip

def sourceConfined (inProject inRoot : Bool) : Bool :=
  inProject && inRoot

theorem discoveryEntry_symlink_always_skipped (d f k : Bool) :
    classifyEntry true d f k = .skip := by
  rfl

theorem discoveryEntry_dir_recurses (f k : Bool) :
    classifyEntry false true f k = .recurseDirectory := by
  rfl

theorem discoveryEntry_ko_file_collected :
    classifyEntry false false true true = .collectSourceFile := by
  rfl

theorem discoveryEntry_non_ko_file_skipped :
    classifyEntry false false true false = .skip := by
  rfl

theorem discoveryEntry_collect_iff (s d f k : Bool) :
    classifyEntry s d f k = .collectSourceFile ↔
      s = false ∧ d = false ∧ f = true ∧ k = true := by
  cases s <;> cases d <;> cases f <;> cases k <;> decide

theorem sourceConfined_iff (p r : Bool) :
    sourceConfined p r = true ↔ p = true ∧ r = true := by
  cases p <;> cases r <;> decide

end F6CliDiscoveryFilter
