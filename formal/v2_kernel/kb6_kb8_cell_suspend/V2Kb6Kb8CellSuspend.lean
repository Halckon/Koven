/-
  V2 Kernel Design-Time Proof — KB6 Interior Mutability & KB8 Suspend Frame Conservation
  ======================================================================================
  Models KB6 (`cell` / K19) and KB8 (`suspend` / `parallel suspend` / `deinit` S0, S2, S5, S6, S7, K12) from:
    - docs/proposals/loan-kernel-calculus.md (§15, §17, §21, §62, §76)
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb6Kb8CellSuspend

inductive FuncKind where
  | sync
  | suspend
  | parallelSuspend
  | deinitBody
  deriving DecidableEq, Repr

/-- S0: Can a suspension point (`suspend`, `yield`, `await`, or `suspend` call) appear in `fk`? -/
def allowSuspendOp : FuncKind → Bool
  | .suspend => true
  | .parallelSuspend => true
  | .sync => false
  | .deinitBody => false

/-- K12 suspend refinement: a function with `implSusp` satisfies a signature expecting `sigSusp`
    iff `implSusp → sigSusp` (sync refines suspend, suspend does NOT refine sync). -/
def suspendRefines (implSusp sigSusp : Bool) : Bool :=
  !implSusp || sigSusp

/-- A local binding's frame retention metadata at a suspension point (§21 S2/S5/S6 + §76). -/
structure FrameBinding where
  owned : Bool
  usedLater : Bool
  hasActiveLoan : Bool
  observableDeinit : Bool -- ¬EarlyDrop (includes deinit views, §76)
  addressTaken : Bool     -- D10 raw pointer barrier (§21.3)
  transferable : Bool     -- Transferable (or Shareable for shared borrows)
  deriving DecidableEq, Repr

/-- S6: Mandatory pre-suspend drop applies to owned, unused, unborrowed, non-observable,
    non-address-taken values. -/
def mustDropBeforeSuspend (b : FrameBinding) : Bool :=
  b.owned && !b.usedLater && !b.hasActiveLoan && !b.observableDeinit && !b.addressTaken

/-- S2 (extended): A binding remains live in the suspend frame iff it is still used later,
    OR pinned by an active loan, OR owned and not dropped before suspend (observable or address-taken). -/
def retainedInFrame (b : FrameBinding) : Bool :=
  b.usedLater || b.hasActiveLoan || (b.owned && !mustDropBeforeSuspend b)

/-- S5: In a `parallel suspend` function, EVERY binding retained in the frame must be transferable. -/
def parallelSuspendOk (frame : List FrameBinding) : Bool :=
  frame.all (fun b => !retainedInFrame b || b.transferable)

/-- S7: Frame destruction cleanup list at a suspension point contains every owned binding
    still retained in the frame. -/
def suspendCleanupCount (frame : List FrameBinding) : Nat :=
  (frame.filter (fun b => b.owned && retainedInFrame b)).length

/-- K19: `flows o into x` where `x` is a `borrow` parameter is valid iff `x` has interior mutability (`cell`). -/
def allowBorrowFlowTarget (isBorrowParam isCellType : Bool) : Bool :=
  !isBorrowParam || isCellType

-- ============================================================================
-- Theorem 1–2: S0 deinit/sync suspension prohibition & K12 asymmetric refinement
-- ============================================================================

theorem deinit_and_sync_forbid_suspend :
    allowSuspendOp .deinitBody = false ∧ allowSuspendOp .sync = false := by
  exact ⟨rfl, rfl⟩

theorem suspendRefines_asymmetric :
    suspendRefines false true = true ∧ suspendRefines true false = false := by
  exact ⟨rfl, rfl⟩

-- ============================================================================
-- Theorem 3–4: S6 pre-suspend drop & S2 retention partition
-- ============================================================================

/-- Any binding satisfying S6 is dropped before suspend and is NOT retained in the frame. -/
theorem s6_dropped_not_retained (b : FrameBinding) (h : mustDropBeforeSuspend b = true) :
    retainedInFrame b = false := by
  cases b with
  | mk own used loan obs addr tr =>
    cases own <;> cases used <;> cases loan <;> cases obs <;> cases addr <;> cases tr <;>
      simp [mustDropBeforeSuspend, retainedInFrame] at h ⊢

/-- Any owned binding with `observableDeinit = true` (including `deinit` views, §76)
    or `addressTaken = true` (D10) is NEVER dropped by S6 and IS retained in the frame. -/
theorem observable_or_addressTaken_retained (b : FrameBinding)
    (hown : b.owned = true)
    (hkeep : b.observableDeinit = true ∨ b.addressTaken = true) :
    mustDropBeforeSuspend b = false ∧ retainedInFrame b = true := by
  cases b with
  | mk own used loan obs addr tr =>
    cases own <;> cases used <;> cases loan <;> cases obs <;> cases addr <;> cases tr <;>
      simp_all [mustDropBeforeSuspend, retainedInFrame]

-- ============================================================================
-- Theorem 5–6: S5 parallel suspend soundness (arbitrary frame size)
-- ============================================================================

