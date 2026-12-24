/-
  V2 Kernel Design-Time Proof — KB4 Generic Default Bounds & KB5 Mono/Open Existential Dispatch
  ==============================================================================================
  Models:
    1. KB4 type-parameter default capability bounds & opt-out (§13 K17, §19 CAP, §70 C7):
       - Unannotated `<T>` requires `Escapable ∧ Forgettable ∧ ImplicitDrop`.
       - Exclusive owners (e.g. `Box<T>`) may opt out of `Forgettable` and `ImplicitDrop` (`?`)
         and inherit their payload's obligations, whereas `Rc<T>` does NOT opt out (`wf` gate).
    2. KB5 existential generic dispatch (§78 Z40.lk):
       - Passing `any I` to generic `inout T` splits by access flavor:
         * `slotAccess` monomorphizes `T := any I` (allows `swap`/`overwrite`, rejects `<T: I>`).
         * `payloadAccess` implicitly opens `T := openedSkolem I site` (satisfies `<T: I>`,
           rejects `swap`/`overwrite`).

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb4Kb5GenericBoundsAndOpening

structure CapProfile where
  escapable : Bool
  forgettable : Bool
  implicitDrop : Bool
  transferable : Bool
  deriving DecidableEq, Repr

/-- Type parameter upper-bound configuration (defaults require `Escapable ∧ Forgettable ∧ ImplicitDrop`). -/
structure ParamBound where
  reqEscapable : Bool
  reqForgettable : Bool
  reqImplicitDrop : Bool
  reqTransferable : Bool
  deriving DecidableEq, Repr

def defaultParamBound : ParamBound :=
  { reqEscapable := true, reqForgettable := true, reqImplicitDrop := true, reqTransferable := false }

def boxOptOutBound : ParamBound :=
  { reqEscapable := true, reqForgettable := false, reqImplicitDrop := false, reqTransferable := false }

def viewParamBound : ParamBound :=
  { reqEscapable := false, reqForgettable := true, reqImplicitDrop := true, reqTransferable := false }

def satisfiesBound (p : CapProfile) (b : ParamBound) : Bool :=
  (!b.reqEscapable || p.escapable) &&
  (!b.reqForgettable || p.forgettable) &&
  (!b.reqImplicitDrop || p.implicitDrop) &&
  (!b.reqTransferable || p.transferable)

/-- Well-formedness of `Rc<T>` instantiation: `Rc` requires default `Forgettable ∧ ImplicitDrop`. -/
def rcWellFormed (payload : CapProfile) : Bool :=
  satisfiesBound payload defaultParamBound

/-- Well-formedness of `Box<T>` instantiation: `Box` opts out of `Forgettable`/`ImplicitDrop`. -/
def boxWellFormed (payload : CapProfile) : Bool :=
  satisfiesBound payload boxOptOutBound

inductive AccessMode where
  | slotAccess
  | payloadAccess
  deriving DecidableEq, Repr

inductive GenericDispatch where
  | monomorphized (ifaceId : Nat)
  | openedSkolem (ifaceId : Nat) (siteId : Nat)
  deriving DecidableEq, Repr

def dispatchExistential (mode : AccessMode) (ifaceId siteId : Nat) : GenericDispatch :=
  match mode with
  | .slotAccess => .monomorphized ifaceId
  | .payloadAccess => .openedSkolem ifaceId siteId

/-- An un-opened `any I` does NOT directly satisfy `<T: I>` (requires opening first),
    whereas an `openedSkolem I site` satisfies `<T: J>` iff `I == J` (§78). -/
def satisfiesIfaceBound (d : GenericDispatch) (reqIfaceId : Nat) : Bool :=
  match d with
  | .monomorphized _ => false
  | .openedSkolem ifaceId _ => ifaceId == reqIfaceId

/-- Only `monomorphized` (`slotAccess`) supports whole-slot `overwrite`/`swap` across calls. -/
def supportsWholeSlotOps : GenericDispatch → Bool
  | .monomorphized _ => true
  | .openedSkolem _ _ => false

-- ============================================================================
-- Theorem 1–4: KB4 Default Bounds & `Rc<T>` vs `Box<T>` Well-Formedness (C7)
-- ============================================================================

/-- Theorem 1 (K17): Any non-Escapable (`view`) type is rejected by unannotated `<T>`. -/
theorem view_rejected_by_default_bound (p : CapProfile) (h : p.escapable = false) :
    satisfiesBound p defaultParamBound = false := by
  cases p; simp_all [satisfiesBound, defaultParamBound]

/-- Theorem 2 (C7): `Ticket` (`implicitDrop = false`) and `Unforgettable` (`forgettable = false`)
    are rejected by `Rc<T>` (`rcWellFormed = false`) while accepted by `Box<T>` if escapable. -/
theorem rc_rejects_ticket_and_unforgettable_while_box_accepts (p : CapProfile)
    (hesc : p.escapable = true)
    (hnonstd : p.forgettable = false ∨ p.implicitDrop = false) :
    rcWellFormed p = false ∧ boxWellFormed p = true := by
  cases p with
  | mk e f i tr =>
    simp only at hesc hnonstd
    cases e <;> cases f <;> cases i <;> simp_all [rcWellFormed, boxWellFormed, satisfiesBound, defaultParamBound, boxOptOutBound]

/-- Theorem 3: `viewParamBound` (`<view T>`) accepts non-Escapable view payloads when
    `forgettable` and `implicitDrop` hold. -/
theorem view_bound_accepts_non_escapable_view (p : CapProfile)
    (hf : p.forgettable = true) (hi : p.implicitDrop = true) :
    satisfiesBound p viewParamBound = true := by
  cases p; simp_all [satisfiesBound, viewParamBound]

