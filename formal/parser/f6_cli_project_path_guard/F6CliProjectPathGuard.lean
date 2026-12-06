namespace F6CliProjectPathGuard

inductive ProjectOutputGuard where
  | ok
  | overlapsInput
  | entersSourceDiscovery
  deriving DecidableEq, Repr

def outputGuard (om os ko ir : Bool) : ProjectOutputGuard :=
  if om || os then .overlapsInput
  else if ko && ir then .entersSourceDiscovery
  else .ok

def userPairEnabled (n : Nat) : Bool :=
  n == 2

theorem outputGuard_manifest_overlap_precedence (os ko ir : Bool) :
    outputGuard true os ko ir = .overlapsInput := by
  rfl

theorem outputGuard_source_overlap_precedence (ko ir : Bool) :
    outputGuard false true ko ir = .overlapsInput := by
  rfl

theorem outputGuard_ko_inside_root_rejected :
    outputGuard false false true true = .entersSourceDiscovery := by
  rfl

theorem outputGuard_non_ko_inside_root_ok :
    outputGuard false false false true = .ok := by
  rfl

theorem outputGuard_ok_iff (om os ko ir : Bool) :
    outputGuard om os ko ir = .ok ↔ om = false ∧ os = false ∧ !(ko && ir) = true := by
  cases om <;> cases os <;> cases ko <;> cases ir <;> decide

theorem userPair_iff_two (n : Nat) :
    userPairEnabled n = true ↔ n = 2 := by
  simp [userPairEnabled]

end F6CliProjectPathGuard
