namespace F6CodegenClosureSlots

inductive EnvStatus where
  | valid
  | missingEnvironment
  | slotCountMismatch
  deriving DecidableEq

structure HeaderReport where
  emptyCaptures : Bool
  envStatus : EnvStatus
  deriving DecidableEq

def checkClosureHeader (captureCount : Nat) (envFieldCount : Option Nat) : HeaderReport :=
  { emptyCaptures := captureCount == 0
    envStatus := match envFieldCount with
      | none => .missingEnvironment
      | some n => if n == captureCount then .valid else .slotCountMismatch }

def isSlotAligned (expectedMatchesField : Bool) : Bool := expectedMatchesField

theorem zeroCaptures_flagged_empty (env : Option Nat) :
    (checkClosureHeader 0 env).emptyCaptures = true := by
  simp [checkClosureHeader]

theorem missingEnv_reported (captureCount : Nat) :
    (checkClosureHeader captureCount none).envStatus = .missingEnvironment := by
  simp [checkClosureHeader]

theorem countMismatch_reported (captureCount fieldCount : Nat) (h : fieldCount ≠ captureCount) :
    (checkClosureHeader captureCount (some fieldCount)).envStatus = .slotCountMismatch := by
  have hne : (fieldCount == captureCount) = false := beq_false_of_ne h
  simp [checkClosureHeader, hne]

theorem validEnv_iff_some_eq (captureCount : Nat) (env : Option Nat) :
    (checkClosureHeader captureCount env).envStatus = .valid ↔ env = some captureCount := by
  cases env with
  | none => simp [checkClosureHeader]
  | some n =>
    by_cases h : n = captureCount
    · subst h; simp [checkClosureHeader]
    · have hne : (n == captureCount) = false := beq_false_of_ne h
      simp [checkClosureHeader, hne, h]

theorem nonEmpty_validEnv_has_positive_slots (captureCount fieldCount : Nat)
    (hnonempty : (checkClosureHeader captureCount (some fieldCount)).emptyCaptures = false)
    (hvalid : (checkClosureHeader captureCount (some fieldCount)).envStatus = .valid) :
    fieldCount > 0 := by
  have hne : captureCount ≠ 0 := by
    intro hz
    subst hz
    simp [checkClosureHeader] at hnonempty
  have heq : fieldCount = captureCount := by
    have := (validEnv_iff_some_eq captureCount (some fieldCount)).mp hvalid
    injection this
  omega

theorem slotAligned_iff_true (b : Bool) : isSlotAligned b = true ↔ b = true := by
  simp [isSlotAligned]

end F6CodegenClosureSlots
