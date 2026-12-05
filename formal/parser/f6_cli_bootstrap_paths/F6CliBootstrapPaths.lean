namespace F6CliBootstrapPaths

inductive BootstrapPathCheck where
  | ok
  | invalidPaths
  | objectExists
  | executableExists
  deriving DecidableEq, Repr

def pairwiseDistinct (so se oe : Bool) : Bool :=
  !(so || se || oe)

def validateState (so se oe objExists exeExists : Bool) : BootstrapPathCheck :=
  if !pairwiseDistinct so se oe then
    .invalidPaths
  else if objExists then
    .objectExists
  else if exeExists then
    .executableExists
  else
    .ok

theorem pairwiseDistinct_iff (so se oe : Bool) :
    pairwiseDistinct so se oe = true ↔ so = false ∧ se = false ∧ oe = false := by
  cases so <;> cases se <;> cases oe <;> decide

theorem validateState_overlap_precedence (objExists exeExists : Bool) :
    validateState true false false objExists exeExists = .invalidPaths := by
  cases objExists <;> cases exeExists <;> rfl

theorem validateState_obj_before_exe (exeExists : Bool) :
    validateState false false false true exeExists = .objectExists := by
  cases exeExists <;> rfl

theorem validateState_ok_iff (so se oe objExists exeExists : Bool) :
    validateState so se oe objExists exeExists = .ok ↔
      so = false ∧ se = false ∧ oe = false ∧ objExists = false ∧ exeExists = false := by
  cases so <;> cases se <;> cases oe <;> cases objExists <;> cases exeExists <;> decide

theorem validateState_exe_exists :
    validateState false false false false true = .executableExists := by
  rfl

theorem pairwiseDistinct_obj_eq_exe_false (so se : Bool) :
    pairwiseDistinct so se true = false := by
  cases so <;> cases se <;> rfl

end F6CliBootstrapPaths
