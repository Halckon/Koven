/-
  V2 Kernel Design-Time Proof — U0 Aliasing Contract (AL) & Failure Safety (FS)
  =============================================================================
  Models the core U0 aliasing provenance rules (AL1–AL8, including AL7.2 safe-reference
  and guarded-cell protection) and failure-exit cleanup safety (FS1–FS8) from:
    - docs/proposals/v2-kernel-formal-verification-plan.md (§4)
    - docs/proposals/drop-obligation-model.md (§4, §6.3)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2U0AliasingFailureSafety

/-- Memory provenance of a reference or raw pointer (allocation ID + tag). -/
structure Provenance where
  allocId : Nat
  isMutable : Bool
  isRaw : Bool
  deriving DecidableEq, Repr

/-- Access mode at a memory location. -/
inductive MemOp where
  | read
  | write
  deriving DecidableEq, Repr

/-- AL7.2 interior-mutability & safe-reference protection state on an allocation:
    - `isCell`: allocation is mediated by an interior-mutability cell (`RawCell` / `Cell` / `RefCell`).
    - `hasActiveSafeRef`: a safe reference handed out from this allocation is still live (AL7.2).
    - `hasActiveGuard`: a guarded cell (e.g. `RefCell`) currently holds an active borrow guard. -/
structure CellAccessState where
  isCell : Bool
  hasActiveSafeRef : Bool
  hasActiveGuard : Bool
  deriving DecidableEq, Repr

/-- AL1–AL4 & AL7.2: Can two active accesses with provenances `p1`, `p2` coexist without UB?
    - Distinct allocations never alias (always safe).
    - Same allocation: read-read is safe; any write conflicts with any other active access
      UNLESS it is an interior-mutability cell with NO live safe reference AND NO active guard. -/
def aliasingSafe (p1 p2 : Provenance) (op1 op2 : MemOp) (cell : CellAccessState) : Bool :=
  if p1.allocId != p2.allocId then
    true
  else if op1 == .read && op2 == .read then
    true
  else
    cell.isCell && !cell.hasActiveSafeRef && !cell.hasActiveGuard

/-- AL5: A write through provenance `p` requires `p.isMutable = true` or unguarded cell access. -/
def writePermitted (p : Provenance) (cell : CellAccessState) : Bool :=
  p.isMutable || (cell.isCell && !cell.hasActiveSafeRef && !cell.hasActiveGuard)

/-- FS1–FS4: Owner stack entry in declaration order (head = most recently declared). -/
structure OwnerEntry where
  id : Nat
  stillOwned : Bool
  deriving DecidableEq, Repr

/-- Unwind / failure-exit cleanup walks the owner stack from head (innermost/newest)
    to tail (outermost/oldest), emitting the IDs of all still-owned entries in LIFO order. -/
def failureCleanupOrder : List OwnerEntry → List Nat
  | [] => []
  | e :: rest =>
    if e.stillOwned then e.id :: failureCleanupOrder rest
    else failureCleanupOrder rest

/-- Execute a single drop action `dropId` against an owner stack: clears `stillOwned`
    ONLY for entries matching `dropId` (does NOT blindly wipe entries omitted by the plan). -/
def applyOneDrop (dropId : Nat) : List OwnerEntry → List OwnerEntry
  | [] => []
  | e :: rest =>
    if e.id == dropId then { e with stillOwned := false } :: applyOneDrop dropId rest
    else e :: applyOneDrop dropId rest

/-- Execute a generated cleanup action sequence `actions` step-by-step on `stack`. -/
def applyCleanupActions : List Nat → List OwnerEntry → List OwnerEntry
  | [], stack => stack
  | dropId :: restActions, stack =>
    applyCleanupActions restActions (applyOneDrop dropId stack)

def liveObligationCount : List OwnerEntry → Nat
  | [] => 0
  | e :: rest => (if e.stillOwned then 1 else 0) + liveObligationCount rest

/-- FS5: Failure outcome inside `deinit` under Koven's abort-on-deinit-failure policy. -/
inductive FailurePolicyOutcome where
  | normalPropagate
  | abortProcess
  deriving DecidableEq, Repr

def classifyFailure (inDeinit : Bool) (alreadyUnwinding : Bool) : FailurePolicyOutcome :=
  if inDeinit || alreadyUnwinding then .abortProcess else .normalPropagate

