/-
  F6 第四十九片：`ownership_checking/handoff` 与 `const_handoff` 交接身份门形式化模型。
  对应生产内核：`crates/lang-frontend/src/ownership_checking/handoff_kernel.rs`
-/

namespace F6HandoffGate

inductive GateResult where
  | ok
  | mismatchedSource
  | mismatchedAnalysis
  deriving DecidableEq, Repr

def validateSourceAnalysisGate
    (rebuiltOk indexMatches sigsOk : Bool) : GateResult :=
  if !rebuiltOk then .mismatchedSource
  else if !indexMatches || !sigsOk then .mismatchedAnalysis
  else .ok

def validateOwnedHandoffGate
    (sourceGate : GateResult) (ownershipOk : Bool) : GateResult :=
  match sourceGate with
  | .mismatchedSource => .mismatchedSource
  | .mismatchedAnalysis => .mismatchedAnalysis
  | .ok => if ownershipOk then .ok else .mismatchedAnalysis

/-- 1. 完整有限域定理：来源 index 重建失败严格优先返回 `mismatchedSource`。 -/
theorem sourceError_strict_precedence (indexMatches sigsOk ownOk : Bool) :
    validateOwnedHandoffGate (validateSourceAnalysisGate false indexMatches sigsOk) ownOk =
      .mismatchedSource := by
  cases indexMatches <;> cases sigsOk <;> cases ownOk <;> decide

/-- 2. 完整有限域定理：完整交接门放行当且仅当全部 4 项来源与分析身份校验通过。 -/
theorem handoffGate_ok_iff_all_four (rebuiltOk indexMatches sigsOk ownOk : Bool) :
    validateOwnedHandoffGate (validateSourceAnalysisGate rebuiltOk indexMatches sigsOk) ownOk = .ok ↔
      (rebuiltOk = true ∧ indexMatches = true ∧ sigsOk = true ∧ ownOk = true) := by
  cases rebuiltOk <;> cases indexMatches <;> cases sigsOk <;> cases ownOk <;> decide

/-- 3. 完整有限域定理：来源重建成功但任一分析身份不匹配时，恒返回 `mismatchedAnalysis`。 -/
theorem analysisError_exact_partition (indexMatches sigsOk ownOk : Bool) :
    validateOwnedHandoffGate (validateSourceAnalysisGate true indexMatches sigsOk) ownOk =
      .mismatchedAnalysis ↔
      (indexMatches = false ∨ sigsOk = false ∨ ownOk = false) := by
  cases indexMatches <;> cases sigsOk <;> cases ownOk <;> decide

/-- 4. 完整有限域定理：短路求值参数传递与非短路调用完全等价。 -/
theorem handoffGate_shortCircuit_equivalent (rebuiltOk indexMatches sigsOk ownOk : Bool) :
    let directSrc := validateSourceAnalysisGate rebuiltOk indexMatches sigsOk
    let scSrc := validateSourceAnalysisGate rebuiltOk (rebuiltOk && indexMatches)
      (rebuiltOk && indexMatches && sigsOk)
    validateOwnedHandoffGate directSrc ownOk =
      validateOwnedHandoffGate scSrc (decide (scSrc = .ok) && ownOk) := by
  cases rebuiltOk <;> cases indexMatches <;> cases sigsOk <;> cases ownOk <;> decide

/-- 5. 完整有限域定理：`validateOwnedHandoffGate` 绝不将既有 `mismatchedSource` 改写为其他结果。 -/
theorem handoffGate_preserves_sourceError (ownOk : Bool) :
    validateOwnedHandoffGate .mismatchedSource ownOk = .mismatchedSource := by
  cases ownOk <;> rfl

/-- 6. 完整有限域定理：交接门对 `ownershipOk = true` 幂等。 -/
theorem handoffGate_idempotent_with_true (srcGate : GateResult) :
    validateOwnedHandoffGate (validateOwnedHandoffGate srcGate true) true =
      validateOwnedHandoffGate srcGate true := by
  cases srcGate <;> rfl

end F6HandoffGate
