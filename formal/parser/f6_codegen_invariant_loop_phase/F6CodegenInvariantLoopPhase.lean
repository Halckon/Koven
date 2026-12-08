/-!
# F6 Codegen Invariant Loop Phase Machine — Machine-Checked Proofs (SPEC-0670)
-/

namespace F6CodegenInvariantLoopPhase

inductive DoneBlockOp where
  | providerBorrowEnd
  | invokeOwner (idx : Nat)
  | dropOwner (idx : Nat)
  | scalarConst
  | other
  deriving DecidableEq

def isValidInvariantLoopShape (blockCount distinctBlocks ownerCount : Nat) (backHitsHeader returnEmpty : Bool) : Bool :=
  decide (blockCount = 4) &&
  decide (distinctBlocks = 4) &&
  (decide (ownerCount = 1) || decide (ownerCount = 2)) &&
  backHitsHeader &&
  returnEmpty

def stepDonePhase (phase : Nat) (op : DoneBlockOp) : Option Nat :=
  match op with
  | .providerBorrowEnd =>
    if phase = 0 then some 1 else none
  | .invokeOwner idx =>
    if phase > 0 && phase % 2 == 1 && (phase - 1) / 2 == idx then
      some (phase + 1)
    else
      none
  | .dropOwner idx =>
    if phase > 0 && phase % 2 == 0 && (phase - 1) / 2 == idx then
      some (phase + 1)
    else
      none
  | .scalarConst => some phase
  | .other => none

theorem loopShape_requires_four_blocks (bc dc oc : Nat) (bh re : Bool) :
    isValidInvariantLoopShape bc dc oc bh re = true → bc = 4 ∧ dc = 4 := by
  simp [isValidInvariantLoopShape]
  intro hbc hdc _ _ _
  exact ⟨hbc, hdc⟩

theorem loopShape_owner_count_one_or_two (bc dc oc : Nat) (bh re : Bool) :
    isValidInvariantLoopShape bc dc oc bh re = true → oc = 1 ∨ oc = 2 := by
  simp [isValidInvariantLoopShape]
  intro _ _ hoc _ _
  exact hoc

theorem stepDonePhase_borrowEnd_from_zero :
    stepDonePhase 0 .providerBorrowEnd = some 1 := rfl

theorem stepDonePhase_borrowEnd_nonzero_none (p : Nat) (h : p ≠ 0) :
    stepDonePhase p .providerBorrowEnd = none := by
  simp [stepDonePhase, h]

theorem stepDonePhase_scalarConst_preserves (p : Nat) :
    stepDonePhase p .scalarConst = some p := rfl

theorem stepDonePhase_other_none (p : Nat) :
    stepDonePhase p .other = none := rfl

end F6CodegenInvariantLoopPhase
