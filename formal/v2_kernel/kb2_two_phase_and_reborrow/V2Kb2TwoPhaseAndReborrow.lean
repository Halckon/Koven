/-
  V2 Kernel Design-Time Proof — KB2 Two-Phase Borrows (K21) & Suspension Tree (K4)
  ================================================================================
  Models:
    1. K21 Two-Phase Borrows (`loan-kernel-calculus.md` §22.2, §65, §81):
       - Receiver-only `reserved` phase allows reads and shared sub-borrows while
         forbidding writes, moves, and exclusive sub-borrows.
       - Activation (`reserved → active`) conflicts with ANY surviving overlapping loan
         (including shared loans passed as arguments to the callee).
    2. K4 Parent Suspension (`loan-kernel-calculus.md` §4, §5 C1–C4, §67):
       - Accessing via a parent holder `h` while a live child loan `c` overlaps `q`
         conflicts according to `c.kind`.
       - Once all overlapping child loans die, `h` regains its own access permission.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb2TwoPhaseAndReborrow

inductive LoanKind where
  | shared
  | exclusive
  deriving DecidableEq, Repr

inductive Phase where
  | reserved
  | active
  deriving DecidableEq, Repr

inductive AccessKind where
  | read
  | write
  | move
  | exclusiveBorrow
  | sharedBorrow
  deriving DecidableEq, Repr

/-- Effective loan kind of a two-phase borrow in phase `ph`:
    - `reserved` acts as `shared` during remaining-argument evaluation (K21).
    - `active` acts as `exclusive`. -/
def effectiveKind : Phase → LoanKind
  | .reserved => .shared
  | .active => .exclusive

/-- Conflict matrix between an access `a` and a loan of kind `k`. -/
def accessConflicts : AccessKind → LoanKind → Bool
  | .read, .shared => false
  | .sharedBorrow, .shared => false
  | _, _ => true

/-- K21 activation check: activating a reserved exclusive loan succeeds iff NO overlapping
    surviving loan (neither shared nor exclusive) remains active at activation time. -/
def activationAllowed (overlappingActiveLoans : List LoanKind) : Bool :=
  overlappingActiveLoans.isEmpty

/-- A child loan record under parent holder `h`. -/
structure ChildLoan where
  live : Bool
  overlapsTarget : Bool
  kind : LoanKind
  deriving DecidableEq, Repr

/-- K4 suspension conflict: accessing via parent holder `h` conflicts if ANY child loan `c`
    is live, overlaps the target place, and conflicts with access `a`. -/
def parentSuspendedConflict (a : AccessKind) (children : List ChildLoan) : Bool :=
  children.any (fun c => c.live && c.overlapsTarget && accessConflicts a c.kind)

-- ============================================================================
-- Theorem 1–4: K21 Two-Phase Borrow reservation & activation soundness
-- ============================================================================

/-- K21 Reserved phase allows reads and shared borrows (e.g. `v.push(v.len)` / `v.push(size(&v))`). -/
theorem k21_reserved_allows_read_and_shared :
    accessConflicts .read (effectiveKind .reserved) = false ∧
    accessConflicts .sharedBorrow (effectiveKind .reserved) = false := by
  exact ⟨rfl, rfl⟩

/-- K21 Reserved phase forbids writes, moves, and exclusive borrows. -/
theorem k21_reserved_forbids_write_move_excl :
    accessConflicts .write (effectiveKind .reserved) = true ∧
    accessConflicts .move (effectiveKind .reserved) = true ∧
    accessConflicts .exclusiveBorrow (effectiveKind .reserved) = true := by
  exact ⟨rfl, rfl, rfl⟩

/-- K21 Active phase conflicts with EVERY access kind. -/
theorem k21_active_forbids_all_access (a : AccessKind) :
    accessConflicts a (effectiveKind .active) = true := by
  cases a <;> rfl

/-- K21 Activation rejects ANY surviving overlapping loan (including a shared loan
    passed into the callee, e.g. `update(&mut v, &v)`). -/
theorem k21_activation_rejects_any_surviving_loan (k : LoanKind) (rest : List LoanKind) :
    activationAllowed (k :: rest) = false := by
  rfl

