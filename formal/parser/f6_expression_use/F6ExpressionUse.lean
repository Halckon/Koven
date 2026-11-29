/-
  F6 第四十三片：`type_checking/expression_use` 表达式语境与 `inout` 存储解包形式化模型。
  对应生产内核：`crates/lang-frontend/src/type_checking/expression_use_kernel.rs`
-/

namespace F6ExpressionUse

inductive StatementContainerKind where
  | block
  | lambdaBody
  | controlBody
  deriving DecidableEq, Repr

inductive ExprShape where
  | group
  | name
  | ifExpr
  | whenExpr
  | other
  deriving DecidableEq, Repr

inductive StatementPropagationKind where
  | unwrapGroup
  | controlIf
  | controlWhen
  | leaf
  deriving DecidableEq, Repr

inductive InoutStorageStep where
  | unwrapGroup
  | markInoutStorage
  | stop
  deriving DecidableEq, Repr

inductive ControlTailKind where
  | expression
  | controlBody
  | other
  deriving DecidableEq, Repr

inductive ControlTailAction where
  | markExpression
  | inspectLastElement
  | stop
  deriving DecidableEq, Repr

def tailIsValueContext : StatementContainerKind → Bool
  | .block => false
  | .lambdaBody => true
  | .controlBody => true

def isStatementPosition (kind : StatementContainerKind) (index len : Nat) : Bool :=
  decide (index < len) && (!tailIsValueContext kind || decide (index + 1 < len))

def inoutStorageStep : ExprShape → InoutStorageStep
  | .group => .unwrapGroup
  | .name => .markInoutStorage
  | .ifExpr => .stop
  | .whenExpr => .stop
  | .other => .stop

def statementPropagationKind : ExprShape → StatementPropagationKind
  | .group => .unwrapGroup
  | .ifExpr => .controlIf
  | .whenExpr => .controlWhen
  | .name => .leaf
  | .other => .leaf

def controlTailAction : ControlTailKind → Bool → ControlTailAction
  | .expression, _ => .markExpression
  | .controlBody, true => .inspectLastElement
  | .controlBody, false => .stop
  | .other, _ => .stop

def resolveInoutChain : List ExprShape → Option Nat
  | [] => none
  | s :: rest =>
    match inoutStorageStep s with
    | .unwrapGroup => (resolveInoutChain rest).map (· + 1)
    | .markInoutStorage => some 0
    | .stop => none

/-- 1. 无界定理：Block 容器内全部合法下标均处于语句位。 -/
theorem statementPosition_block_all_elements (index len : Nat) :
    isStatementPosition .block index len = decide (index < len) := by
  simp [isStatementPosition, tailIsValueContext]

/-- 2. 无界定理：尾表达式为值语境的容器（LambdaBody/ControlBody）精确排除末尾元素。 -/
theorem statementPosition_valueTail_excludes_last
    (kind : StatementContainerKind) (index len : Nat)
    (h : tailIsValueContext kind = true) :
    isStatementPosition kind index len = decide (index + 1 < len) := by
  simp only [isStatementPosition, h, Bool.not_true, Bool.false_or]
  by_cases hlt : index + 1 < len
  · have hlt' : index < len := Nat.lt_of_succ_lt hlt
    simp [hlt, hlt']
  · by_cases hlt' : index < len
    · simp [hlt, hlt']
    · simp [hlt, hlt']

/-- 3. 无界定理：在任意长度括号链前追加 Group 节点仅将目标下标平移 +1。 -/
theorem inoutChain_group_prefix_invariant (chain : List ExprShape) :
    resolveInoutChain (.group :: chain) = (resolveInoutChain chain).map (· + 1) := by
  rfl

/-- 4. 完整有限域定理：`inoutStorageStep` 精确划分 Group / Name / Stop。 -/
theorem inoutStorageStep_exact_partition (s : ExprShape) :
    (inoutStorageStep s = .unwrapGroup ↔ s = .group) ∧
    (inoutStorageStep s = .markInoutStorage ↔ s = .name) := by
  cases s <;> simp [inoutStorageStep]

/-- 5. 完整有限域定理：`statementPropagationKind` 精确划分叶节点与可传播节点。 -/
theorem statementPropagation_exact_partition (s : ExprShape) :
    statementPropagationKind s = .leaf ↔ (s = .name ∨ s = .other) := by
  cases s <;> simp [statementPropagationKind]

/-- 6. 完整有限域定理：`controlTailAction` 精确刻画单表达式、非空/空 ControlBody 与其他语句动作。 -/
theorem controlTailAction_exact (k : ControlTailKind) (hasLast : Bool) :
    (controlTailAction k hasLast = .markExpression ↔ k = .expression) ∧
    (controlTailAction k hasLast = .inspectLastElement ↔ k = .controlBody ∧ hasLast = true) := by
  cases k <;> cases hasLast <;> simp [controlTailAction]

end F6ExpressionUse
