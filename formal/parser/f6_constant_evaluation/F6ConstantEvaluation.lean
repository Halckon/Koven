namespace F6ConstantEvaluation

inductive BinOpClass where
  | logicalAnd
  | logicalOr
  | other
  deriving DecidableEq, Repr

inductive PrefixOp where
  | not
  | plus
  | minus
  deriving DecidableEq, Repr

inductive StepOutcome where
  | missingOperand
  | failed
  | value
  deriving DecidableEq, Repr

def logicalShortCircuits (leftBool : Option Bool) (op : BinOpClass) : Bool :=
  match leftBool, op with
  | some false, .logicalAnd => true
  | some true, .logicalOr => true
  | _, _ => false

def shouldFoldNegInt (op : PrefixOp) (isIntLit : Bool) : Bool :=
  (op == .minus) && isIntLit

def stepEvalOutcome (hasOperand evalOk : Bool) : StepOutcome :=
  if !hasOperand then
    .missingOperand
  else if evalOk then
    .value
  else
    .failed

/-- 定理 1（complete finite domain）：`&&` 短路当且仅当左操作数为 `some false`。 -/
theorem shortCircuit_and_iff_false (lb : Option Bool) :
    logicalShortCircuits lb .logicalAnd = true ↔ lb = some false := by
  cases lb with
  | none => simp [logicalShortCircuits]
  | some b => cases b <;> simp [logicalShortCircuits]

/-- 定理 2（complete finite domain）：`||` 短路当且仅当左操作数为 `some true`。 -/
theorem shortCircuit_or_iff_true (lb : Option Bool) :
    logicalShortCircuits lb .logicalOr = true ↔ lb = some true := by
  cases lb with
  | none => simp [logicalShortCircuits]
  | some b => cases b <;> simp [logicalShortCircuits]

/-- 定理 3（complete finite domain）：非逻辑二元运算符恒不短路。 -/
theorem shortCircuit_nonLogical_always_false (lb : Option Bool) :
    logicalShortCircuits lb .other = false := by
  cases lb with
  | none => rfl
  | some b => cases b <;> rfl

/-- 定理 4（complete finite domain）：非布尔左值（`none`）对任意二元运算符恒不短路。 -/
theorem shortCircuit_nonBool_always_false (op : BinOpClass) :
    logicalShortCircuits none op = false := by
  cases op <;> rfl

/-- 定理 5（complete finite domain）：负整数字面量直通当且仅当一元运算符为 `minus` 且操作数为整数字面量。 -/
theorem negIntFold_iff_minus_and_int (op : PrefixOp) (isInt : Bool) :
    shouldFoldNegInt op isInt = true ↔ op = .minus ∧ isInt = true := by
  cases op <;> cases isInt <;> simp [shouldFoldNegInt]

/-- 定理 6（complete finite domain）：缺操作数恒返回 `.missingOperand`；有操作数时结果精确由 `evalOk` 决定。 -/
theorem stepEval_missingOperand_vs_present (evalOk : Bool) :
    stepEvalOutcome false evalOk = .missingOperand ∧
    (stepEvalOutcome true evalOk = .value ↔ evalOk = true) ∧
    (stepEvalOutcome true evalOk = .failed ↔ evalOk = false) := by
  cases evalOk <;> simp [stepEvalOutcome]

end F6ConstantEvaluation
