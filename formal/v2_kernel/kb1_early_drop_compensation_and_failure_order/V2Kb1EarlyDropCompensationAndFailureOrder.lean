/-
  V2 Kernel Design-Time Proof — KB1 Early-Drop Compensation (K18) & Failure-Exit K22 Order
  ==========================================================================================
  Models:
    1. Branch move compensation for non-observable vs observable values (§20 K18-comp):
       - When a value is moved on ONLY the `then` branch:
         * If non-observable (`EarlyDrop`), `else` branch emits a compensating drop at branch end
           with ZERO runtime drop flag needed (`needsDropFlag = false`).
         * If observable (`deinit`), `else` does not drop early; exit emits a flagged drop
           (`needsDropFlag = true`).
         * Under BOTH policies, every concrete branch drops the owner exactly once if not moved.
    2. Failure-exit K22 ordering constraint (§24.3, §32):
       - If `holder` (with observable `deinit`) is declared BEFORE `source` (`holderDeclIdx < sourceDeclIdx`)
         and a failable call flows `source` into `holder`, LIFO failure cleanup drops `source`
         BEFORE `holder`, causing `holder`'s `deinit` to dangle (K22 rejection).
       - Declaring `source` before `holder` (`sourceDeclIdx < holderDeclIdx`) guarantees `holder`
         drops strictly before `source` on every failure exit (K22 safe).

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb1EarlyDropCompensationAndFailureOrder

/-- Strategy chosen at a single-branch move join (`then` moved, `else` kept). -/
structure BranchDropStrategy where
  dropAtElseEnd : Bool
  dropAtScopeExitIfFlag : Bool
  needsRuntimeFlag : Bool
  deriving DecidableEq, Repr

/-- K18 compensation planner (§20): non-observable uses zero-flag branch-end compensation;
    observable uses lexical scope-exit flagged drop. -/
def planSingleBranchMove (observable : Bool) : BranchDropStrategy :=
  if observable then
    { dropAtElseEnd := false, dropAtScopeExitIfFlag := true, needsRuntimeFlag := true }
  else
    { dropAtElseEnd := true, dropAtScopeExitIfFlag := false, needsRuntimeFlag := false }

/-- Concrete drop count executed on a branch (`movedOnBranch = true` for `then`, `false` for `else`). -/
def branchDrops (st : BranchDropStrategy) (movedOnBranch : Bool) : Nat :=
  let elseDrop := if !movedOnBranch && st.dropAtElseEnd then 1 else 0
  let exitDrop := if !movedOnBranch && st.dropAtScopeExitIfFlag then 1 else 0
  elseDrop + exitDrop

/-- Failure-exit K22 safety for a `deinit` holder borrowing `source`:
    LIFO cleanup drops `holder` before `source` iff `sourceDeclIdx < holderDeclIdx`. -/
def failureOrderSafe (sourceDeclIdx holderDeclIdx : Nat) : Bool :=
  sourceDeclIdx < holderDeclIdx

/-- K22 call-site check when a failable call flows `source` into `holder`:
    even if a later `release(move holder)` exists on the normal path, the call itself
    may fail right after writing, so `failureOrderSafe` MUST hold at the call site (§32). -/
def k22CallSiteSafe (holderObservable : Bool) (sourceDeclIdx holderDeclIdx : Nat) : Bool :=
  !holderObservable || failureOrderSafe sourceDeclIdx holderDeclIdx

-- ============================================================================
-- Theorem 1–3: K18 branch compensation equivalence & zero-flag property
-- ============================================================================

/-- Theorem 1 (§20): Under `planSingleBranchMove`, EVERY concrete path (whether `movedOnBranch`
    is true or false) executes the exact same number of drops (0 if moved, 1 if kept),
    regardless of `observable`. -/
theorem singleBranchMove_drop_count_invariant (observable movedOnBranch : Bool) :
    branchDrops (planSingleBranchMove observable) movedOnBranch = (if movedOnBranch then 0 else 1) := by
  cases observable <;> cases movedOnBranch <;> rfl

/-- Theorem 2 (§20): Only observable values require a runtime drop flag under K18 compensation. -/
theorem runtime_flag_iff_observable (observable : Bool) :
    (planSingleBranchMove observable).needsRuntimeFlag = observable := by
  cases observable <;> rfl

/-- Theorem 3 (§20): Non-observable values never leave a pending scope-exit drop after
    branch-end compensation. -/
