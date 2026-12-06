namespace F6CodegenDominanceGate

inductive Verdict where
  | valid
  | useBeforeDefinition
  | nonDominatingUse
  deriving DecidableEq

def checkDominance (sameBlock : Bool) (defPos usePos : Option Nat) (defDominatesUse : Bool) : Verdict :=
  if sameBlock then
    match defPos, usePos with
    | some d, some u => if d ≥ u then .useBeforeDefinition else .valid
    | _, _ => .valid
  else if !defDominatesUse then
    .nonDominatingUse
  else
    .valid

theorem sameBlock_blockParam_valid (usePos : Option Nat) (dom : Bool) :
    checkDominance true none usePos dom = .valid := by
  simp [checkDominance]

theorem sameBlock_terminator_valid (defPos : Option Nat) (dom : Bool) :
    checkDominance true defPos none dom = .valid := by
  cases defPos <;> simp [checkDominance]

theorem sameBlock_defGeUse_useBeforeDef (d u : Nat) (dom : Bool) (h : d ≥ u) :
    checkDominance true (some d) (some u) dom = .useBeforeDefinition := by
  simp [checkDominance, h]

theorem sameBlock_defLtUse_valid (d u : Nat) (dom : Bool) (h : d < u) :
    checkDominance true (some d) (some u) dom = .valid := by
  have hge : ¬ (d ≥ u) := Nat.not_le_of_gt h
  simp [checkDominance, hge]

theorem crossBlock_dominated_valid (defPos usePos : Option Nat) :
    checkDominance false defPos usePos true = .valid := by
  simp [checkDominance]

theorem crossBlock_notDominated_nonDominating (defPos usePos : Option Nat) :
    checkDominance false defPos usePos false = .nonDominatingUse := by
  simp [checkDominance]

end F6CodegenDominanceGate