-- ============================================================================
-- Theorem 5–8: K4 Parent Suspension Tree soundness
-- ============================================================================

/-- K4: Any live overlapping exclusive child loan suspends ALL accesses through parent `h`. -/
theorem k4_live_exclusive_child_blocks_all (a : AccessKind) (children : List ChildLoan)
    (c : ChildLoan) (hmem : c ∈ children)
    (hlive : c.live = true) (hov : c.overlapsTarget = true) (hexcl : c.kind = .exclusive) :
    parentSuspendedConflict a children = true := by
  unfold parentSuspendedConflict
  rw [List.any_eq_true]
  refine ⟨c, hmem, ?_⟩
  cases a <;> simp [hlive, hov, hexcl, accessConflicts]

/-- K4: Any live overlapping shared child loan blocks writes/moves/exclusive borrows via parent `h`. -/
theorem k4_live_shared_child_blocks_write (children : List ChildLoan)
    (c : ChildLoan) (hmem : c ∈ children)
    (hlive : c.live = true) (hov : c.overlapsTarget = true) (hsh : c.kind = .shared) :
    parentSuspendedConflict .write children = true := by
  unfold parentSuspendedConflict
  rw [List.any_eq_true]
  refine ⟨c, hmem, ?_⟩
  rw [hlive, hov, hsh]
  rfl

/-- K4 Recovery: Once every child loan is dead (`c.live = false`), parent `h` has zero
    suspension conflicts for ANY access `a`. -/
theorem k4_all_dead_children_restore_parent (a : AccessKind) (children : List ChildLoan)
    (hdead : ∀ c ∈ children, c.live = false) :
    parentSuspendedConflict a children = false := by
  induction children with
  | nil => rfl
  | cons c cs ih =>
    have hc : c.live = false := hdead c (List.mem_cons_self c cs)
    have hcs : ∀ x ∈ cs, x.live = false := fun x hx => hdead x (List.mem_cons_of_mem c hx)
    simp only [parentSuspendedConflict, List.any_cons, hc, Bool.false_and, Bool.false_or]
    exact ih hcs

/-- K4 Disjointness: Non-overlapping child loans (even live exclusive ones) never suspend
    access to a disjoint field via parent `h`. -/
theorem k4_disjoint_children_never_suspend (a : AccessKind) (children : List ChildLoan)
    (hdisj : ∀ c ∈ children, c.overlapsTarget = false) :
    parentSuspendedConflict a children = false := by
  induction children with
  | nil => rfl
  | cons c cs ih =>
    have hc : c.overlapsTarget = false := hdisj c (List.mem_cons_self c cs)
    have hcs : ∀ x ∈ cs, x.overlapsTarget = false := fun x hx => hdisj x (List.mem_cons_of_mem c hx)
    simp only [parentSuspendedConflict, List.any_cons, hc, Bool.and_false, Bool.false_and, Bool.false_or]
    exact ih hcs

-- ============================================================================
-- Theorem 9–13: Activation characterization, phase monotonicity & shared children
-- ============================================================================

theorem activationAllowed_iff_nil (ls : List LoanKind) :
    activationAllowed ls = true ↔ ls = [] := by
  cases ls <;> simp [activationAllowed]

theorem accessConflicts_mono_phase (a : AccessKind)
    (_h : accessConflicts a (effectiveKind .reserved) = true) :
    accessConflicts a (effectiveKind .active) = true := by
  exact k21_active_forbids_all_access a

theorem parentSuspendedConflict_append (a : AccessKind) (c1 c2 : List ChildLoan) :
    parentSuspendedConflict a (c1 ++ c2) =
      (parentSuspendedConflict a c1 || parentSuspendedConflict a c2) := by
  simp [parentSuspendedConflict, List.any_append]