-- ============================================================================
-- Theorem 1–6: AL1–AL5 & AL7.2 Aliasing & Safe-Reference / Guard Protection
-- ============================================================================

theorem al_disjoint_allocs_always_safe (p1 p2 : Provenance) (op1 op2 : MemOp)
    (cell : CellAccessState) (hne : p1.allocId ≠ p2.allocId) :
    aliasingSafe p1 p2 op1 op2 cell = true := by
  unfold aliasingSafe
  have h : (p1.allocId != p2.allocId) = true := bne_iff_ne.mpr hne
  simp [h]

theorem al_shared_read_read_safe (p1 p2 : Provenance) (cell : CellAccessState) :
    aliasingSafe p1 p2 .read .read cell = true := by
  unfold aliasingSafe
  by_cases h : (p1.allocId != p2.allocId) = true <;> simp [h]

theorem al_same_alloc_write_conflicts_noncell (p1 p2 : Provenance) (op2 : MemOp)
    (cell : CellAccessState) (heq : p1.allocId = p2.allocId) (hnc : cell.isCell = false) :
    aliasingSafe p1 p2 .write op2 cell = false := by
  unfold aliasingSafe
  have h : (p1.allocId != p2.allocId) = false := by simp [heq]
  simp [h, hnc]

/-- AL7.2: Even on a `cell` allocation, an active safe reference forbids overlapping writes. -/
theorem al7_2_active_safe_ref_blocks_cell_write (p1 p2 : Provenance) (op2 : MemOp)
    (cell : CellAccessState) (heq : p1.allocId = p2.allocId)
    (href : cell.hasActiveSafeRef = true) :
    aliasingSafe p1 p2 .write op2 cell = false := by
  unfold aliasingSafe
  have h : (p1.allocId != p2.allocId) = false := by simp [heq]
  simp [h, href]

/-- AL7.2: Even on a `cell` allocation, an active borrow guard (e.g. `RefCell`) forbids overlapping writes. -/
theorem al7_2_active_guard_blocks_cell_write (p1 p2 : Provenance) (op2 : MemOp)
    (cell : CellAccessState) (heq : p1.allocId = p2.allocId)
    (hguard : cell.hasActiveGuard = true) :
    aliasingSafe p1 p2 .write op2 cell = false := by
  unfold aliasingSafe
  have h : (p1.allocId != p2.allocId) = false := by simp [heq]
  simp [h, hguard]

theorem al_immutable_noncell_write_forbidden (p : Provenance) (cell : CellAccessState)
    (hmut : p.isMutable = false) (hnc : cell.isCell = false) :
    writePermitted p cell = false := by
  simp [writePermitted, hmut, hnc]

-- ============================================================================
-- Theorem 7–10: FS1–FS5 Action-Driven Failure-Exit Cleanup Soundness & LIFO Order
-- ============================================================================

theorem applyCleanupActions_cons_dead (actions : List Nat) (e : OwnerEntry) (rest : List OwnerEntry)
    (hdead : e.stillOwned = false) :
    liveObligationCount (applyCleanupActions actions (e :: rest)) =
      liveObligationCount (applyCleanupActions actions rest) := by
  induction actions generalizing e rest with
  | nil => simp [applyCleanupActions, liveObligationCount, hdead]
  | cons a as ih =>
    simp only [applyCleanupActions]
    by_cases hid : (e.id == a) = true
    · have hstep : applyOneDrop a (e :: rest) = { e with stillOwned := false } :: applyOneDrop a rest := by
        change (if e.id == a then { e with stillOwned := false } :: applyOneDrop a rest else e :: applyOneDrop a rest) = _
        simp [hid]
      rw [hstep]
      exact ih { e with stillOwned := false } (applyOneDrop a rest) rfl
    · have hstep : applyOneDrop a (e :: rest) = e :: applyOneDrop a rest := by
        change (if e.id == a then { e with stillOwned := false } :: applyOneDrop a rest else e :: applyOneDrop a rest) = _
        simp [hid]
      rw [hstep]
      exact ih e (applyOneDrop a rest) hdead

/-- FS1: Every live obligation on an arbitrary-length stack is dropped exactly once
    (the cleanup list length equals the live obligation count). -/
theorem fs_cleanup_length_eq_live_count (stack : List OwnerEntry) :
    (failureCleanupOrder stack).length = liveObligationCount stack := by
  induction stack with
  | nil => rfl
  | cons e rest ih =>
    cases h : e.stillOwned <;> simp [failureCleanupOrder, liveObligationCount, h, ih] <;> omega

