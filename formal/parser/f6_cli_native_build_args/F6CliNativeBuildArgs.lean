namespace F6CliNativeBuildArgs

inductive SingleBuildShape where
  | withRootAndEntry
  | withRoot
  | withEntry
  | minimal
  | unknownOption
  | invalidUsage
  deriving DecidableEq, Repr

def classifyBuild (len : Nat) (arg0Opt arg0Known root1 entry1 o1 entry3 o3 o5 : Bool) : SingleBuildShape :=
  if len == 7 && !arg0Opt && root1 && entry3 && o5 then .withRootAndEntry
  else if len == 5 && !arg0Opt && root1 && o3 then .withRoot
  else if len == 5 && !arg0Opt && entry1 && o3 then .withEntry
  else if len == 3 && !arg0Opt && o1 then .minimal
  else if len >= 1 && arg0Opt && !arg0Known then .unknownOption
  else .invalidUsage

theorem build_zero_invalid (arg0Opt arg0Known root1 entry1 o1 entry3 o3 o5 : Bool) :
    classifyBuild 0 arg0Opt arg0Known root1 entry1 o1 entry3 o3 o5 = .invalidUsage := by
  rfl

theorem build_minimal_exact (arg0Known root1 entry1 entry3 o3 o5 : Bool) :
    classifyBuild 3 false arg0Known root1 entry1 true entry3 o3 o5 = .minimal := by
  simp [classifyBuild]

theorem build_root_and_entry_exact (arg0Known entry1 o1 o3 : Bool) :
    classifyBuild 7 false arg0Known true entry1 o1 true o3 true = .withRootAndEntry := by
  simp [classifyBuild]

theorem build_unknown_opt_when_nonempty (k : Nat) (root1 entry1 o1 entry3 o3 o5 : Bool) :
    classifyBuild (k + 1) true false root1 entry1 o1 entry3 o3 o5 = .unknownOption := by
  simp [classifyBuild]

theorem build_known_opt_not_unknown (len : Nat) (root1 entry1 o1 entry3 o3 o5 : Bool) :
    classifyBuild len true true root1 entry1 o1 entry3 o3 o5 = .invalidUsage := by
  simp [classifyBuild]

theorem build_even_len_never_valid (len : Nat) (arg0Opt arg0Known root1 entry1 o1 entry3 o3 o5 : Bool)
    (hlen : len ≠ 3 ∧ len ≠ 5 ∧ len ≠ 7) :
    classifyBuild len arg0Opt arg0Known root1 entry1 o1 entry3 o3 o5 = .unknownOption ∨
    classifyBuild len arg0Opt arg0Known root1 entry1 o1 entry3 o3 o5 = .invalidUsage := by
  have h3 : (len == 3) = false := beq_false_of_ne hlen.1
  have h5 : (len == 5) = false := beq_false_of_ne hlen.2.1
  have h7 : (len == 7) = false := beq_false_of_ne hlen.2.2
  by_cases h : (len >= 1 && arg0Opt && !arg0Known) = true
  · left; simp [classifyBuild, h3, h5, h7, h]
  · right; simp [classifyBuild, h3, h5, h7, h]

end F6CliNativeBuildArgs
