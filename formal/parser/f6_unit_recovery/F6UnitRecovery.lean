namespace F6UnitRecovery

inductive CompletionOutcome where
  | err
  | none
  | some
  deriving DecidableEq, Repr

inductive OwnershipOutcome where
  | err
  | ok
  deriving DecidableEq, Repr

inductive RecoveryResult where
  | typeErr
  | ownershipErr
  | initial
  | completed
  deriving DecidableEq, Repr

inductive BasicResult where
  | ownershipErr
  | notBasic
  | basicOk
  deriving DecidableEq, Repr

def recoveryStage (hasValidBasic : Bool) (comp : CompletionOutcome) (recheck : OwnershipOutcome) :
    RecoveryResult :=
  if !hasValidBasic then
    .initial
  else
    match comp with
    | .err => .typeErr
    | .none => .initial
    | .some =>
      match recheck with
      | .err => .ownershipErr
      | .ok => .completed

def basicDispatch (isBasic : Bool) (own : OwnershipOutcome) : BasicResult :=
  if !isBasic then
    .notBasic
  else
    match own with
    | .err => .ownershipErr
    | .ok => .basicOk

/-- 定理 1（complete finite domain）：基础类型无效时，恢复编排恒保留初始产物，与补全/重查结果无关。 -/
theorem recovery_invalidBasic_skips_completion
    (comp : CompletionOutcome) (recheck : OwnershipOutcome) :
    recoveryStage false comp recheck = .initial := by
  rfl

/-- 定理 2（complete finite domain）：基础类型有效且补全报内部错时，恒传播类型内部错误。 -/
theorem recovery_completionErr_propagates (recheck : OwnershipOutcome) :
    recoveryStage true .err recheck = .typeErr := by
  rfl

/-- 定理 3（complete finite domain）：基础类型有效且补全返回 `none` 时，恒保留初始产物。 -/
theorem recovery_completionNone_keeps_initial (recheck : OwnershipOutcome) :
    recoveryStage true .none recheck = .initial := by
  rfl

/-- 定理 4（complete finite domain）：基础类型有效且补全返回 `some` 时，结果精确由重查决定。 -/
theorem recovery_completionSome_follows_recheck (recheck : OwnershipOutcome) :
    (recoveryStage true .some recheck = .completed ↔ recheck = .ok) ∧
    (recoveryStage true .some recheck = .ownershipErr ↔ recheck = .err) := by
  cases recheck <;> simp [recoveryStage]

/-- 定理 5（complete finite domain）：`NotBasic` 分流恒跳过所有权检查，直接返回 `.notBasic`。 -/
theorem basicDispatch_notBasic_skips_ownership (own : OwnershipOutcome) :
    basicDispatch false own = .notBasic := by
  rfl

/-- 定理 6（complete finite domain）：基础类型通过时，分流结果精确等价于所有权检查成功/失败。 -/
theorem basicDispatch_basic_exact (own : OwnershipOutcome) :
    (basicDispatch true own = .basicOk ↔ own = .ok) ∧
    (basicDispatch true own = .ownershipErr ↔ own = .err) := by
  cases own <;> simp [basicDispatch]

end F6UnitRecovery
