/-
  V2 Kernel Design-Time Proof — KB2 OD1 Binding-Slot Prohibition & Sub-Statement Liveness
  =======================================================================================
  Models:
    1. OD1 A1 (1A-ext / `forbid`, `loan-kernel-calculus.md` §82, §84):
       - Explicit address-of (`&x` / `&mut x`) on a bare `borrow`/`inout` parameter OR local
         borrow binding is rejected (`TYPE`), preventing all 6 flattening soundness holes
         while allowing receiver reborrow, field projection (`&h.f`), and explicit `Slot`.
    2. Sub-Statement Liveness (`loan-kernel-calculus.md` §81 Z43.lk + Z27.lk):
       - During multi-argument evaluation, a loan is live at argument `i` iff it is live at
         statement exit, used in current or later arguments, forwarded into `pending`
         (including two-phase reserved parent loans), OR held by an observable `deinit` owner.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb2Od1BindingSlotAndSubstmt

/-- Place kind for explicit address-of (`&p` / `&mut p`) under OD1 A1 (`forbid`). -/
inductive AddrOfTarget where
  | ownedLocal
  | bareBorrowParam
  | bareInoutParam
  | bareLocalBorrow
  | projectedFieldOfBorrow  -- e.g. `&h.f` / `&mut h.f`
  | explicitSlotField       -- e.g. `Slot(inout p: T)`
  deriving DecidableEq, Repr

/-- OD1 A1 (`forbid`): explicit address-of is allowed iff target is NOT a bare borrow binding slot. -/
def allowExplicitAddrOf : AddrOfTarget → Bool
  | .ownedLocal => true
  | .projectedFieldOfBorrow => true
  | .explicitSlotField => true
  | .bareBorrowParam => false
  | .bareInoutParam => false
  | .bareLocalBorrow => false

/-- Sub-statement liveness factors for a loan `l` when evaluating argument `i` of a call/ctor (§81). -/
structure SubStmtLoanFact where
  liveAtStmtExit : Bool       -- used in a later statement
  usedInLaterArg : Bool       -- used in args[i..]
  inPendingArgs : Bool        -- forwarded into pending call args or two-phase reserved parent loan
  observableDeinit : Bool     -- holder has observable `deinit` (R1.2)
  deriving DecidableEq, Repr

/-- Exact sub-statement liveness predicate (§81 Z43.lk + Z27.lk). -/
def loanLiveAtArg (f : SubStmtLoanFact) : Bool :=
  f.liveAtStmtExit || f.usedInLaterArg || f.inPendingArgs || f.observableDeinit

/-- Coarse whole-statement liveness approximation (`usedAnywhereInStmt = true` keeps loan live). -/
def coarseLoanLive (f : SubStmtLoanFact) (usedInEarlierArg : Bool) : Bool :=
  loanLiveAtArg f || usedInEarlierArg

-- ============================================================================
-- Theorem 1–3: OD1 A1 (1A-ext) bare-borrow binding-slot prohibition
-- ============================================================================

/-- OD1 A1 rejects explicit `&`/`&mut` on bare `borrow` param, `inout` param, and local borrow binding. -/
theorem od1_forbids_all_bare_borrow_slots :
    allowExplicitAddrOf .bareBorrowParam = false ∧
    allowExplicitAddrOf .bareInoutParam = false ∧
    allowExplicitAddrOf .bareLocalBorrow = false := by
  exact ⟨rfl, rfl, rfl⟩

/-- OD1 A1 preserves owned locals, field projections (`&h.f`), and explicit `Slot` fields. -/
theorem od1_allows_owned_projection_and_slot :
    allowExplicitAddrOf .ownedLocal = true ∧
    allowExplicitAddrOf .projectedFieldOfBorrow = true ∧
    allowExplicitAddrOf .explicitSlotField = true := by
  exact ⟨rfl, rfl, rfl⟩

-- ============================================================================
-- Theorem 4–8: Sub-statement liveness soundness & precision (§81)
-- ============================================================================

/-- Theorem 4: Sub-statement liveness is strictly more precise than (never exceeds)
    coarse whole-statement liveness. -/
theorem substmt_refines_coarse (f : SubStmtLoanFact) (usedEarlier : Bool)
    (h : loanLiveAtArg f = true) :
    coarseLoanLive f usedEarlier = true := by
  simp [coarseLoanLive, h]

/-- Theorem 5 (§81 Z43.lk): A non-observable loan whose last use was in an earlier argument
    and was NOT forwarded into `pending` is dead at subsequent arguments. -/
theorem earlier_last_use_non_pending_is_dead :
    loanLiveAtArg { liveAtStmtExit := false, usedInLaterArg := false,
                    inPendingArgs := false, observableDeinit := false } = false := rfl

