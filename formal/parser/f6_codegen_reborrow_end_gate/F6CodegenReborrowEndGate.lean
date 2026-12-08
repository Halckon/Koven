namespace F6CodegenReborrowEndGate

inductive Verdict where
  | ended
  | ownerLoanConflict
  | loanDependencyActive
  | loanInactive
  deriving DecidableEq

def checkLoanEnd (hasLiveHolder hasActiveDescendant loanWasActive : Bool) : Verdict :=
  if hasLiveHolder then .ownerLoanConflict
  else if hasActiveDescendant then .loanDependencyActive
  else if !loanWasActive then .loanInactive
  else .ended

def sameUniqueOrigin (left right : Nat) (leftU rightU : Option Nat) : Bool :=
  if left == right then true
  else
    match leftU, rightU with
    | some a, some b => a == b
    | _, _ => false

theorem loanEnd_ended_iff (holder desc active : Bool) :
    checkLoanEnd holder desc active = .ended ↔
      holder = false ∧ desc = false ∧ active = true := by
  cases holder <;> cases desc <;> cases active <;> simp [checkLoanEnd]

theorem loanEnd_holder_priority (desc active : Bool) :
    checkLoanEnd true desc active = .ownerLoanConflict := by
  simp [checkLoanEnd]

theorem loanEnd_descendant_priority (active : Bool) :
    checkLoanEnd false true active = .loanDependencyActive := by
  simp [checkLoanEnd]

theorem loanEnd_inactive_when_unblocked :
    checkLoanEnd false false false = .loanInactive := rfl

theorem sameUniqueOrigin_refl (x : Nat) (u : Option Nat) :
    sameUniqueOrigin x x u u = true := by
  simp [sameUniqueOrigin]

private theorem nat_beq_comm (x y : Nat) : (x == y) = (y == x) := by
  by_cases h : x = y
  · subst h; simp
  · rw [beq_false_of_ne h, beq_false_of_ne (Ne.symm h)]

theorem sameUniqueOrigin_symm (x y : Nat) (ux uy : Option Nat) :
    sameUniqueOrigin x y ux uy = sameUniqueOrigin y x uy ux := by
  unfold sameUniqueOrigin
  rw [nat_beq_comm x y]
  cases (y == x)
  · cases ux <;> cases uy <;> simp [nat_beq_comm]
  · rfl

end F6CodegenReborrowEndGate
