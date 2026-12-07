/-!
# F6 Codegen RHS Join Gate — Machine-Checked Proofs (SPEC-0672)
-/

namespace F6CodegenRhsJoinGate

def isRhsJoinSignature (paramCount blockCount : Nat) (isIntList isCarrier isSharedBool : Bool) : Bool :=
  decide (paramCount = 3) && decide (blockCount = 4) && isIntList && isCarrier && isSharedBool

def isRhsDiamondTopology (sameTarget distinctFour : Bool) (lc ic dc : Nat) : Bool :=
  sameTarget && distinctFour && decide (lc = 1) && decide (ic = 1) && decide (dc = 1)

def isRhsDoneTerminalValid (im ia ir dm dr na re : Bool) : Bool :=
  im && ia && ir && dm && dr && na && re

theorem rhsSig_requires_three_params_and_four_blocks (pc bc : Nat) (l c f : Bool) :
    isRhsJoinSignature pc bc l c f = true → pc = 3 ∧ bc = 4 := by
  simp [isRhsJoinSignature]
  intro h1 h2 _ _ _
  exact ⟨h1, h2⟩

theorem rhsSig_iff (pc bc : Nat) (l c f : Bool) :
    isRhsJoinSignature pc bc l c f = true ↔
      pc = 3 ∧ bc = 4 ∧ l = true ∧ c = true ∧ f = true := by
  simp [isRhsJoinSignature, and_assoc]

theorem rhsDiamond_requires_single_carrier_per_block (st d4 : Bool) (lc ic dc : Nat) :
    isRhsDiamondTopology st d4 lc ic dc = true → lc = 1 ∧ ic = 1 ∧ dc = 1 := by
  simp [isRhsDiamondTopology]
  intro _ _ h1 h2 h3
  exact ⟨h1, h2, h3⟩

theorem rhsDiamond_requires_merged_target (d4 : Bool) (lc ic dc : Nat) :
    isRhsDiamondTopology false d4 lc ic dc = false := rfl

theorem rhsDoneTerminal_rejects_abort (im ia ir dm dr re : Bool) :
    isRhsDoneTerminalValid im ia ir dm dr false re = false := by
  cases im <;> cases ia <;> cases ir <;> cases dm <;> cases dr <;> cases re <;> rfl

theorem rhsDoneTerminal_iff (im ia ir dm dr na re : Bool) :
    isRhsDoneTerminalValid im ia ir dm dr na re = true ↔
      im = true ∧ ia = true ∧ ir = true ∧ dm = true ∧ dr = true ∧ na = true ∧ re = true := by
  cases im <;> cases ia <;> cases ir <;> cases dm <;> cases dr <;> cases na <;> cases re <;>
    simp [isRhsDoneTerminalValid]

end F6CodegenRhsJoinGate
