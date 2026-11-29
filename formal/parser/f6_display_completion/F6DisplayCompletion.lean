namespace F6DisplayCompletion

def identityValid (typedCompat ownedMatches : Bool) : Bool :=
  typedCompat && ownedMatches

def completionEligible (validFacts diagEmpty deferredEmpty validBasic hasConst : Bool) : Bool :=
  validFacts && diagEmpty && deferredEmpty && (validBasic || hasConst)

def shouldIncludeExplicitCall (wasEntered : Bool) (mayDispatch : Option Bool) : Bool :=
  wasEntered && (mayDispatch != some false)

/-- 定理 1（complete finite domain）：身份门为真当且仅当两项兼容检查均通过。 -/
theorem identityValid_exact (a b : Bool) :
    identityValid a b = true ↔ a = true ∧ b = true := by
  cases a <;> cases b <;> simp [identityValid]

/-- 定理 2（complete finite domain）：资格门精确等价于前三项全真且基础/常量能力至少其一成立。 -/
theorem completionEligible_exact (f d def_ b c : Bool) :
    completionEligible f d def_ b c = true ↔
      f = true ∧ d = true ∧ def_ = true ∧ (b = true ∨ c = true) := by
  cases f <;> cases d <;> cases def_ <;> cases b <;> cases c <;> simp [completionEligible]

/-- 定理 3（complete finite domain）：资格门关于基础类型能力与常量控制能力对称。 -/
theorem completionEligible_symmetric_capabilities (f d def_ b c : Bool) :
    completionEligible f d def_ b c = completionEligible f d def_ c b := by
  cases f <;> cases d <;> cases def_ <;> cases b <;> cases c <;> rfl

/-- 定理 4（complete finite domain）：未进入的调用点恒被排除，与 `mayDispatch` 无关。 -/
theorem explicitCall_notEntered_always_false (m : Option Bool) :
    shouldIncludeExplicitCall false m = false := by
  rfl

/-- 定理 5（complete finite domain）：已明确不可派发（`some false`）的调用点恒被排除。 -/
theorem explicitCall_someFalse_always_false (e : Bool) :
    shouldIncludeExplicitCall e (some false) = false := by
  cases e <;> rfl

/-- 定理 6（complete finite domain）：已进入的调用点在 `none` 或 `some true` 时均被保留。 -/
theorem explicitCall_entered_exact (m : Option Bool) :
    shouldIncludeExplicitCall true m = true ↔ m ≠ some false := by
  cases m with
  | none => simp [shouldIncludeExplicitCall]
  | some b => cases b <;> simp [shouldIncludeExplicitCall]

end F6DisplayCompletion
