namespace F6CliStderrJoin

def needsNewline (baseLen : Nat) (endsNl : Bool) : Bool :=
  (baseLen > 0) && !endsNl

def appendedLen (baseLen : Nat) (endsNl : Bool) (suffixLen : Nat) : Nat :=
  baseLen + (if needsNewline baseLen endsNl then 1 else 0) + suffixLen

theorem needsNewline_empty_false (endsNl : Bool) :
    needsNewline 0 endsNl = false := by
  cases endsNl <;> rfl

theorem needsNewline_already_newline_false (baseLen : Nat) :
    needsNewline baseLen true = false := by
  simp [needsNewline]

theorem needsNewline_nonempty_no_nl_true (k : Nat) :
    needsNewline (k + 1) false = true := by
  simp [needsNewline]

theorem appendedLen_ge_sum (baseLen : Nat) (endsNl : Bool) (suffixLen : Nat) :
    baseLen + suffixLen <= appendedLen baseLen endsNl suffixLen := by
  unfold appendedLen
  cases needsNewline baseLen endsNl <;> omega

theorem appendedLen_le_sum_plus_one (baseLen : Nat) (endsNl : Bool) (suffixLen : Nat) :
    appendedLen baseLen endsNl suffixLen <= baseLen + suffixLen + 1 := by
  unfold appendedLen
  cases needsNewline baseLen endsNl <;> simp <;> omega

theorem appendedLen_empty_exact (endsNl : Bool) (suffixLen : Nat) :
    appendedLen 0 endsNl suffixLen = suffixLen := by
  simp [appendedLen, needsNewline]

end F6CliStderrJoin
