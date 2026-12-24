/-
  V2 Kernel Design-Time Proof — KB5: Existential Abstraction, Slot vs Payload & Opening
  =====================================================================================
  Models the core KB5 existential calculus from:
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2, KB5)
    - docs/proposals/loan-kernel-calculus.md (§10, §11, §78: X0, X1, X2, X4, K12)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb5ExistentialAbstraction

/-- Access flavor on a borrow of an existential `any I` (X0 / §78). -/
inductive AccessMode where
  | slotAccess
  | payloadAccess
  deriving DecidableEq, Repr

/-- Type representation in the existential kernel (concrete, existential, or opened skolem). -/
inductive Ty where
  | concrete (typeId : Nat)
  | anyIface (ifaceId : Nat)
  | openedSkolem (ifaceId : Nat) (siteId : Nat)
  deriving DecidableEq, Repr

/-- Runtime existential witness metadata preserved across `pack` (zero implicit allocation). -/
structure PackedExistential where
  ifaceId : Nat
  payloadTypeId : Nat
  capMask : Nat         -- capability bits preserved from concrete payload
  dropTableId : Nat     -- drop/witness table identity preserved from concrete payload
  allocatedBytes : Nat  -- must remain 0 for inline/representational pack
  deriving DecidableEq, Repr

/-- `pack` packages a concrete value implementing `ifaceId` with zero implicit allocation
    and exact preservation of its capability bits and drop-table identity. -/
def packValue (ifaceId payloadTypeId capMask dropTableId : Nat) : PackedExistential :=
  { ifaceId := ifaceId
  , payloadTypeId := payloadTypeId
  , capMask := capMask
  , dropTableId := dropTableId
  , allocatedBytes := 0
  }

/-- X1: Whole-value overwrite `*dst = rhs` is allowed iff `dst` has `slotAccess`
    and `rhsTy` matches `dstTy` exactly. -/
def allowOverwrite (dstMode : AccessMode) (dstTy rhsTy : Ty) : Bool :=
  (dstMode == .slotAccess) && (dstTy == rhsTy)

/-- X4: Type parameter binding when passing a borrow `(mode, ty)` to generic `inout T`
    at call site argument position `siteId`.
    - `slotAccess` monomorphizes `T` to `ty` (e.g. `any I`).
    - `payloadAccess` on `any I` opens `T` to a fresh `openedSkolem I siteId`. -/
def bindGenericInout (mode : AccessMode) (ty : Ty) (siteId : Nat) : Ty :=
  match mode, ty with
  | .payloadAccess, .anyIface ifaceId => .openedSkolem ifaceId siteId
  | _, t => t

/-- X2: Generic `swap<T>(inout a: T, inout b: T)` is accepted iff both arguments bind `T`
    to the exact same type at their respective argument sites `siteA ≠ siteB`. -/
def allowGenericSwap
    (modeA : AccessMode) (tyA : Ty) (siteA : Nat)
    (modeB : AccessMode) (tyB : Ty) (siteB : Nat) : Bool :=
  bindGenericInout modeA tyA siteA == bindGenericInout modeB tyB siteB

/-- Return access mode for `same<T>(inout x: T): inout T` preserves the input access mode (§78). -/
def sameReturnMode (inputMode : AccessMode) : AccessMode := inputMode

/-- K12 signature refinement between `inout` existential return annotations:
    `inout slot any I` refines `inout any I` (payload), and every mode refines itself. -/
def modeRefines (implMode sigMode : AccessMode) : Bool :=
  match implMode, sigMode with
  | .slotAccess, .payloadAccess => true
  | a, b => a == b

-- ============================================================================
-- Theorem 1: `pack` never allocates and preserves capability bits & drop table
-- ============================================================================

theorem pack_zero_alloc_and_preserves_metadata (ifaceId payloadTy capMask dropTbl : Nat) :
    let p := packValue ifaceId payloadTy capMask dropTbl
    p.allocatedBytes = 0 ∧ p.capMask = capMask ∧ p.dropTableId = dropTbl := by
  exact ⟨rfl, rfl, rfl⟩

-- ============================================================================
-- Theorem 2–3: X1 overwrite soundness
-- ============================================================================

theorem payloadAccess_forbids_overwrite (dstTy rhsTy : Ty) :
    allowOverwrite .payloadAccess dstTy rhsTy = false := by
  rfl

theorem slotAccess_allows_overwrite_iff_exact_ty (dstTy rhsTy : Ty) :
    allowOverwrite .slotAccess dstTy rhsTy = true ↔ dstTy = rhsTy := by
  simp [allowOverwrite]

-- ============================================================================
-- Theorem 4–6: X2 + X4 existential opening soundness for `swap<T>` and `overwrite<T>`
-- ============================================================================

/-- Opening two `payloadAccess` arguments at distinct sites (`siteA ≠ siteB`)
    ALWAYS rejects `swap<T>`, even when both have the same interface `I`. -/
theorem swap_rejects_two_payload_accesses (ifaceId siteA siteB : Nat) (hne : siteA ≠ siteB) :
    allowGenericSwap .payloadAccess (.anyIface ifaceId) siteA
                     .payloadAccess (.anyIface ifaceId) siteB = false := by
  unfold allowGenericSwap bindGenericInout
  have h : (Ty.openedSkolem ifaceId siteA == Ty.openedSkolem ifaceId siteB) = false := by
    apply beq_false_of_ne
    intro heq
    injection heq with _ hs
    exact hne hs
  exact h