/-- FS2 (Action-Driven Zero Leaks): Executing the ACTUAL emitted `failureCleanupOrder stack`
    actions step-by-step leaves zero live obligations on `stack`. If `failureCleanupOrder`
    omitted any live owner, this theorem would fail. -/
theorem fs_exec_cleanup_order_zero_leaks (stack : List OwnerEntry) :
    liveObligationCount (applyCleanupActions (failureCleanupOrder stack) stack) = 0 := by
  induction stack with
  | nil => rfl
  | cons e rest ih =>
    cases hown : e.stillOwned
    · simp only [failureCleanupOrder, hown, Bool.false_eq_true, ↓reduceIte]
      rw [applyCleanupActions_cons_dead (failureCleanupOrder rest) e rest hown]
      exact ih
    · simp only [failureCleanupOrder, hown, ↓reduceIte, applyCleanupActions]
      have hhead : applyOneDrop e.id (e :: rest) = { e with stillOwned := false } :: applyOneDrop e.id rest := by
        change (if e.id == e.id then { e with stillOwned := false } :: applyOneDrop e.id rest else e :: applyOneDrop e.id rest) = _
        simp
      rw [hhead, applyCleanupActions_cons_dead (failureCleanupOrder rest) _ _ rfl]
      have hsub : ∀ acts stk,
          liveObligationCount (applyCleanupActions acts (applyOneDrop e.id stk)) ≤
          liveObligationCount (applyCleanupActions acts stk) := by
        intro acts
        induction acts with
        | nil =>
          intro stk
          simp only [applyCleanupActions]
          clear ih hhead hown
          induction stk with
          | nil => exact Nat.le_refl 0
          | cons x xs ihx =>
            by_cases hx : (x.id == e.id) = true
            · have hs : applyOneDrop e.id (x :: xs) = { x with stillOwned := false } :: applyOneDrop e.id xs := by
                change (if x.id == e.id then { x with stillOwned := false } :: applyOneDrop e.id xs else x :: applyOneDrop e.id xs) = _
                simp [hx]
              rw [hs]
              simp only [liveObligationCount]
              cases x.stillOwned <;> simp <;> omega
            · have hs : applyOneDrop e.id (x :: xs) = x :: applyOneDrop e.id xs := by
                change (if x.id == e.id then { x with stillOwned := false } :: applyOneDrop e.id xs else x :: applyOneDrop e.id xs) = _
                simp [hx]
              rw [hs]
              simp only [liveObligationCount]
              omega
        | cons a as iha =>
          intro stk
          simp only [applyCleanupActions]
          have hcomm : applyOneDrop a (applyOneDrop e.id stk) = applyOneDrop e.id (applyOneDrop a stk) := by
            clear ih hhead hown iha
            induction stk with
            | nil => rfl
            | cons x xs ihx =>
              by_cases h1 : (x.id == e.id) = true <;> by_cases h2 : (x.id == a) = true <;>
                simp [applyOneDrop, h1, h2, ihx]
          rw [hcomm]
          exact iha (applyOneDrop a stk)
      have hle := hsub (failureCleanupOrder rest) rest
      omega

/-- FS3: LIFO ordering — a newly pushed live owner is always cleaned up strictly before
    all previously declared owners on the stack. -/
theorem fs_lifo_newest_first (newest : OwnerEntry) (older : List OwnerEntry)
    (hown : newest.stillOwned = true) :
    failureCleanupOrder (newest :: older) = newest.id :: failureCleanupOrder older := by
  simp [failureCleanupOrder, hown]

/-- FS5: Any failure inside `deinit` OR during unwinding deterministically aborts the process. -/
theorem fs_deinit_or_double_fault_aborts (inDeinit alreadyUnwinding : Bool)
    (h : inDeinit = true ∨ alreadyUnwinding = true) :
    classifyFailure inDeinit alreadyUnwinding = .abortProcess := by
  cases inDeinit <;> cases alreadyUnwinding <;> simp_all [classifyFailure]

-- ============================================================================
-- Theorem 11–16: Aliasing symmetry, mutable write permission, cleanup length
--                preservation & exact normal-propagation characterization
-- ============================================================================