theorem non_observable_zero_exit_flag :
    (planSingleBranchMove false).dropAtElseEnd = true ∧
    (planSingleBranchMove false).dropAtScopeExitIfFlag = false := by
  exact ⟨rfl, rfl⟩

-- ============================================================================
-- Theorem 4–6: K22 failure-exit ordering & "put first, release later" impossibility
-- ============================================================================

/-- Theorem 4 (§24.3): If an observable `holder` is declared before `source`, ANY failable
    call flowing `source` into `holder` fails K22 at the call site itself. -/
theorem k22_rejects_holder_before_source (sourceDeclIdx holderDeclIdx : Nat)
    (h : holderDeclIdx < sourceDeclIdx) :
    k22CallSiteSafe true sourceDeclIdx holderDeclIdx = false := by
  unfold k22CallSiteSafe failureOrderSafe
  have hnot : ¬(sourceDeclIdx < holderDeclIdx) := by omega
  simp [hnot]

/-- Theorem 5 (§24.3): Declaring `source` before `holder` satisfies K22 at every failable call. -/
theorem k22_accepts_source_before_holder (obs : Bool) (sourceDeclIdx holderDeclIdx : Nat)
    (h : sourceDeclIdx < holderDeclIdx) :
    k22CallSiteSafe obs sourceDeclIdx holderDeclIdx = true := by
  cases obs <;> simp [k22CallSiteSafe, failureOrderSafe, h]

/-- Theorem 6 (§24.3): Non-observable holders never trigger K22 regardless of declaration order. -/
theorem k22_non_observable_always_safe (sourceDeclIdx holderDeclIdx : Nat) :
    k22CallSiteSafe false sourceDeclIdx holderDeclIdx = true := rfl

-- ============================================================================
-- Theorem 7–12: Strict-order laws for K22 failure order & branch drop totals
-- ============================================================================

theorem failureOrderSafe_irrefl (i : Nat) :
    failureOrderSafe i i = false := by
  simp [failureOrderSafe]

theorem failureOrderSafe_asymm (i j : Nat) (h : failureOrderSafe i j = true) :
    failureOrderSafe j i = false := by
  simp [failureOrderSafe] at h ⊢
  omega

theorem failureOrderSafe_trans (i j k : Nat)
    (hij : failureOrderSafe i j = true) (hjk : failureOrderSafe j k = true) :
    failureOrderSafe i k = true := by
  simp [failureOrderSafe] at hij hjk ⊢
  omega

theorem k22_rejects_same_decl_idx (i : Nat) :
    k22CallSiteSafe true i i = false := by
  simp [k22CallSiteSafe, failureOrderSafe]

theorem singleBranchMove_total_drops_across_branches (observable : Bool) :
    branchDrops (planSingleBranchMove observable) true +
      branchDrops (planSingleBranchMove observable) false = 1 := by
  cases observable <;> rfl

theorem observable_defers_drop_to_scope_exit :
    (planSingleBranchMove true).dropAtElseEnd = false ∧
    (planSingleBranchMove true).dropAtScopeExitIfFlag = true :=
  ⟨rfl, rfl⟩

-- ============================================================================
-- Theorem 13–18: Exact `k22CallSiteSafe` characterization & branch-drop bounds
-- ============================================================================

theorem k22CallSiteSafe_iff (obs : Bool) (src holder : Nat) :
    k22CallSiteSafe obs src holder = true ↔ obs = false ∨ src < holder := by
  cases obs <;> simp [k22CallSiteSafe, failureOrderSafe]

theorem k22CallSiteSafe_false_iff (obs : Bool) (src holder : Nat) :
    k22CallSiteSafe obs src holder = false ↔ obs = true ∧ holder ≤ src := by
  cases obs <;> simp [k22CallSiteSafe, failureOrderSafe] <;> omega

theorem branchDrops_moved_always_zero (obs : Bool) :
    branchDrops (planSingleBranchMove obs) true = 0 := by
  cases obs <;> rfl

theorem branchDrops_kept_always_one (obs : Bool) :
    branchDrops (planSingleBranchMove obs) false = 1 := by
  cases obs <;> rfl

theorem branchDrops_le_one (obs moved : Bool) :
    branchDrops (planSingleBranchMove obs) moved ≤ 1 := by
  cases obs <;> cases moved <;> decide

theorem failureOrderSafe_iff_lt (src holder : Nat) :
    failureOrderSafe src holder = true ↔ src < holder := by
  simp [failureOrderSafe]

end V2Kb1EarlyDropCompensationAndFailureOrder