theorem k4_shared_children_allow_read_and_sharedBorrow (children : List ChildLoan)
    (hsh : ∀ c ∈ children, c.kind = .shared) :
    parentSuspendedConflict .read children = false ∧
    parentSuspendedConflict .sharedBorrow children = false := by
  constructor <;>
  · induction children with
    | nil => rfl
    | cons c cs ih =>
      have hc : c.kind = .shared := hsh c (List.mem_cons_self c cs)
      have hcs : ∀ x ∈ cs, x.kind = .shared := fun x hx => hsh x (List.mem_cons_of_mem c hx)
      simp only [parentSuspendedConflict, List.any_cons, hc, accessConflicts, Bool.and_false, Bool.false_or]
      exact ih hcs

-- ============================================================================
-- Theorem 14–16: `receiver` two-phase `SharedEnd` (InnerReturn vs CallReturn)
-- ============================================================================

/-- End point of a shared operand borrow during a two-phase receiver call (`receiver::SharedEnd`). -/
inductive SharedEnd where
  | innerReturn
  | callReturn
  deriving DecidableEq, Repr

/-- Surviving overlapping loans on the receiver root at activation time. -/
def survivingLoansAtActivation (sameRoot : Bool) : SharedEnd → List LoanKind
  | .innerReturn => []
  | .callReturn => if sameRoot then [.shared] else []

theorem receiver_innerReturn_allows_activation (sameRoot : Bool) :
    activationAllowed (survivingLoansAtActivation sameRoot .innerReturn) = true := by
  rfl

theorem receiver_callReturn_same_root_blocks_activation :
    activationAllowed (survivingLoansAtActivation true .callReturn) = false := by
  rfl

theorem receiver_distinct_root_always_allows_activation (se : SharedEnd) :
    activationAllowed (survivingLoansAtActivation false se) = true := by
  cases se <;> rfl

-- ============================================================================
-- Theorem 17–22: K4 suspension algebra & exact receiver activation iff
-- ============================================================================

theorem parentSuspendedConflict_nil (a : AccessKind) :
    parentSuspendedConflict a [] = false := by
  rfl

theorem k4_live_shared_child_blocks_move_and_excl (children : List ChildLoan)
    (c : ChildLoan) (hmem : c ∈ children)
    (hlive : c.live = true) (hov : c.overlapsTarget = true) (hsh : c.kind = .shared) :
    parentSuspendedConflict .move children = true ∧
    parentSuspendedConflict .exclusiveBorrow children = true := by
  constructor <;>
  · unfold parentSuspendedConflict
    rw [List.any_eq_true]
    refine ⟨c, hmem, ?_⟩
    rw [hlive, hov, hsh]
    rfl

theorem k4_read_conflict_implies_live_overlapping_exclusive (children : List ChildLoan)
    (h : parentSuspendedConflict .read children = true) :
    ∃ c ∈ children, c.live = true ∧ c.overlapsTarget = true ∧ c.kind = .exclusive := by
  unfold parentSuspendedConflict at h
  rw [List.any_eq_true] at h
  rcases h with ⟨c, hmem, hc⟩
  cases hlive : c.live <;> cases hov : c.overlapsTarget <;> cases hk : c.kind <;>
    simp [hlive, hov, hk, accessConflicts] at hc
  exact ⟨c, hmem, hlive, hov, hk⟩

theorem k4_parentSuspendedConflict_mono_sublist (a : AccessKind) (c1 c2 : List ChildLoan)
    (hsub : ∀ c ∈ c1, c ∈ c2) (h : parentSuspendedConflict a c1 = true) :
    parentSuspendedConflict a c2 = true := by
  unfold parentSuspendedConflict at h ⊢
  rw [List.any_eq_true] at h ⊢
  rcases h with ⟨c, hmem, hc⟩
  exact ⟨c, hsub c hmem, hc⟩

theorem activationAllowed_append_iff (l1 l2 : List LoanKind) :
    activationAllowed (l1 ++ l2) = (activationAllowed l1 && activationAllowed l2) := by
  cases l1 <;> cases l2 <;> rfl

theorem receiver_activation_iff (sameRoot : Bool) (se : SharedEnd) :
    activationAllowed (survivingLoansAtActivation sameRoot se) = true ↔
      sameRoot = false ∨ se = .innerReturn := by
  cases sameRoot <;> cases se <;> decide

end V2Kb2TwoPhaseAndReborrow