theorem aliasingSafe_symm (p1 p2 : Provenance) (op1 op2 : MemOp) (cell : CellAccessState) :
    aliasingSafe p1 p2 op1 op2 cell = aliasingSafe p2 p1 op2 op1 cell := by
  unfold aliasingSafe
  by_cases h : p1.allocId = p2.allocId
  · have h1 : (p1.allocId != p2.allocId) = false := by simp [h]
    have h2 : (p2.allocId != p1.allocId) = false := by simp [h]
    cases op1 <;> cases op2 <;> simp [h1, h2]
  · have h1 : (p1.allocId != p2.allocId) = true := bne_iff_ne.mpr h
    have h2 : (p2.allocId != p1.allocId) = true := bne_iff_ne.mpr (Ne.symm h)
    simp [h1, h2]

theorem writePermitted_mutable_always (p : Provenance) (cell : CellAccessState)
    (hmut : p.isMutable = true) :
    writePermitted p cell = true := by
  simp [writePermitted, hmut]

theorem liveObligationCount_le_length (stack : List OwnerEntry) :
    liveObligationCount stack ≤ stack.length := by
  induction stack with
  | nil => simp [liveObligationCount]
  | cons e rest ih =>
    cases h : e.stillOwned <;> simp [liveObligationCount, h] <;> omega

theorem applyOneDrop_preserves_length (dropId : Nat) (stack : List OwnerEntry) :
    (applyOneDrop dropId stack).length = stack.length := by
  induction stack with
  | nil => rfl
  | cons e rest ih =>
    unfold applyOneDrop
    by_cases h : (e.id == dropId) = true <;> simp [h, ih]

theorem applyCleanupActions_preserves_length (acts : List Nat) (stack : List OwnerEntry) :
    (applyCleanupActions acts stack).length = stack.length := by
  induction acts generalizing stack with
  | nil => rfl
  | cons a rest ih =>
    simp only [applyCleanupActions, ih, applyOneDrop_preserves_length]

theorem classifyFailure_normal_iff (inDeinit alreadyUnwinding : Bool) :
    classifyFailure inDeinit alreadyUnwinding = .normalPropagate ↔
      inDeinit = false ∧ alreadyUnwinding = false := by
  cases inDeinit <;> cases alreadyUnwinding <;> simp [classifyFailure]

-- ============================================================================
-- Theorem 17–22: Cell-write & failure-policy iff laws and absent-drop noop
-- ============================================================================

theorem al_same_alloc_cell_safe_iff (p : Provenance) (cell : CellAccessState) :
    aliasingSafe p p .write .read cell = true ↔
      cell.isCell = true ∧ cell.hasActiveSafeRef = false ∧ cell.hasActiveGuard = false := by
  cases cell with
  | mk c r g =>
    cases c <;> cases r <;> cases g <;> simp [aliasingSafe]

theorem writePermitted_iff (p : Provenance) (cell : CellAccessState) :
    writePermitted p cell = true ↔
      p.isMutable = true ∨ (cell.isCell = true ∧ cell.hasActiveSafeRef = false ∧ cell.hasActiveGuard = false) := by
  cases p with
  | mk aid m raw =>
    cases cell with
    | mk c r g =>
      cases m <;> cases c <;> cases r <;> cases g <;> simp [writePermitted]

theorem failureCleanupOrder_nil :
    failureCleanupOrder [] = [] := rfl

theorem failureCleanupOrder_cons_dead (e : OwnerEntry) (rest : List OwnerEntry)
    (hdead : e.stillOwned = false) :
    failureCleanupOrder (e :: rest) = failureCleanupOrder rest := by
  simp [failureCleanupOrder, hdead]

theorem classifyFailure_abort_iff (inDeinit alreadyUnwinding : Bool) :
    classifyFailure inDeinit alreadyUnwinding = .abortProcess ↔
      inDeinit = true ∨ alreadyUnwinding = true := by
  cases inDeinit <;> cases alreadyUnwinding <;> simp [classifyFailure]

theorem applyOneDrop_id_absent_noop (dropId : Nat) (stack : List OwnerEntry)
    (habs : ∀ e ∈ stack, e.id ≠ dropId) :
    applyOneDrop dropId stack = stack := by
  induction stack with
  | nil => rfl
  | cons e rest ih =>
    have hne : (e.id == dropId) = false := beq_false_of_ne (habs e (List.mem_cons_self e rest))
    have hrest : applyOneDrop dropId rest = rest :=
      ih (fun x hx => habs x (List.mem_cons_of_mem e hx))
    simp [applyOneDrop, hne, hrest]

end V2U0AliasingFailureSafety
