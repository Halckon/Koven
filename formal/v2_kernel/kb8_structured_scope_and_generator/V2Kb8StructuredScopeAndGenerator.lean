/-
  V2 Kernel Design-Time Proof — KB8 Structured Scope Library & Generator `yield` Soundness
  ========================================================================================
  Models:
    1. Structured Concurrency `Scope` LIFO declaration-order constraint (§25 W1.lk, §75 Z37.lk):
       - Because `Scope` has observable `deinit` (`waitAll`), LIFO cleanup drops `Scope`
         strictly BEFORE a borrowed `source` iff `declIndex source < declIndex scope`.
       - Declaring `Scope` before `source` causes `source` to drop while `Scope` is still live,
         violating K9 (normal exit) and K22 (failure exit).
    2. Generator `yield` & Lending Generator Soundness (§79 Z41.lk):
       - `yield` is allowed iff inside a `suspend` function and NOT inside `deinit` (S0).
       - Yielded borrows must be covered by the generator's `from` contract, NEVER frame-local (K6).
       - A lending generator (`from g`) blocks both advancing (`&mut g`) and destroying (`drop g`)
         while the previous yielded element is still live (K1/K9).

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb8StructuredScopeAndGenerator

/-- LIFO cleanup order: higher declaration index is dropped strictly BEFORE lower index. -/
def dropsBefore (laterIdx earlierIdx : Nat) : Prop :=
  earlierIdx < laterIdx

/-- `Scope` borrowing `source` is LIFO-safe on normal and failure exits iff `Scope` drops
    strictly before `source` (so `waitAll` finishes before `source` is destroyed). -/
def scopeCleanupSafe (sourceDeclIdx scopeDeclIdx : Nat) : Bool :=
  sourceDeclIdx < scopeDeclIdx

inductive YieldOrigin where
  | frameLocal (localId : Nat)
  | declaredSource (paramId : Nat)
  deriving DecidableEq, Repr

/-- S0: `yield` is permitted iff inside a `suspend` function and NOT inside `deinit`. -/
def allowYieldSite (inSuspendFun inDeinitBody : Bool) : Bool :=
  inSuspendFun && !inDeinitBody

/-- K6: A yielded borrow origin is valid iff it comes from a declared `from` source
    (never a frame-local binding whose storage vanishes on frame destruction). -/
def allowYieldOrigin : YieldOrigin → Bool
  | .declaredSource _ => true
  | .frameLocal _ => false

/-- Lending generator (`next` declared `from g`): while a previous yielded borrow is live,
    advancing (`&mut g`) or destroying (`drop g`) the generator frame conflicts (K1/K9). -/
def allowLendingGenAdvance (prevElemLive : Bool) : Bool := !prevElemLive
def allowLendingGenDrop (prevElemLive : Bool) : Bool := !prevElemLive

-- ============================================================================
-- Theorem 1–3: Structured Scope LIFO safety (K9 / K22)
-- ============================================================================

theorem scope_safe_iff_drops_before_source (srcIdx scopeIdx : Nat) :
    scopeCleanupSafe srcIdx scopeIdx = true ↔ dropsBefore scopeIdx srcIdx := by
  simp [scopeCleanupSafe, dropsBefore]

/-- If `Scope` is declared BEFORE `source` (`scopeIdx < srcIdx`), `scopeCleanupSafe` is false
    (rejecting on both K9 normal exit and K22 failure exit). -/
theorem scope_declared_before_source_unsafe (srcIdx scopeIdx : Nat) (h : scopeIdx < srcIdx) :
    scopeCleanupSafe srcIdx scopeIdx = false := by
  unfold scopeCleanupSafe
  have hnot : ¬(srcIdx < scopeIdx) := by omega
  simp [hnot]

/-- A `Scope` declared strictly after two borrowed sources `s1` and `s2` drops before BOTH. -/
theorem scope_after_two_sources_safe (s1 s2 scopeIdx : Nat)
    (h1 : s1 < scopeIdx) (h2 : s2 < scopeIdx) :
    scopeCleanupSafe s1 scopeIdx = true ∧ scopeCleanupSafe s2 scopeIdx = true := by
  simp [scopeCleanupSafe, h1, h2]

-- ============================================================================
-- Theorem 4–7: Generator `yield` (S0/K6) & Lending Generator (K1/K9)
-- ============================================================================

theorem yield_forbidden_in_sync_and_deinit (inSusp : Bool) :
    allowYieldSite false false = false ∧ allowYieldSite inSusp true = false := by
  cases inSusp <;> exact ⟨rfl, rfl⟩

theorem yield_forbids_frame_local (localId : Nat) :
    allowYieldOrigin (.frameLocal localId) = false := rfl

theorem lending_gen_blocks_advance_and_drop_when_live :
    allowLendingGenAdvance true = false ∧ allowLendingGenDrop true = false := by
  exact ⟨rfl, rfl⟩

theorem lending_gen_restores_advance_and_drop_when_dead :
    allowLendingGenAdvance false = true ∧ allowLendingGenDrop false = true := by
  exact ⟨rfl, rfl⟩

end V2Kb8StructuredScopeAndGenerator
