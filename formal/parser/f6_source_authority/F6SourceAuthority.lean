/-
  F6 第四十四片：`type_checking/source_authority`、`rc` 与 `string` 形式化模型。
  对应生产内核：`crates/lang-frontend/src/type_checking/source_authority_kernel.rs`
-/

namespace F6SourceAuthority

inductive CapabilityKind where
  | text
  | rangeExtension
  | range
  deriving DecidableEq, Repr

inductive ParameterMode where
  | value
  | borrow
  | inout
  deriving DecidableEq, Repr

inductive RcOperationKind where
  | share
  | value
  deriving DecidableEq, Repr

inductive StringOperationKind where
  | clone
  deriving DecidableEq, Repr

structure SourceGrantDecision where
  shouldInsert : Bool
  shouldAdvanceSnapshot : Bool
  deriving DecidableEq, Repr

structure AuthorityState where
  textSources : List Nat
  rangeExtensionSources : List Nat
  rangeSources : List Nat
  snapshot : Nat
  deriving DecidableEq, Repr

def decideSourceGrant (alreadyAuthorized : Bool) : SourceGrantDecision :=
  let isNew := !alreadyAuthorized
  { shouldInsert := isNew, shouldAdvanceSnapshot := isNew }

def isAuthorized (st : AuthorityState) (cap : CapabilityKind) (src : Nat) : Bool :=
  match cap with
  | .text => st.textSources.contains src
  | .rangeExtension => st.rangeExtensionSources.contains src
  | .range => st.rangeSources.contains src

def grantCapability (st : AuthorityState) (cap : CapabilityKind) (src : Nat) : AuthorityState :=
  let decision := decideSourceGrant (isAuthorized st cap src)
  if decision.shouldInsert then
    match cap with
    | .text => { st with textSources := src :: st.textSources, snapshot := st.snapshot + 1 }
    | .rangeExtension =>
      { st with rangeExtensionSources := src :: st.rangeExtensionSources, snapshot := st.snapshot + 1 }
    | .range => { st with rangeSources := src :: st.rangeSources, snapshot := st.snapshot + 1 }
  else
    st

def rcResultMode : RcOperationKind → ParameterMode
  | .share => .value
  | .value => .borrow

def stringReceiverMode : StringOperationKind → ParameterMode
  | .clone => .borrow

def stringResultMode : StringOperationKind → ParameterMode
  | .clone => .value

/-- 1. 无界定理：重复授予同一来源的同一能力严格幂等，列表与快照均不变。 -/
theorem grantCapability_idempotent (st : AuthorityState) (cap : CapabilityKind) (src : Nat) :
    grantCapability (grantCapability st cap src) cap src = grantCapability st cap src := by
  cases cap <;> simp [grantCapability, decideSourceGrant, isAuthorized] <;>
    split <;> simp_all [List.contains_cons]

/-- 2. 无界定理：向通道 `cap1` 授权绝不影响任意不同通道 `cap2 ≠ cap1` 对任意来源的查询结果。 -/
theorem grantCapability_orthogonal_channels
    (st : AuthorityState) (cap1 cap2 : CapabilityKind) (src query : Nat)
    (hne : cap1 ≠ cap2) :
    isAuthorized (grantCapability st cap1 src) cap2 query = isAuthorized st cap2 query := by
  cases cap1 <;> cases cap2
  · exact absurd rfl hne
  · simp [grantCapability, decideSourceGrant, isAuthorized]; split <;> rfl
  · simp [grantCapability, decideSourceGrant, isAuthorized]; split <;> rfl
  · simp [grantCapability, decideSourceGrant, isAuthorized]; split <;> rfl
  · exact absurd rfl hne
  · simp [grantCapability, decideSourceGrant, isAuthorized]; split <;> rfl
  · simp [grantCapability, decideSourceGrant, isAuthorized]; split <;> rfl
  · simp [grantCapability, decideSourceGrant, isAuthorized]; split <;> rfl
  · exact absurd rfl hne

/-- 3. 无界定理：快照版本严格 `+1` 当且仅当来源尚未持有该能力，否则保持原快照。 -/
theorem grantCapability_snapshot_advances_iff_new
    (st : AuthorityState) (cap : CapabilityKind) (src : Nat) :
    (grantCapability st cap src).snapshot =
      if isAuthorized st cap src then st.snapshot else st.snapshot + 1 := by
  cases cap <;> cases h : isAuthorized st _ src <;>
    simp [grantCapability, decideSourceGrant, isAuthorized] at h ⊢ <;>
    simp [h]

/-- 4. 完整有限域定理：`decideSourceGrant` 保证插入与快照推进严格同步。 -/
theorem decideSourceGrant_exact_lockstep (already : Bool) :
    (decideSourceGrant already).shouldInsert = !already ∧
    (decideSourceGrant already).shouldAdvanceSnapshot = (decideSourceGrant already).shouldInsert := by
  cases already <;> simp [decideSourceGrant]

/-- 5. 完整有限域定理：`rcResultMode` 精确映射 `Share → Value`、`Value → Borrow`，且永不产生 `Inout`。 -/
theorem rcResultMode_exact_and_never_inout (k : RcOperationKind) :
    (rcResultMode k = .value ↔ k = .share) ∧
    (rcResultMode k = .borrow ↔ k = .value) ∧
    rcResultMode k ≠ .inout := by
  cases k <;> simp [rcResultMode]

/-- 6. 完整有限域定理：`String::clone` 精确保持 `Borrow` receiver 与 `Value` result。 -/
theorem stringOperationModes_exact (k : StringOperationKind) :
    stringReceiverMode k = .borrow ∧
    stringResultMode k = .value ∧
    stringReceiverMode k ≠ stringResultMode k := by
  cases k <;> simp [stringReceiverMode, stringResultMode]

end F6SourceAuthority
