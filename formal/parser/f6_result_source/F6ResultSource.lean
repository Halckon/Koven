/-
  F6 第四十八片：`type_checking/result_source` 与 `declaration_frontier` 形式化模型。
  对应生产内核：`crates/lang-frontend/src/type_checking/result_source_kernel.rs`
-/

namespace F6ResultSource

inductive ParameterMode where
  | value
  | borrow
  | inout
  deriving DecidableEq, Repr

inductive CarrierParamModeKind where
  | defaultOrBorrow
  | ownOrInout
  deriving DecidableEq, Repr

inductive DeclarationFrontierRejection where
  | allowed
  | extensionReceiver
  | unauthorizedCarrierProducer
  deriving DecidableEq, Repr

def carrierReceiverAllowed : Option ParameterMode → Bool
  | some .borrow => true
  | _ => false

def carrierParamModeAllowed : CarrierParamModeKind → Bool
  | .defaultOrBorrow => true
  | .ownOrInout => false

def carrierShapeValid (isCarrier : Bool) (resultElem sourceElem : Option Nat) : Bool :=
  !isCarrier || (resultElem.isSome && decide (resultElem = sourceElem))

def classifyDeclarationFrontier
    (isFn hasExt isExplicitCarrier authorized : Bool) : DeclarationFrontierRejection :=
  if !isFn then .allowed
  else if hasExt then .extensionReceiver
  else if !authorized && isExplicitCarrier then .unauthorizedCarrierProducer
  else .allowed

/-- 1. 无界定理：对任意 `resultElem, sourceElem : Option Nat`，carrier 形态有效当且仅当非 carrier，或两者皆为 `some` 且相等。 -/
theorem carrierShapeValid_exact (isCarrier : Bool) (res src : Option Nat) :
    carrierShapeValid isCarrier res src = true ↔
      (isCarrier = false ∨ ∃ t, res = some t ∧ src = some t) := by
  cases isCarrier
  · simp [carrierShapeValid]
  · cases res <;> cases src <;> simp [carrierShapeValid]
    exact Iff.intro Eq.symm Eq.symm

/-- 2. 无界定理：对任意 `res, src : Option Nat`，`carrierShapeValid` 关于结果与来源对称。 -/
theorem carrierShapeValid_symmetric (isCarrier : Bool) (res src : Option Nat) :
    carrierShapeValid isCarrier res src = carrierShapeValid isCarrier src res := by
  cases isCarrier
  · simp [carrierShapeValid]
  · cases res with
    | none => cases src <;> simp [carrierShapeValid]
    | some a =>
      cases src with
      | none => simp [carrierShapeValid]
      | some b =>
        simp only [carrierShapeValid, Bool.not_true, Bool.false_or, Option.isSome_some, Bool.true_and]
        by_cases h : a = b
        · subst h; simp
        · have h' : b ≠ a := Ne.symm h
          simp [h, h']

/-- 3. 完整有限域定理：`carrierReceiverAllowed` 精确允许且仅允许 `some .borrow`。 -/
theorem carrierReceiverAllowed_exact (m : Option ParameterMode) :
    carrierReceiverAllowed m = true ↔ m = some .borrow := by
  cases m with
  | none => simp [carrierReceiverAllowed]
  | some p => cases p <;> simp [carrierReceiverAllowed]

/-- 4. 完整有限域定理：`carrierParamModeAllowed` 精确拒绝 `ownOrInout` 且允许 `defaultOrBorrow`。 -/
theorem carrierParamModeAllowed_exact (k : CarrierParamModeKind) :
    carrierParamModeAllowed k = true ↔ k = .defaultOrBorrow := by
  cases k <;> simp [carrierParamModeAllowed]

/-- 5. 完整有限域定理：声明前沿中扩展接收者拒绝严格优先于未授权 carrier，且非函数恒放行。 -/
theorem declarationFrontier_precedence
    (isFn hasExt isCarrier authorized : Bool) :
    (isFn = false → classifyDeclarationFrontier false hasExt isCarrier authorized = .allowed) ∧
    (isFn = true → hasExt = true →
      classifyDeclarationFrontier true true isCarrier authorized = .extensionReceiver) := by
  cases isFn <;> cases hasExt <;> cases isCarrier <;> cases authorized <;> decide

/-- 6. 完整有限域定理：授予 producer 权限对声明前沿分类单调（永不新增拒绝）。 -/
theorem declarationFrontier_authorization_monotone
    (isFn hasExt isCarrier : Bool) :
    classifyDeclarationFrontier isFn hasExt isCarrier false = .allowed →
    classifyDeclarationFrontier isFn hasExt isCarrier true = .allowed := by
  cases isFn <;> cases hasExt <;> cases isCarrier <;> decide

end F6ResultSource
