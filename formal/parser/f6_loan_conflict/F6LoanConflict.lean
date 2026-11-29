/-
  F6 Slice 42: Borrow Checker Loan Conflict Matrix, Effective Access Downgrade,
  and Field-Root Inout Capability Gate
  (mirrors `crates/lang-frontend/src/ownership_checking/loan_conflict_kernel.rs`).
-/

namespace F6LoanConflict

inductive LoanAccessKind where
  | read | move | mutation | sharedLoan | exclusiveLoan
  deriving DecidableEq, Repr

inductive LoanKind where
  | shared | exclusive
  deriving DecidableEq, Repr

inductive ParameterMode where
  | value | borrow | inout
  deriving DecidableEq, Repr

def effectiveAccessKind (access : LoanAccessKind) (moveOnly : Bool) : LoanAccessKind :=
  match access with
  | .move => if !moveOnly then .read else .move
  | other => other

def isWriteOrExclusive : LoanAccessKind → Bool
  | .move | .mutation | .exclusiveLoan => true
  | .read | .sharedLoan => false

def accessConflictsWithLoan (access : LoanAccessKind) (kind : LoanKind) (reserved : Bool) : Bool :=
  !((access == .read || access == .sharedLoan) && (kind == .shared || reserved))

def fieldRootCanInout (isField : Bool) (mode : Option ParameterMode) : Bool :=
  !isField || mode == some .inout

/-- Theorem 1 (`complete finite domain`): `effectiveAccessKind` downgrades `.move` to `.read`
    iff `moveOnly = false`, leaves all other accesses unchanged, and is idempotent. -/
theorem effectiveAccessKind_exact_and_idempotent (a : LoanAccessKind) (moveOnly : Bool) :
    effectiveAccessKind (effectiveAccessKind a moveOnly) moveOnly = effectiveAccessKind a moveOnly ∧
    (effectiveAccessKind a moveOnly = .read ↔ a = .read ∨ (a = .move ∧ moveOnly = false)) := by
  cases a <;> cases moveOnly <;> decide

/-- Theorem 2 (`complete finite domain`): Shared readers (`read` / `sharedLoan`) coexist with
    `shared` loans and reserved-receiver loans, and conflict iff the loan is active `exclusive`. -/
theorem accessConflicts_readers_exact (a : LoanAccessKind) (k : LoanKind) (reserved : Bool) :
    isWriteOrExclusive a = false →
    (accessConflictsWithLoan a k reserved = true ↔ k = .exclusive ∧ reserved = false) := by
  cases a <;> cases k <;> cases reserved <;> decide

/-- Theorem 3 (`complete finite domain`): Write, move, and exclusive-loan accesses conflict
    with every overlapping loan regardless of kind or reservation status. -/
theorem accessConflicts_write_or_exclusive_always (a : LoanAccessKind) (k : LoanKind) (reserved : Bool) :
    isWriteOrExclusive a = true → accessConflictsWithLoan a k reserved = true := by
  cases a <;> cases k <;> cases reserved <;> decide

/-- Theorem 4 (`complete finite domain`): Upgrading `shared → exclusive` or activating a
    reserved receiver (`true → false`) is monotone (never removes a conflict). -/
theorem accessConflicts_monotone_upgrade_and_activation
    (a : LoanAccessKind) (k : LoanKind) (reserved : Bool) :
    (accessConflictsWithLoan a .shared reserved = true →
      accessConflictsWithLoan a .exclusive reserved = true) ∧
    (accessConflictsWithLoan a k true = true →
      accessConflictsWithLoan a k false = true) := by
  cases a <;> cases k <;> cases reserved <;> decide

/-- Theorem 5 (`complete finite domain`): `isWriteOrExclusive` partitions all 5 access kinds
    into readers vs writers/exclusives. -/
theorem isWriteOrExclusive_exact_partition (a : LoanAccessKind) :
    isWriteOrExclusive a = true ↔ (a = .move ∨ a = .mutation ∨ a = .exclusiveLoan) := by
  cases a <;> decide

/-- Theorem 6 (`complete finite domain`): Non-field roots always allow inout; field roots
    require `some .inout` receiver mode. -/
theorem fieldRootCanInout_exact (isField : Bool) (mode : Option ParameterMode) :
    fieldRootCanInout isField mode = true ↔ (isField = false ∨ mode = some .inout) := by
  cases isField <;> cases mode with
  | none => decide
  | some m => cases m <;> decide

end F6LoanConflict