-- ============================================================================
-- Theorem 4–6: KB5 Mono vs Open Existential Dispatch Soundness (§78)
-- ============================================================================

/-- Theorem 4 (§78): `slotAccess` monomorphizes (supports `overwrite`/`swap`, fails `<T: I>`). -/
theorem slot_dispatch_monomorphizes (ifaceId siteId : Nat) :
    let d := dispatchExistential .slotAccess ifaceId siteId
    supportsWholeSlotOps d = true ∧ satisfiesIfaceBound d ifaceId = false := by
  exact ⟨rfl, rfl⟩

/-- Theorem 5 (§78): `payloadAccess` implicitly opens (satisfies `<T: I>`, forbids `overwrite`/`swap`). -/
theorem payload_dispatch_opens (ifaceId siteId : Nat) :
    let d := dispatchExistential .payloadAccess ifaceId siteId
    supportsWholeSlotOps d = false ∧ satisfiesIfaceBound d ifaceId = true := by
  simp [dispatchExistential, supportsWholeSlotOps, satisfiesIfaceBound]

/-- Theorem 6 (§78): Opened `any I` never satisfies an unrelated interface `<T: J>` (`I ≠ J`). -/
theorem opened_rejects_unrelated_iface (ifaceId otherId siteId : Nat) (hne : ifaceId ≠ otherId) :
    satisfiesIfaceBound (dispatchExistential .payloadAccess ifaceId siteId) otherId = false := by
  simp [dispatchExistential, satisfiesIfaceBound, beq_false_of_ne hne]

-- ============================================================================
-- Theorem 7–11: Bound inclusion, profile monotonicity & mono/open dichotomy
-- ============================================================================

theorem rcWellFormed_implies_boxWellFormed (p : CapProfile)
    (h : rcWellFormed p = true) : boxWellFormed p = true := by
  cases p with
  | mk e f i tr =>
    cases e <;> cases f <;> cases i <;>
      simp [rcWellFormed, boxWellFormed, satisfiesBound, defaultParamBound, boxOptOutBound] at h ⊢

theorem rcWellFormed_implies_view_bound (p : CapProfile)
    (h : rcWellFormed p = true) : satisfiesBound p viewParamBound = true := by
  cases p with
  | mk e f i tr =>
    cases e <;> cases f <;> cases i <;>
      simp [rcWellFormed, satisfiesBound, defaultParamBound, viewParamBound] at h ⊢

theorem satisfiesBound_mono_profile (p1 p2 : CapProfile) (b : ParamBound)
    (he : p1.escapable = true → p2.escapable = true)
    (hf : p1.forgettable = true → p2.forgettable = true)
    (hi : p1.implicitDrop = true → p2.implicitDrop = true)
    (ht : p1.transferable = true → p2.transferable = true)
    (hsat : satisfiesBound p1 b = true) :
    satisfiesBound p2 b = true := by
  cases p1; cases p2; cases b
  simp only [satisfiesBound, Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true'] at hsat ⊢
  refine ⟨⟨⟨?_, ?_⟩, ?_⟩, ?_⟩
  · cases hsat.1.1.1 with
    | inl h => exact Or.inl h
    | inr h => exact Or.inr (he h)
  · cases hsat.1.1.2 with
    | inl h => exact Or.inl h
    | inr h => exact Or.inr (hf h)
  · cases hsat.1.2 with
    | inl h => exact Or.inl h
    | inr h => exact Or.inr (hi h)
  · cases hsat.2 with
    | inl h => exact Or.inl h
    | inr h => exact Or.inr (ht h)

theorem dispatch_exclusive_slot_vs_iface (mode : AccessMode) (ifaceId siteId : Nat) :
    supportsWholeSlotOps (dispatchExistential mode ifaceId siteId) = true ↔
      satisfiesIfaceBound (dispatchExistential mode ifaceId siteId) ifaceId = false := by
  cases mode <;> simp [dispatchExistential, supportsWholeSlotOps, satisfiesIfaceBound]

theorem monomorphized_rejects_all_ifaces (i j : Nat) :
    satisfiesIfaceBound (.monomorphized i) j = false := rfl

-- ============================================================================
-- Theorem 12–17: Exact bound characterizations & Skolem self-satisfaction
-- ============================================================================

theorem boxWellFormed_iff_escapable (p : CapProfile) :
    boxWellFormed p = true ↔ p.escapable = true := by
  cases p with
  | mk e f i tr =>
    cases e <;> simp [boxWellFormed, satisfiesBound, boxOptOutBound]

theorem viewParamBound_iff (p : CapProfile) :
    satisfiesBound p viewParamBound = true ↔ p.forgettable = true ∧ p.implicitDrop = true := by
  cases p with
  | mk e f i tr =>
    cases f <;> cases i <;> simp [satisfiesBound, viewParamBound]

theorem defaultParamBound_iff (p : CapProfile) :
    satisfiesBound p defaultParamBound = true ↔
      p.escapable = true ∧ p.forgettable = true ∧ p.implicitDrop = true := by
  cases p with
  | mk e f i tr =>
    cases e <;> cases f <;> cases i <;> simp [satisfiesBound, defaultParamBound]

theorem rcWellFormed_iff (p : CapProfile) :
    rcWellFormed p = true ↔
      p.escapable = true ∧ p.forgettable = true ∧ p.implicitDrop = true := by
  exact defaultParamBound_iff p

theorem openedSkolem_satisfies_self (i s : Nat) :
    satisfiesIfaceBound (.openedSkolem i s) i = true := by
  simp [satisfiesIfaceBound]

theorem dispatchExistential_payload_supports_no_whole_slot (i s : Nat) :
    supportsWholeSlotOps (dispatchExistential .payloadAccess i s) = false := rfl

end V2Kb4Kb5GenericBoundsAndOpening