/-- If `parallelSuspendOk frame = true`, then NO non-transferable binding (whether used later,
    loan target, or observable `deinit` view) is retained in the frame. -/
theorem s5_no_nontransferable_retained (frame : List FrameBinding) (b : FrameBinding)
    (hok : parallelSuspendOk frame = true) (hmem : b ∈ frame) (hret : retainedInFrame b = true) :
    b.transferable = true := by
  unfold parallelSuspendOk at hok
  rw [List.all_eq_true] at hok
  have hb := hok b hmem
  simp [hret] at hb
  exact hb

/-- If a binding is dropped by S6 before suspend, it cannot trigger an S5 parallel rejection
    even if it is non-transferable (e.g. a `local` non-observable value used only before suspend). -/
theorem s6_exempts_dead_local_from_s5 (b : FrameBinding) (h : mustDropBeforeSuspend b = true) :
    (!retainedInFrame b || b.transferable) = true := by
  rw [s6_dropped_not_retained b h]
  rfl

-- ============================================================================
-- Theorem 7–8: S7 cleanup bound & K19 interior-mutability flow gate
-- ============================================================================

/-- Every owned binding retained in the frame is accounted for in `suspendCleanupCount`
    (no owned frame slot can be skipped during frame destruction). -/
theorem s7_cleanup_accounts_for_owned_retained (b : FrameBinding) (rest : List FrameBinding)
    (hown : b.owned = true) (hret : retainedInFrame b = true) :
    suspendCleanupCount (b :: rest) = suspendCleanupCount rest + 1 := by
  simp [suspendCleanupCount, hown, hret]

theorem k19_borrow_flow_iff_cell (isCell : Bool) :
    allowBorrowFlowTarget true isCell = isCell := by
  cases isCell <;> rfl

-- ============================================================================
-- Theorem 9–16: `suspendRefines` partial order, frame append, cleanup bound & S2
-- ============================================================================

theorem suspendRefines_refl (b : Bool) : suspendRefines b b = true := by
  cases b <;> rfl

theorem suspendRefines_antisymm (a b : Bool)
    (hab : suspendRefines a b = true) (hba : suspendRefines b a = true) : a = b := by
  cases a <;> cases b <;> simp [suspendRefines] at hab hba <;> rfl

theorem suspendRefines_trans (a b c : Bool)
    (hab : suspendRefines a b = true) (hbc : suspendRefines b c = true) :
    suspendRefines a c = true := by
  cases a <;> cases b <;> cases c <;> simp [suspendRefines] at hab hbc ⊢

theorem parallelSuspendOk_nil : parallelSuspendOk [] = true := rfl

theorem parallelSuspendOk_append (f1 f2 : List FrameBinding) :
    parallelSuspendOk (f1 ++ f2) = (parallelSuspendOk f1 && parallelSuspendOk f2) := by
  simp [parallelSuspendOk, List.all_append]

theorem suspendCleanupCount_le_length (frame : List FrameBinding) :
    suspendCleanupCount frame ≤ frame.length := by
  unfold suspendCleanupCount
  exact List.length_filter_le _ _

theorem s2_usedLater_or_loan_retained (b : FrameBinding)
    (h : b.usedLater = true ∨ b.hasActiveLoan = true) :
    retainedInFrame b = true := by
  cases b with
  | mk own used loan obs addr tr =>
    cases used <;> cases loan <;> simp_all [retainedInFrame]

theorem k19_non_borrow_always_allowed (isCell : Bool) :
    allowBorrowFlowTarget false isCell = true := rfl

-- ============================================================================
-- Theorem 17–22: Exact S0/S6/K19 laws & suspend frame cleanup append
-- ============================================================================

theorem allowSuspendOp_iff (fk : FuncKind) :
    allowSuspendOp fk = true ↔ fk = .suspend ∨ fk = .parallelSuspend := by
  cases fk <;> simp [allowSuspendOp]

theorem mustDropBeforeSuspend_requires_owned (b : FrameBinding) (h : b.owned = false) :
    mustDropBeforeSuspend b = false := by
  cases b; simp_all [mustDropBeforeSuspend]

theorem retainedInFrame_false_of_not_owned_unused_unloaned (b : FrameBinding)
    (hown : b.owned = false) (hused : b.usedLater = false) (hloan : b.hasActiveLoan = false) :
    retainedInFrame b = false := by
  cases b; simp_all [retainedInFrame]

theorem suspendCleanupCount_nil : suspendCleanupCount [] = 0 := rfl

theorem suspendCleanupCount_append (f1 f2 : List FrameBinding) :
    suspendCleanupCount (f1 ++ f2) = suspendCleanupCount f1 + suspendCleanupCount f2 := by
  simp [suspendCleanupCount, List.filter_append, List.length_append]

theorem parallelSuspendOk_cons (b : FrameBinding) (rest : List FrameBinding) :
    parallelSuspendOk (b :: rest) =
      ((!retainedInFrame b || b.transferable) && parallelSuspendOk rest) := rfl

end V2Kb6Kb8CellSuspend