/-- Theorem 6 (§81 Z27.lk): A two-phase reserved parent loan or forwarded pending argument
    ALWAYS stays live at subsequent arguments, blocking direct bypass access to the owner. -/
theorem pending_loan_always_live (f : SubStmtLoanFact) (hp : f.inPendingArgs = true) :
    loanLiveAtArg f = true := by
  cases f with
  | mk e l p o =>
    simp only at hp
    simp [loanLiveAtArg, hp]

/-- Theorem 7 (§81 R1.2): An observable `deinit` holder ALWAYS keeps its loan live across
    later arguments even when no longer used in the statement. -/
theorem observable_deinit_always_live (f : SubStmtLoanFact) (ho : f.observableDeinit = true) :
    loanLiveAtArg f = true := by
  cases f with
  | mk e l p o =>
    simp only at ho
    simp [loanLiveAtArg, ho]

/-- Theorem 8: A loan used in a later argument or after the statement stays live at argument `i`. -/
theorem later_or_exit_use_stays_live (f : SubStmtLoanFact)
    (h : f.liveAtStmtExit = true ∨ f.usedInLaterArg = true) :
    loanLiveAtArg f = true := by
  cases f with
  | mk e l p o =>
    cases e <;> cases l <;> cases p <;> cases o <;> simp_all [loanLiveAtArg]

-- ============================================================================
-- Theorem 9–13: Exact liveness/OD1 characterizations & strict refinement witness
-- ============================================================================

theorem loanLiveAtArg_iff (f : SubStmtLoanFact) :
    loanLiveAtArg f = true ↔
      f.liveAtStmtExit = true ∨ f.usedInLaterArg = true ∨
      f.inPendingArgs = true ∨ f.observableDeinit = true := by
  cases f with
  | mk e l p o =>
    cases e <;> cases l <;> cases p <;> cases o <;> simp [loanLiveAtArg]

theorem coarseLoanLive_when_usedEarlier (f : SubStmtLoanFact) :
    coarseLoanLive f true = true := by
  simp [coarseLoanLive]

theorem coarseLoanLive_when_not_usedEarlier (f : SubStmtLoanFact) :
    coarseLoanLive f false = loanLiveAtArg f := by
  simp [coarseLoanLive]

theorem substmt_strictly_finer_witness :
    ∃ f : SubStmtLoanFact, loanLiveAtArg f = false ∧ coarseLoanLive f true = true :=
  ⟨{ liveAtStmtExit := false, usedInLaterArg := false,
     inPendingArgs := false, observableDeinit := false }, rfl, rfl⟩

theorem od1_forbids_iff_bare_borrow (t : AddrOfTarget) :
    allowExplicitAddrOf t = false ↔
      t = .bareBorrowParam ∨ t = .bareInoutParam ∨ t = .bareLocalBorrow := by
  cases t <;> simp [allowExplicitAddrOf]

-- ============================================================================
-- Theorem 14–19: Positive OD1 characterization & sub-statement liveness corollaries
-- ============================================================================

theorem od1_allows_iff_non_bare (t : AddrOfTarget) :
    allowExplicitAddrOf t = true ↔
      t = .ownedLocal ∨ t = .projectedFieldOfBorrow ∨ t = .explicitSlotField := by
  cases t <;> simp [allowExplicitAddrOf]

theorem loanLiveAtArg_exit_true (f : SubStmtLoanFact) (h : f.liveAtStmtExit = true) :
    loanLiveAtArg f = true :=
  later_or_exit_use_stays_live f (Or.inl h)

theorem loanLiveAtArg_laterArg_true (f : SubStmtLoanFact) (h : f.usedInLaterArg = true) :
    loanLiveAtArg f = true :=
  later_or_exit_use_stays_live f (Or.inr h)

theorem loanLiveAtArg_false_iff (f : SubStmtLoanFact) :
    loanLiveAtArg f = false ↔
      f.liveAtStmtExit = false ∧ f.usedInLaterArg = false ∧
      f.inPendingArgs = false ∧ f.observableDeinit = false := by
  cases f with
  | mk e l p o =>
    cases e <;> cases l <;> cases p <;> cases o <;> simp [loanLiveAtArg]

theorem coarseLoanLive_false_implies_substmt_false (f : SubStmtLoanFact) (u : Bool)
    (h : coarseLoanLive f u = false) :
    loanLiveAtArg f = false := by
  cases hlive : loanLiveAtArg f
  · rfl
  · exfalso
    have hc := substmt_refines_coarse f u hlive
    rw [hc] at h
    cases h

theorem coarseLoanLive_monotone_usedEarlier (f : SubStmtLoanFact)
    (_ : coarseLoanLive f false = true) :
    coarseLoanLive f true = true := by
  simp [coarseLoanLive]

end V2Kb2Od1BindingSlotAndSubstmt
