namespace F6CliPackageComponent

def matchesComponent (isNormal eqSeg : Bool) : Bool :=
  isNormal && eqSeg

def logicalSegmentCount (pkgSegs : Nat) : Nat :=
  pkgSegs + 1

theorem component_match_iff (isNormal eqSeg : Bool) :
    matchesComponent isNormal eqSeg = true ↔ isNormal = true ∧ eqSeg = true := by
  cases isNormal <;> cases eqSeg <;> simp [matchesComponent]

theorem component_non_normal_false (eqSeg : Bool) :
    matchesComponent false eqSeg = false := by
  rfl

theorem component_mismatch_false (isNormal : Bool) :
    matchesComponent isNormal false = false := by
  cases isNormal <;> rfl

theorem segmentCount_zero_is_one :
    logicalSegmentCount 0 = 1 := by
  rfl

theorem segmentCount_ge_one (pkgSegs : Nat) :
    1 <= logicalSegmentCount pkgSegs := by
  unfold logicalSegmentCount
  omega

theorem segmentCount_gt_pkg (pkgSegs : Nat) :
    pkgSegs < logicalSegmentCount pkgSegs := by
  unfold logicalSegmentCount
  omega

end F6CliPackageComponent
