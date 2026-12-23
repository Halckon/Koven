/-
  F6 第四十七片：`type_checking/flow_effects`（`when_prefix` 与 `syntactic_jumps`）形式化模型。
  对应生产内核：`crates/lang-frontend/src/type_checking/flow_effects/when_prefix_jumps_kernel.rs`
-/

namespace F6WhenPrefixJumps

structure WhenConditionStepResult where
  mayMatch : Bool
  terminatesWhen : Bool
  deriving DecidableEq, Repr

inductive CallCalleeShape where
  | nameOrSuper
  | directMember
  | safeMember
  | other
  deriving DecidableEq, Repr

inductive CallEvalScope where
  | argumentsOnly
  | receiverAndArguments
  | receiverOnly
  | conservativeNoStop
  deriving DecidableEq, Repr

def whenConditionOutcome
    (subjectful isExpr : Bool) (exprOutcome : Bool × Bool) : Bool × Bool :=
  if !subjectful && isExpr then exprOutcome else (true, true)

def whenConditionStep
    (mayMatch operandStops : Bool) (outcome : Bool × Bool) : WhenConditionStepResult :=
  if operandStops then
    { mayMatch := mayMatch, terminatesWhen := true }
  else
    { mayMatch := mayMatch || outcome.1, terminatesWhen := !outcome.2 }

def runWhenConditions
    (mayMatch : Bool) : List (Bool × Bool × Bool) → WhenConditionStepResult
  | [] => { mayMatch := mayMatch, terminatesWhen := false }
  | (stops, yes, no) :: rest =>
    let step := whenConditionStep mayMatch stops (yes, no)
    if step.terminatesWhen then step else runWhenConditions step.mayMatch rest

def ifStops (condStops thenStops : Bool) (elseStops : Option Bool) : Bool :=
  condStops || (thenStops && elseStops == some true)

def whenStops (subjectStops mayMiss mayCompleteEntry : Bool) : Bool :=
  subjectStops || (!mayMiss && !mayCompleteEntry)

def sequenceStops : List Bool → Bool
  | [] => false
  | b :: rest => if b then true else sequenceStops rest

def callCalleeEvalScope : CallCalleeShape → CallEvalScope
  | .nameOrSuper => .argumentsOnly
  | .directMember => .receiverAndArguments
  | .safeMember => .receiverOnly
  | .other => .conservativeNoStop

/-- 1. 无界定理：对任意长度 `xs : List Bool`，`sequenceStops xs = true` 当且仅当存在子节点必停。 -/
theorem sequenceStops_iff_exists_true (xs : List Bool) :
    sequenceStops xs = true ↔ true ∈ xs := by
  induction xs with
  | nil => simp [sequenceStops]
  | cons b rest ih =>
    cases b <;> simp [sequenceStops, ih]

/-- 2. 无界定理：对任意两段节点序列 `xs, ys : List Bool`，`sequenceStops` 满足拼接同态律。 -/
theorem sequenceStops_append (xs ys : List Bool) :
    sequenceStops (xs ++ ys) = (sequenceStops xs || sequenceStops ys) := by
  induction xs with
  | nil => simp [sequenceStops]
  | cons b rest ih =>
    cases b <;> simp [sequenceStops, ih]

/-- 3. 无界定理：对任意长度条件列表，`runWhenConditions` 保持 `mayMatch` 单调递增。 -/
theorem runWhenConditions_mayMatch_monotone (conds : List (Bool × Bool × Bool)) :
    (runWhenConditions true conds).mayMatch = true := by
  induction conds with
  | nil => rfl
  | cons c rest ih =>
    rcases c with ⟨stops, yes, no⟩
    cases stops <;> cases yes <;> cases no <;>
      simp [runWhenConditions, whenConditionStep, ih]

/-- 4. 完整有限域定理：`whenConditionStep` 精确刻画操作数必停与正常分支命中/终止条件。 -/
theorem whenConditionStep_exact (mayMatch stops yes no : Bool) :
    (stops = true →
      whenConditionStep mayMatch true (yes, no) = { mayMatch := mayMatch, terminatesWhen := true }) ∧
    (stops = false →
      whenConditionStep mayMatch false (yes, no) =
        { mayMatch := mayMatch || yes, terminatesWhen := !no }) := by
  cases mayMatch <;> cases stops <;> cases yes <;> cases no <;> decide

/-- 5. 完整有限域定理：`ifStops` 缺省 `else` 永不因 `then` 必停，且 `whenStops` 可漏过时永不因分支体必停。 -/
theorem ifStops_and_whenStops_soundness
    (condStops thenStops subjStops mayComplete : Bool) :
    ifStops condStops thenStops none = condStops ∧
    whenStops subjStops true mayComplete = subjStops := by
  cases condStops <;> cases thenStops <;> cases subjStops <;> cases mayComplete <;> decide

/-- 6. 完整有限域定理：安全成员调用 `?.` 仅无条件求值 receiver，绝不无条件求值实参。 -/
theorem callCalleeEvalScope_safe_excludes_args (shape : CallCalleeShape) :
    (callCalleeEvalScope shape = .receiverOnly ↔ shape = .safeMember) ∧
    ((callCalleeEvalScope shape = .argumentsOnly ∨
      callCalleeEvalScope shape = .receiverAndArguments) ↔
      (shape = .nameOrSuper ∨ shape = .directMember)) := by
  cases shape <;> simp [callCalleeEvalScope]

end F6WhenPrefixJumps
