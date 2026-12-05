namespace F6CliNativeRunArgs

inductive SingleRunShape where
  | withRootAndEntry
  | withRoot
  | withEntry
  | minimal
  | unknownOption
  | invalidUsage
  deriving DecidableEq, Repr

def classifyRun (len : Nat) (arg0Opt arg0Known root1 entry1 entry3 : Bool) : SingleRunShape :=
  if len == 5 && !arg0Opt && root1 && entry3 then .withRootAndEntry
  else if len == 3 && !arg0Opt && root1 then .withRoot
  else if len == 3 && !arg0Opt && entry1 then .withEntry
  else if len == 1 && !arg0Opt then .minimal
  else if len >= 1 && arg0Opt && !arg0Known then .unknownOption
  else .invalidUsage

theorem run_zero_invalid (arg0Opt arg0Known root1 entry1 entry3 : Bool) :
    classifyRun 0 arg0Opt arg0Known root1 entry1 entry3 = .invalidUsage := by
  rfl

theorem run_minimal_exact (arg0Known root1 entry1 entry3 : Bool) :
    classifyRun 1 false arg0Known root1 entry1 entry3 = .minimal := by
  simp [classifyRun]

theorem run_root_and_entry_exact (arg0Known entry1 : Bool) :
    classifyRun 5 false arg0Known true entry1 true = .withRootAndEntry := by
  simp [classifyRun]

theorem run_unknown_opt_when_nonempty (k : Nat) (root1 entry1 entry3 : Bool) :
    classifyRun (k + 1) true false root1 entry1 entry3 = .unknownOption := by
  simp [classifyRun]

theorem run_known_opt_not_unknown (len : Nat) (root1 entry1 entry3 : Bool) :
    classifyRun len true true root1 entry1 entry3 = .invalidUsage := by
  simp [classifyRun]

theorem run_other_len_never_valid (len : Nat) (arg0Opt arg0Known root1 entry1 entry3 : Bool)
    (hlen : len ≠ 1 ∧ len ≠ 3 ∧ len ≠ 5) :
    classifyRun len arg0Opt arg0Known root1 entry1 entry3 = .unknownOption ∨
    classifyRun len arg0Opt arg0Known root1 entry1 entry3 = .invalidUsage := by
  have h1 : (len == 1) = false := beq_false_of_ne hlen.1
  have h3 : (len == 3) = false := beq_false_of_ne hlen.2.1
  have h5 : (len == 5) = false := beq_false_of_ne hlen.2.2
  by_cases h : (len >= 1 && arg0Opt && !arg0Known) = true
  · left; simp [classifyRun, h1, h3, h5, h]
  · right; simp [classifyRun, h1, h3, h5, h]

end F6CliNativeRunArgs
