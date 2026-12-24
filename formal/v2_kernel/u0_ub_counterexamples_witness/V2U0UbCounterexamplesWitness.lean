/-
  V2 Kernel Design-Time Proof — U0 UB1–UB6 Minimal Counterexample Witnesses
  =========================================================================
  Models the executable safety predicate `checkUbFree` covering the core U0 unsafe
  boundary classes UB1–UB6 from `docs/proposals/v2-kernel-formal-verification-plan.md` (§4):
    - UB1 (Dangling / UseAfterFree): accessing a freed/expired allocation (`alive = false`).
    - UB2 (OutOfBounds): `offset + accessBytes > allocSize`.
    - UB3 (Unaligned): `(addr + offset) % align ≠ 0` (for `align > 0`).
    - UB4 (AliasingWrite): two active accesses on the same allocation with at least one write
      when not an unguarded interior-mutability cell.
    - UB5 (NonTransferableCrossThread): sending a non-`Transferable` value across threads.
    - UB6 (NonShareableCrossThreadRead): sharing a non-`Shareable` target across threads.

  Proves:
    1. Every safety invariant holds whenever `checkUbFree = true`.
    2. Concrete minimal counterexample witnesses for each modeled UB class (including
       base-aligned + unaligned-offset accesses) deterministically fail `checkUbFree`.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2U0UbCounterexamplesWitness

structure AccessRequest where
  alive : Bool
  addr : Nat
  offset : Nat
  accessBytes : Nat
  allocSize : Nat
  align : Nat
  hasAliasedWriteConflict : Bool
  crossThreadMove : Bool
  isTransferable : Bool
  crossThreadSharedRead : Bool
  isShareable : Bool
  deriving DecidableEq, Repr

/-- Executable U0 UB-freedom check over an `AccessRequest` (checks effective address `addr + offset`). -/
def checkUbFree (r : AccessRequest) : Bool :=
  r.alive &&
  (r.offset + r.accessBytes <= r.allocSize) &&
  (r.align > 0 && (r.addr + r.offset) % r.align == 0) &&
  !r.hasAliasedWriteConflict &&
  (!r.crossThreadMove || r.isTransferable) &&
  (!r.crossThreadSharedRead || r.isShareable)

-- ============================================================================
-- Theorem 1–2: Positive soundness guarantees when `checkUbFree r = true`
-- ============================================================================