/-- Two `slotAccess` arguments of the same `any I` monomorphize to `any I` and satisfy `swap<T>`. -/
theorem swap_accepts_two_slot_accesses (ifaceId siteA siteB : Nat) :
    allowGenericSwap .slotAccess (.anyIface ifaceId) siteA
                     .slotAccess (.anyIface ifaceId) siteB = true := by
  simp [allowGenericSwap, bindGenericInout]

/-- An opened `payloadAccess` can never match a concrete value or un-opened `any I`
    (closing the R2 `overwrite<T>(inout dst: T, own value: T)` soundness hole). -/
theorem opened_payload_never_matches_concrete_or_any (ifaceId siteId concreteId otherIface : Nat) :
    bindGenericInout .payloadAccess (.anyIface ifaceId) siteId ≠ .concrete concreteId ∧
    bindGenericInout .payloadAccess (.anyIface ifaceId) siteId ≠ .anyIface otherIface := by
  constructor <;> intro h <;> cases h

-- ============================================================================
-- Theorem 7–8: `same<T>` mode preservation & K12 slot-to-payload refinement
-- ============================================================================

theorem same_preserves_access_mode (m : AccessMode) :
    sameReturnMode m = m := rfl

theorem modeRefines_slot_to_payload_asymmetric :
    modeRefines .slotAccess .payloadAccess = true ∧
    modeRefines .payloadAccess .slotAccess = false := by
  exact ⟨rfl, rfl⟩

-- ============================================================================
-- Theorem 9–15: `modeRefines` partial order, `swap` symmetry & mixed-mode rejection
-- ============================================================================

theorem modeRefines_refl (m : AccessMode) : modeRefines m m = true := by
  cases m <;> rfl

theorem modeRefines_antisymm (a b : AccessMode)
    (hab : modeRefines a b = true) (hba : modeRefines b a = true) : a = b := by
  cases a <;> cases b <;> simp [modeRefines] at hab hba <;> rfl

theorem modeRefines_trans (a b c : AccessMode)
    (hab : modeRefines a b = true) (hbc : modeRefines b c = true) :
    modeRefines a c = true := by
  cases a <;> cases b <;> cases c <;> simp [modeRefines] at hab hbc ⊢

theorem allowGenericSwap_symm (mA : AccessMode) (tA : Ty) (sA : Nat)
    (mB : AccessMode) (tB : Ty) (sB : Nat) :
    allowGenericSwap mA tA sA mB tB sB = allowGenericSwap mB tB sB mA tA sA := by
  unfold allowGenericSwap
  cases h : (bindGenericInout mA tA sA == bindGenericInout mB tB sB)
  · have hne : bindGenericInout mA tA sA ≠ bindGenericInout mB tB sB := by
      intro heq; rw [heq] at h; simp at h
    exact (beq_false_of_ne (Ne.symm hne)).symm
  · have heq : bindGenericInout mA tA sA = bindGenericInout mB tB sB := beq_iff_eq.mp h
    rw [heq]; simp

theorem allowOverwrite_refl_slot (ty : Ty) :
    allowOverwrite .slotAccess ty ty = true := by
  simp [allowOverwrite]

theorem bindGenericInout_concrete_unchanged (mode : AccessMode) (id site : Nat) :
    bindGenericInout mode (.concrete id) site = .concrete id := by
  cases mode <;> rfl

theorem swap_rejects_slot_and_payload_same_iface (ifaceId siteA siteB : Nat) :
    allowGenericSwap .slotAccess (.anyIface ifaceId) siteA
                     .payloadAccess (.anyIface ifaceId) siteB = false := by
  rfl

-- ============================================================================
-- Theorem 16–21: `packValue` identity, `allowOverwrite` mismatch & `bindGenericInout` laws
-- ============================================================================

theorem packValue_iface_and_payload (ifaceId payloadTy capMask dropTbl : Nat) :
    (packValue ifaceId payloadTy capMask dropTbl).ifaceId = ifaceId ∧
    (packValue ifaceId payloadTy capMask dropTbl).payloadTypeId = payloadTy := by
  exact ⟨rfl, rfl⟩

theorem allowOverwrite_false_of_ne (dstMode : AccessMode) (dstTy rhsTy : Ty)
    (hne : dstTy ≠ rhsTy) :
    allowOverwrite dstMode dstTy rhsTy = false := by
  unfold allowOverwrite
  rw [beq_false_of_ne hne]
  simp

theorem bindGenericInout_slotAccess_unchanged (ty : Ty) (site : Nat) :
    bindGenericInout .slotAccess ty site = ty := by
  cases ty <;> rfl

theorem bindGenericInout_openedSkolem_unchanged (mode : AccessMode) (ifaceId s0 site : Nat) :
    bindGenericInout mode (.openedSkolem ifaceId s0) site = .openedSkolem ifaceId s0 := by
  cases mode <;> rfl

theorem allowGenericSwap_refl_concrete (mA mB : AccessMode) (id sA sB : Nat) :
    allowGenericSwap mA (.concrete id) sA mB (.concrete id) sB = true := by
  simp [allowGenericSwap, bindGenericInout_concrete_unchanged]

theorem allowGenericSwap_distinct_concrete_false (mA mB : AccessMode) (id1 id2 sA sB : Nat)
    (hne : id1 ≠ id2) :
    allowGenericSwap mA (.concrete id1) sA mB (.concrete id2) sB = false := by
  simp only [allowGenericSwap, bindGenericInout_concrete_unchanged]
  apply beq_false_of_ne
  intro h
  injection h with hid
  exact hne hid

end V2Kb5ExistentialAbstraction
