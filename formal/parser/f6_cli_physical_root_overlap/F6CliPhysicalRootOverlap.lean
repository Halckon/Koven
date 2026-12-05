namespace F6CliPhysicalRootOverlap

def physicalOverlap (leftContainsRight rightContainsLeft : Bool) : Bool :=
  leftContainsRight || rightContainsLeft

theorem physicalOverlap_symm (a b : Bool) :
    physicalOverlap a b = physicalOverlap b a := by
  cases a <;> cases b <;> rfl

theorem physicalOverlap_disjoint_iff (a b : Bool) :
    physicalOverlap a b = false ↔ a = false ∧ b = false := by
  cases a <;> cases b <;> simp [physicalOverlap]

theorem physicalOverlap_left_true (b : Bool) :
    physicalOverlap true b = true := by
  rfl

theorem physicalOverlap_right_true (a : Bool) :
    physicalOverlap a true = true := by
  cases a <;> rfl

theorem physicalOverlap_reflexive :
    physicalOverlap true true = true := by
  rfl

theorem physicalOverlap_iff (a b : Bool) :
    physicalOverlap a b = true ↔ a = true ∨ b = true := by
  cases a <;> cases b <;> simp [physicalOverlap]

end F6CliPhysicalRootOverlap
