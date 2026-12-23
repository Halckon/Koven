/-
  V2 Kernel Design-Time Proof — KB4: Structural Capability Derivation Engine
  ==========================================================================
  Models the core KB4 capability derivation calculus from:
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2, KB4)
    - docs/proposals/capability-derivation-model.md (C0, C1, C3, C7)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb4CapabilityDerivation

/-- Seven structural capabilities in Koven v2 (KB4). -/
inductive Cap where
  | copyable
  | transferable
  | shareable
  | escapable
  | earlyDrop
  | forgettable
  | implicitDrop
  deriving DecidableEq, Repr

/-- A capability derivation condition: either unsatisfiable (`unsat`) or a finite
    list of `(typeParamId, Cap)` requirements (empty list = unconditionally satisfied). -/
inductive Cond where
  | unsat
  | reqs (rs : List (Nat × Cap))
  deriving DecidableEq, Repr

def unconditional : Cond := .reqs []

/-- Conjunction of two capability conditions (field-wise combination). -/
def condAnd : Cond → Cond → Cond
  | .unsat, _ => .unsat
  | _, .unsat => .unsat
  | .reqs a, .reqs b => .reqs (a ++ b)

/-- Conjunction over an arbitrary list of field conditions. -/
def condAll : List Cond → Cond
  | [] => unconditional
  | c :: cs => condAnd c (condAll cs)

/-- Semantic satisfaction of a condition under an assignment `env : Nat → Cap → Bool`. -/
def evalCond (env : Nat → Cap → Bool) : Cond → Bool
  | .unsat => false
  | .reqs rs => rs.all (fun p => env p.1 p.2)

/-- Refinement / strength order `c1 ⊑ c2`: `c1` is at least as strict as `c2`
    (every environment satisfying `c1` also satisfies `c2`). -/
def stricterOrEq (c1 c2 : Cond) : Prop :=
  ∀ env, evalCond env c1 = true → evalCond env c2 = true

/-- Built-in leaf axioms for key v2 primitives (capability-derivation-model.md §2, §4, C7). -/
inductive LeafKind where
  | scalar
  | rawCell
  | rc
  | weak
  | borrowT (paramId : Nat)
  | arcT (paramId : Nat)
  deriving DecidableEq, Repr

def leafCond : LeafKind → Cap → Cond
  | .scalar, _ => unconditional
  | .rawCell, .copyable => .unsat
  | .rawCell, .shareable => .unsat
  | .rawCell, _ => unconditional
  | .rc, .copyable => .unsat
  | .rc, .transferable => .unsat
  | .rc, .shareable => .unsat
  | .rc, .earlyDrop => .unsat
  | .rc, _ => unconditional
  | .weak, .copyable => .unsat
  | .weak, .transferable => .unsat
  | .weak, .shareable => .unsat
  | .weak, _ => unconditional
  | .borrowT _, .copyable => unconditional
  | .borrowT tid, .transferable => .reqs [(tid, .shareable)]
  | .borrowT tid, .shareable => .reqs [(tid, .shareable)]
  | .borrowT _, .escapable => .unsat
  | .borrowT _, .earlyDrop => unconditional
  | .borrowT _, .forgettable => unconditional
  | .borrowT _, .implicitDrop => unconditional
  | .arcT _, .copyable => .unsat
  | .arcT tid, .transferable => .reqs [(tid, .transferable), (tid, .shareable)]
  | .arcT tid, .shareable => .reqs [(tid, .transferable), (tid, .shareable)]
  | .arcT tid, .escapable => .reqs [(tid, .escapable)]
  | .arcT _, .earlyDrop => .unsat
  | .arcT _, .forgettable => unconditional
  | .arcT _, .implicitDrop => unconditional

/-- Declaring `deinit` unconditionally blocks `Copyable` and `EarlyDrop`. -/
def applyDeinitGate (hasDeinit : Bool) (cap : Cap) (bodyCond : Cond) : Cond :=
  if hasDeinit && (cap == .copyable || cap == .earlyDrop) then .unsat else bodyCond

-- ============================================================================
-- Theorem 1–4: Conjunction algebra & structural monotonicity
-- ============================================================================

theorem evalCond_condAnd (env : Nat → Cap → Bool) (a b : Cond) :
    evalCond env (condAnd a b) = (evalCond env a && evalCond env b) := by
  cases a with
  | unsat => simp [condAnd, evalCond]
  | reqs ra =>
    cases b with
    | unsat => simp [condAnd, evalCond]
    | reqs rb => simp [condAnd, evalCond, List.all_append]

theorem condAnd_unsat_absorbing (a : Cond) :
    condAnd .unsat a = .unsat ∧ condAnd a .unsat = .unsat := by
  cases a <;> exact ⟨rfl, rfl⟩

/-- Tightening any single field condition can only tighten (never weaken) `condAnd`. -/
theorem condAnd_monotone (a1 a2 b1 b2 : Cond)
    (ha : stricterOrEq a1 a2) (hb : stricterOrEq b1 b2) :
    stricterOrEq (condAnd a1 b1) (condAnd a2 b2) := by
  intro env h
  rw [evalCond_condAnd] at h ⊢
  simp only [Bool.and_eq_true] at h ⊢
  exact ⟨ha env h.1, hb env h.2⟩

