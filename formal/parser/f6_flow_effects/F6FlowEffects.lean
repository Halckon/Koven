/-
  F6 第四十五片：`type_checking/flow_effects` 布尔抽象代数、反向边需求传播与流版本恢复形式化模型。
  对应生产内核：`crates/lang-frontend/src/type_checking/flow_effects_kernel.rs`
-/

namespace F6FlowEffects

abbrev Outcomes := Bool × Bool

def booleanLiteralOutcomes (v : Bool) : Outcomes :=
  (v, !v)

def negateOutcomes (o : Outcomes) : Outcomes :=
  (o.2, o.1)

def logicalAndOutcomes (a b : Outcomes) : Outcomes :=
  (a.1 && b.1, a.2 || (a.1 && b.2))

def logicalOrOutcomes (a b : Outcomes) : Outcomes :=
  (a.1 || (a.2 && b.1), a.2 && b.2)

def rhsIsBypassed (a : Outcomes) (isAnd : Bool) : Bool :=
  if isAnd then !a.1 else !a.2

def logicalAndChildDemands (want : Outcomes) (leftTrue : Bool) (right : Outcomes) :
    Outcomes × Outcomes :=
  let leftDemand := ((want.1 && right.1) || (want.2 && right.2), want.2)
  let rightDemand := (leftTrue && want.1 && right.1, leftTrue && want.2 && right.2)
  (leftDemand, rightDemand)

def logicalOrChildDemands (want : Outcomes) (leftFalse : Bool) (right : Outcomes) :
    Outcomes × Outcomes :=
  let leftDemand := (want.1, (want.1 && right.1) || (want.2 && right.2))
  let rightDemand := (leftFalse && want.1 && right.1, leftFalse && want.2 && right.2)
  (leftDemand, rightDemand)

def canRestoreBypassedVersion (maxVersion : Nat) (previous current : Option Nat) : Bool :=
  let prev := previous.getD 0
  let curr := current.getD 0
  decide (curr ≠ maxVersion ∧ prev < curr)

/-- 1. 无界定理：对任意上限 `maxVersion : Nat` 与任意版本 `previous, current : Option Nat`，
    版本恢复当且仅当当前版本未饱和且严格大于进入前版本。 -/
theorem canRestoreBypassedVersion_exact (maxVersion : Nat) (previous current : Option Nat) :
    canRestoreBypassedVersion maxVersion previous current = true ↔
      (current.getD 0 ≠ maxVersion ∧ previous.getD 0 < current.getD 0) := by
  simp [canRestoreBypassedVersion]

/-- 2. 完整有限域定理：布尔抽象结果上的德摩根律与逻辑非对合性。 -/
theorem booleanOutcomes_demorgan_and_involutive (a b : Outcomes) :
    negateOutcomes (negateOutcomes a) = a ∧
    negateOutcomes (logicalAndOutcomes a b) =
      logicalOrOutcomes (negateOutcomes a) (negateOutcomes b) ∧
    negateOutcomes (logicalOrOutcomes a b) =
      logicalAndOutcomes (negateOutcomes a) (negateOutcomes b) := by
  rcases a with ⟨a1, a2⟩
  rcases b with ⟨b1, b2⟩
  cases a1 <;> cases a2 <;> cases b1 <;> cases b2 <;> decide

/-- 3. 完整有限域定理：短路 `&&` 与 `||` 在抽象结果域上均满足结合律。 -/
theorem booleanOutcomes_and_or_associative (a b c : Outcomes) :
    logicalAndOutcomes (logicalAndOutcomes a b) c =
      logicalAndOutcomes a (logicalAndOutcomes b c) ∧
    logicalOrOutcomes (logicalOrOutcomes a b) c =
      logicalOrOutcomes a (logicalOrOutcomes b c) := by
  rcases a with ⟨a1, a2⟩
  rcases b with ⟨b1, b2⟩
  rcases c with ⟨c1, c2⟩
  cases a1 <;> cases a2 <;> cases b1 <;> cases b2 <;> cases c1 <;> cases c2 <;> decide

/-- 4. 完整有限域定理：一旦 `rhsIsBypassed` 成立，右操作数抽象结果完全不影响整体结果。 -/
theorem rhsIsBypassed_implies_rhs_irrelevant (a b c : Outcomes) :
    (rhsIsBypassed a true = true → logicalAndOutcomes a b = logicalAndOutcomes a c) ∧
    (rhsIsBypassed a false = true → logicalOrOutcomes a b = logicalOrOutcomes a c) := by
  rcases a with ⟨a1, a2⟩
  rcases b with ⟨b1, b2⟩
  rcases c with ⟨c1, c2⟩
  cases a1 <;> cases a2 <;> cases b1 <;> cases b2 <;> cases c1 <;> cases c2 <;> decide

/-- 5. 完整有限域定理：空需求传播与左侧旁路时右子需求归零。 -/
theorem childDemands_empty_and_bypass_zero (want right : Outcomes) (leftFlag : Bool) :
    (want = (false, false) →
      logicalAndChildDemands want leftFlag right = ((false, false), (false, false)) ∧
      logicalOrChildDemands want leftFlag right = ((false, false), (false, false))) ∧
    (leftFlag = false →
      (logicalAndChildDemands want leftFlag right).2 = (false, false) ∧
      (logicalOrChildDemands want leftFlag right).2 = (false, false)) := by
  rcases want with ⟨w1, w2⟩
  rcases right with ⟨r1, r2⟩
  cases w1 <;> cases w2 <;> cases r1 <;> cases r2 <;> cases leftFlag <;> decide

/-- 6. 完整有限域定理：反向需求传播满足德摩根对偶律。 -/
theorem childDemands_demorgan_duality (want right : Outcomes) (leftFlag : Bool) :
    let (andL, andR) := logicalAndChildDemands want leftFlag right
    let (orL, orR) :=
      logicalOrChildDemands (negateOutcomes want) leftFlag (negateOutcomes right)
    orL = negateOutcomes andL ∧ orR = negateOutcomes andR := by
  rcases want with ⟨w1, w2⟩
  rcases right with ⟨r1, r2⟩
  cases w1 <;> cases w2 <;> cases r1 <;> cases r2 <;> cases leftFlag <;> decide

end F6FlowEffects