theorem ubFree_implies_alive_and_inbounds_and_aligned (r : AccessRequest)
    (h : checkUbFree r = true) :
    r.alive = true ∧
    r.offset + r.accessBytes ≤ r.allocSize ∧
    r.align > 0 ∧
    (r.addr + r.offset) % r.align = 0 ∧
    r.hasAliasedWriteConflict = false := by
  unfold checkUbFree at h
  simp only [Bool.and_eq_true, Bool.not_eq_true', decide_eq_true_eq, beq_iff_eq] at h
  rcases h with ⟨⟨⟨⟨⟨ha, hbound⟩, halign, hmod⟩, hnoalias⟩, _⟩, _⟩
  exact ⟨ha, hbound, halign, hmod, hnoalias⟩

theorem ubFree_implies_thread_safety (r : AccessRequest) (h : checkUbFree r = true) :
    (r.crossThreadMove = true → r.isTransferable = true) ∧
    (r.crossThreadSharedRead = true → r.isShareable = true) := by
  unfold checkUbFree at h
  simp only [Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true'] at h
  rcases h with ⟨⟨_, htr⟩, hsh⟩
  constructor
  · intro hm; simp [hm] at htr; exact htr
  · intro hs; simp [hs] at hsh; exact hsh

-- ============================================================================
-- Theorem 3–10: Minimal concrete UB counterexample witnesses (UB1..UB6)
-- ============================================================================

def safeBaseline : AccessRequest :=
  { alive := true
  , addr := 16
  , offset := 0
  , accessBytes := 8
  , allocSize := 16
  , align := 8
  , hasAliasedWriteConflict := false
  , crossThreadMove := false
  , isTransferable := true
  , crossThreadSharedRead := false
  , isShareable := true
  }

theorem safeBaseline_passes : checkUbFree safeBaseline = true := rfl

/-- UB1 Witness: Use-after-free / dangling pointer (`alive = false`). -/
theorem ub_dangling_witness_rejected :
    checkUbFree { safeBaseline with alive := false } = false := rfl

/-- UB2 Witness: Out-of-bounds read/write (`offset + accessBytes > allocSize`). -/
theorem ub_oob_witness_rejected :
    checkUbFree { safeBaseline with offset := 12, accessBytes := 8, allocSize := 16 } = false := rfl

/-- UB3 Witness (base): Unaligned base pointer dereference (`(addr + offset) % align ≠ 0`). -/
theorem ub_unaligned_witness_rejected :
    checkUbFree { safeBaseline with addr := 12, align := 8 } = false := rfl

/-- UB3 Witness (offset): Base-aligned pointer with unaligned byte offset (`(16 + 3) % 8 ≠ 0`). -/
theorem ub_offset_unaligned_witness_rejected :
    checkUbFree { safeBaseline with addr := 16, offset := 3, accessBytes := 4, align := 8 } = false := rfl

/-- UB4 Witness: Mutable aliasing write conflict (`hasAliasedWriteConflict = true`). -/
theorem ub_aliasing_write_witness_rejected :
    checkUbFree { safeBaseline with hasAliasedWriteConflict := true } = false := rfl

/-- UB5 Witness: Sending non-`Transferable` value across threads (`Rc` / `local`). -/
theorem ub_non_transferable_witness_rejected :
    checkUbFree { safeBaseline with crossThreadMove := true, isTransferable := false } = false := rfl

/-- UB6 Witness: Sharing non-`Shareable` target (`cell` / `local`) across threads. -/
theorem ub_non_shareable_witness_rejected :
    checkUbFree { safeBaseline with crossThreadSharedRead := true, isShareable := false } = false := rfl

-- ============================================================================
-- Theorem 11–16: General rejection laws for every UB class (UB1..UB6)
-- ============================================================================

theorem ub_dangling_general_rejected (r : AccessRequest) (h : r.alive = false) :
    checkUbFree r = false := by
  simp [checkUbFree, h]

theorem ub_zero_align_rejected (r : AccessRequest) (h : r.align = 0) :
    checkUbFree r = false := by
  simp [checkUbFree, h]

theorem ub_aliased_write_general_rejected (r : AccessRequest)
    (h : r.hasAliasedWriteConflict = true) :
    checkUbFree r = false := by
  simp [checkUbFree, h]

theorem ub_non_transferable_general_rejected (r : AccessRequest)
    (hm : r.crossThreadMove = true) (ht : r.isTransferable = false) :
    checkUbFree r = false := by
  simp [checkUbFree, hm, ht]

theorem ub_non_shareable_general_rejected (r : AccessRequest)
    (hs : r.crossThreadSharedRead = true) (hsh : r.isShareable = false) :
    checkUbFree r = false := by
  simp [checkUbFree, hs, hsh]

theorem checkUbFree_iff (r : AccessRequest) :
    checkUbFree r = true ↔
      r.alive = true ∧
      r.offset + r.accessBytes ≤ r.allocSize ∧
      r.align > 0 ∧
      (r.addr + r.offset) % r.align = 0 ∧
      r.hasAliasedWriteConflict = false ∧
      (r.crossThreadMove = true → r.isTransferable = true) ∧
      (r.crossThreadSharedRead = true → r.isShareable = true) := by
  constructor
  · intro h
    have ⟨h1, h2, h3, h4, h5⟩ := ubFree_implies_alive_and_inbounds_and_aligned r h
    have ⟨h6, h7⟩ := ubFree_implies_thread_safety r h
    exact ⟨h1, h2, h3, h4, h5, h6, h7⟩
  · intro ⟨h1, h2, h3, h4, h5, h6, h7⟩
    unfold checkUbFree
    simp only [Bool.and_eq_true, Bool.or_eq_true, Bool.not_eq_true', decide_eq_true_eq, beq_iff_eq]
    refine ⟨⟨⟨⟨⟨h1, h2⟩, h3, h4⟩, h5⟩, ?_⟩, ?_⟩
    · cases hm : r.crossThreadMove
      · exact Or.inl rfl
      · exact Or.inr (h6 hm)
    · cases hs : r.crossThreadSharedRead
      · exact Or.inl rfl
      · exact Or.inr (h7 hs)

-- ============================================================================
-- Theorem 17–22: Additional general rejection laws & `safeBaseline` properties
-- ============================================================================

theorem ub_oob_general_rejected (r : AccessRequest)
    (h : r.allocSize < r.offset + r.accessBytes) :
    checkUbFree r = false := by
  unfold checkUbFree
  have hle : ¬(r.offset + r.accessBytes ≤ r.allocSize) := by omega
  simp [hle]

theorem ub_unaligned_general_rejected (r : AccessRequest)
    (h : (r.addr + r.offset) % r.align ≠ 0) :
    checkUbFree r = false := by
  unfold checkUbFree
  have hb : ((r.addr + r.offset) % r.align == 0) = false := beq_false_of_ne h
  simp [hb]

theorem ubFree_implies_not_oob (r : AccessRequest) (h : checkUbFree r = true) :
    r.offset ≤ r.allocSize ∧ r.accessBytes ≤ r.allocSize := by
  have ⟨_, hbound, _, _, _⟩ := ubFree_implies_alive_and_inbounds_and_aligned r h
  omega

theorem ubFree_implies_no_aliased_write (r : AccessRequest) (h : checkUbFree r = true) :
    r.hasAliasedWriteConflict = false :=
  (ubFree_implies_alive_and_inbounds_and_aligned r h).2.2.2.2

theorem safeBaseline_offset_zero : safeBaseline.offset = 0 := rfl

theorem safeBaseline_aligned : (safeBaseline.addr + safeBaseline.offset) % safeBaseline.align = 0 := rfl

end V2U0UbCounterexamplesWitness