/-- Unforgeability: if ANY field in an arbitrary-length struct has `unsat`,
    the entire derived struct condition is `unsat`. -/
theorem condAll_unsat_of_mem (fs : List Cond) (h : .unsat ∈ fs) :
    condAll fs = .unsat := by
  induction fs with
  | nil => cases h
  | cons c cs ih =>
    cases h with
    | head => simp [condAll, condAnd]
    | tail _ hmem =>
      simp [condAll, ih hmem, condAnd_unsat_absorbing]

-- ============================================================================
-- Theorem 5–8: Cross-capability & leaf unforgeability laws (C0 / C1 / C3 / C7)
-- ============================================================================

/-- `deinit` can never be forged into `Copyable` or `EarlyDrop`. -/
theorem deinit_forbids_copyable_and_earlyDrop (body : Cond) :
    applyDeinitGate true .copyable body = .unsat ∧
    applyDeinitGate true .earlyDrop body = .unsat := by
  exact ⟨rfl, rfl⟩

/-- `borrow T` is `Transferable` iff `T` is `Shareable` (and never `Escapable`). -/
theorem borrowT_transferable_iff_shareable (env : Nat → Cap → Bool) (tid : Nat) :
    evalCond env (leafCond (.borrowT tid) .transferable) = env tid .shareable ∧
    evalCond env (leafCond (.borrowT tid) .escapable) = false := by
  simp [leafCond, evalCond]

/-- `Arc<T>` is `Shareable` iff `T` is both `Transferable` and `Shareable`. -/
theorem arcT_shareable_iff_transferable_and_shareable (env : Nat → Cap → Bool) (tid : Nat) :
    evalCond env (leafCond (.arcT tid) .shareable) =
      (env tid .transferable && env tid .shareable) := by
  simp [leafCond, evalCond]

/-- `Weak<T>` always satisfies `EarlyDrop`, `Forgettable`, `ImplicitDrop`
    and never satisfies `Copyable`, `Transferable`, or `Shareable` (C7). -/
theorem weak_leaf_axioms (env : Nat → Cap → Bool) :
    evalCond env (leafCond .weak .earlyDrop) = true ∧
    evalCond env (leafCond .weak .forgettable) = true ∧
    evalCond env (leafCond .weak .implicitDrop) = true ∧
    evalCond env (leafCond .weak .copyable) = false ∧
    evalCond env (leafCond .weak .transferable) = false ∧
    evalCond env (leafCond .weak .shareable) = false := by
  simp [leafCond, evalCond, unconditional]

-- ============================================================================
-- Theorem 9–15: Preorder laws for `stricterOrEq`, bounds, `condAll` append & leaves
-- ============================================================================

theorem stricterOrEq_refl (c : Cond) : stricterOrEq c c :=
  fun _ h => h

theorem stricterOrEq_trans (a b c : Cond)
    (hab : stricterOrEq a b) (hbc : stricterOrEq b c) :
    stricterOrEq a c :=
  fun env h => hbc env (hab env h)

theorem unsat_stricterOrEq_all (c : Cond) : stricterOrEq .unsat c := by
  intro env h
  simp [evalCond] at h

theorem all_stricterOrEq_unconditional (c : Cond) : stricterOrEq c unconditional := by
  intro env _
  rfl

theorem evalCond_condAll_append (env : Nat → Cap → Bool) (a b : List Cond) :
    evalCond env (condAll (a ++ b)) = (evalCond env (condAll a) && evalCond env (condAll b)) := by
  induction a with
  | nil => simp [condAll, unconditional, evalCond]
  | cons x xs ih =>
    simp [condAll, evalCond_condAnd, ih, Bool.and_assoc]

theorem applyDeinitGate_false_noop (cap : Cap) (body : Cond) :
    applyDeinitGate false cap body = body := rfl

theorem scalar_always_satisfied (env : Nat → Cap → Bool) (cap : Cap) :
    evalCond env (leafCond .scalar cap) = true := by
  cases cap <;> rfl

-- ============================================================================
-- Theorem 16–21: Unit laws for `unconditional`, `evalCond` base rules, and `deinit` tightening
-- ============================================================================

theorem condAnd_unconditional_left (c : Cond) :
    condAnd unconditional c = c := by
  cases c <;> rfl

theorem condAnd_unconditional_right (c : Cond) :
    condAnd c unconditional = c := by
  cases c with
  | unsat => rfl
  | reqs rs => simp [condAnd, unconditional]

theorem condAll_nil : condAll [] = unconditional := rfl

theorem evalCond_unconditional (env : Nat → Cap → Bool) :
    evalCond env unconditional = true := rfl

theorem evalCond_unsat (env : Nat → Cap → Bool) :
    evalCond env .unsat = false := rfl

theorem applyDeinitGate_stricterOrEq (hasDeinit : Bool) (cap : Cap) (body : Cond) :
    stricterOrEq (applyDeinitGate hasDeinit cap body) body := by
  unfold applyDeinitGate
  split
  · exact unsat_stricterOrEq_all body
  · exact stricterOrEq_refl body

end V2Kb4CapabilityDerivation
