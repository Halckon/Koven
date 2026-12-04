namespace F6CliLinkerOutcome

inductive LinkerDecision where
  | ok
  | cancelled (signal : Nat)
  | failed
  deriving DecidableEq, Repr

def decideLinker (before after : Option Nat) (success : Bool) : LinkerDecision :=
  match before with
  | some s => .cancelled s
  | none =>
      match after with
      | some s => .cancelled s
      | none => if success then .ok else .failed

theorem decideLinker_before_precedence (s : Nat) (after : Option Nat) (success : Bool) :
    decideLinker (some s) after success = .cancelled s := by
  rfl

theorem decideLinker_after_precedence (s : Nat) (success : Bool) :
    decideLinker none (some s) success = .cancelled s := by
  rfl

theorem decideLinker_ok_iff (before after : Option Nat) (success : Bool) :
    decideLinker before after success = .ok ↔ before = none ∧ after = none ∧ success = true := by
  cases before <;> cases after <;> cases success <;> simp [decideLinker]

theorem decideLinker_failed_iff (before after : Option Nat) (success : Bool) :
    decideLinker before after success = .failed ↔ before = none ∧ after = none ∧ success = false := by
  cases before <;> cases after <;> cases success <;> simp [decideLinker]

theorem decideLinker_before_never_ok (s : Nat) (after : Option Nat) (success : Bool) :
    decideLinker (some s) after success ≠ .ok := by
  simp [decideLinker]

theorem decideLinker_after_never_ok (s : Nat) (success : Bool) :
    decideLinker none (some s) success ≠ .ok := by
  simp [decideLinker]

end F6CliLinkerOutcome
