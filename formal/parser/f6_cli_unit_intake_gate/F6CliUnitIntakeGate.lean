namespace F6CliUnitIntakeGate

inductive UnitIntakeMode where
  | disabled
  | single
  | crossFile
  deriving DecidableEq, Repr

inductive OwnershipRetryOutcome where
  | preparedResource
  | preparedLoopResource
  | incompleteOwnership
  deriving DecidableEq, Repr

inductive CheckedProductKind where
  | basic
  | constant
  | preparedResource
  | preparedLoopResource
  deriving DecidableEq, Repr

def decideRetry (mode : UnitIntakeMode) (hasRes allowsRes hasLoop : Bool) : OwnershipRetryOutcome :=
  if mode != .disabled && hasRes && allowsRes then
    .preparedResource
  else if mode == .single && hasLoop then
    .preparedLoopResource
  else
    .incompleteOwnership

def runDisplayCompletion : CheckedProductKind -> Bool
  | .basic => true
  | .constant => true
  | .preparedResource => false
  | .preparedLoopResource => false

theorem ownershipRetry_disabled_always_incomplete (a b c : Bool) :
    decideRetry .disabled a b c = .incompleteOwnership := by
  cases a <;> cases b <;> cases c <;> rfl

theorem ownershipRetry_crossfile_never_loop (a b c : Bool) :
    decideRetry .crossFile a b c ≠ .preparedLoopResource := by
  cases a <;> cases b <;> cases c <;> decide

theorem ownershipRetry_prepared_precedes_loop (c : Bool) :
    decideRetry .single true true c = .preparedResource := by
  cases c <;> rfl

theorem ownershipRetry_loop_requires_single (mode : UnitIntakeMode) (a b c : Bool)
    (h : decideRetry mode a b c = .preparedLoopResource) :
    mode = .single ∧ c = true := by
  cases mode <;> cases a <;> cases b <;> cases c <;> simp [decideRetry] at h ⊢

theorem displayCompletion_sealed_intakes_false :
    runDisplayCompletion .preparedResource = false ∧
    runDisplayCompletion .preparedLoopResource = false := by
  decide

theorem displayCompletion_ordinary_true :
    runDisplayCompletion .basic = true ∧
    runDisplayCompletion .constant = true := by
  decide

end F6CliUnitIntakeGate
