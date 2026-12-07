/-
  V2 Kernel Design-Time Proof — KB4 Fixed-Point Convergence & T5 Origin Monotonicity
  ==================================================================================
  Models:
    1. KB4 greatest-fixed-point capability derivation over `N` declaration-capability
       flags (`List Bool` starting from all `true`, tightening only `true → false`):
       proves termination in at most `N` tightening steps (for `D` decls × 7 caps = `7 * D`).
    2. T5 origin/cleanup analysis monotonicity from `offline-kernel-formal-verification.md`:
       `(holders, sites, alwaysOwned)` under bounded universe `(maxH, maxS)` only grows
       `holders`/`sites` and only flips `alwaysOwned` from `true → false`, strictly
       decreasing potential on every change and guaranteeing termination.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb4FixedPoint

/-- Count of `true` flags remaining in a capability table (greatest-fixed-point potential). -/
def trueCount : List Bool → Nat
  | [] => 0
  | true :: bs => 1 + trueCount bs
  | false :: bs => trueCount bs

/-- Monotone tightening relation `a ≥ b` (each flag only moves `true → false`). -/
def tightened : List Bool → List Bool → Prop
  | [], [] => True
  | true :: as, _ :: bs => tightened as bs
  | false :: as, false :: bs => tightened as bs
  | _, _ => False

/-- Strict tightening trace of length `n`: each step tightens and strictly changes the table. -/
inductive TightenTrace : Nat → List Bool → List Bool → Prop where
  | nil (s : List Bool) : TightenTrace 0 s s
  | step {n : Nat} {s0 s1 s2 : List Bool} :
      tightened s0 s1 → s1 ≠ s0 → TightenTrace n s1 s2 → TightenTrace (n + 1) s0 s2

/-- T5 origin/cleanup summary state under bounded `(maxH, maxS)`. -/
structure OriginSummary where
  holders : Nat
  sites : Nat
  alwaysOwned : Bool
  deriving DecidableEq, Repr

/-- T5 monotone merge order: `holders` non-decreasing, `sites` non-decreasing,
    `alwaysOwned` only flips `true → false`. -/
def originStep (a b : OriginSummary) : Prop :=
  a.holders ≤ b.holders ∧
  a.sites ≤ b.sites ∧
  (b.alwaysOwned = true → a.alwaysOwned = true)

/-- Remaining upward steps for an `OriginSummary` within bounds `(maxH, maxS)`. -/
def originPot (maxH maxS : Nat) (s : OriginSummary) : Nat :=
  (maxH - s.holders) + (maxS - s.sites) + (if s.alwaysOwned then 1 else 0)

def originBounded (maxH maxS : Nat) (s : OriginSummary) : Prop :=
  s.holders ≤ maxH ∧ s.sites ≤ maxS

-- ============================================================================
-- Theorem 1–4: KB4 greatest-fixed-point termination in at most `N` steps
-- ============================================================================

theorem trueCount_replicate_true (n : Nat) :
    trueCount (List.replicate n true) = n := by
  induction n with
  | zero => rfl
  | succ k ih =>
    simp only [List.replicate_succ, trueCount, ih]
    omega

theorem trueCount_tightened_le (a b : List Bool) (h : tightened a b) :
    trueCount b ≤ trueCount a := by
  induction a generalizing b with
  | nil =>
    cases b with
    | nil => exact Nat.le_refl 0
    | cons _ _ => cases h
  | cons x xs ih =>
    cases b with
    | nil => cases x <;> cases h
    | cons y ys =>
      cases x <;> cases y
      · exact ih ys h
      · cases h
      · have hle := ih ys h
        simp only [trueCount]
        omega
      · have hle := ih ys h
        simp only [trueCount]
        omega

theorem trueCount_tightened_lt_of_ne (a b : List Bool) (h : tightened a b) (hne : b ≠ a) :
    trueCount b < trueCount a := by
  induction a generalizing b with
  | nil =>
    cases b with
    | nil => exact absurd rfl hne
    | cons _ _ => cases h
  | cons x xs ih =>
    cases b with
    | nil => cases x <;> cases h
    | cons y ys =>
      cases x <;> cases y
      · have hys : ys ≠ xs := fun heq => hne (by simp [heq])
        exact ih ys h hys
      · cases h
      · have hle := trueCount_tightened_le xs ys h
        simp only [trueCount]
        omega
      · have hys : ys ≠ xs := fun heq => hne (by simp [heq])
        have hlt := ih ys h hys
        simp only [trueCount]
        omega

/-- KB4 Fixed-Point Convergence Bound: Any strict tightening sequence starting from
    `D` declarations × `7` capabilities terminates in at most `7 * D` iterations. -/
theorem kb4_gfp_terminates_within_bound (n : Nat) (s0 sEnd : List Bool)
    (ht : TightenTrace n s0 sEnd) :
    n ≤ trueCount s0 := by
  induction ht with
  | nil s => exact Nat.zero_le _
  | step htight hne _ ih =>
    have hlt := trueCount_tightened_lt_of_ne _ _ htight hne
    omega

theorem kb4_gfp_decl_bound (D n : Nat) (sEnd : List Bool)
    (ht : TightenTrace n (List.replicate (7 * D) true) sEnd) :
    n ≤ 7 * D := by
  have h := kb4_gfp_terminates_within_bound n (List.replicate (7 * D) true) sEnd ht
  rw [trueCount_replicate_true] at h
  exact h

-- ============================================================================
-- Theorem 5–6: T5 origin/cleanup monotone merge strictly decreases potential
-- ============================================================================

theorem t5_origin_pot_le (maxH maxS : Nat) (a b : OriginSummary)
    (hb : originBounded maxH maxS b) (hstep : originStep a b) :
    originPot maxH maxS b ≤ originPot maxH maxS a := by
  rcases hstep with ⟨hh, hs, ha⟩
  rcases hb with ⟨hbh, hbs⟩
  unfold originPot
  cases ha1 : a.alwaysOwned <;> cases hb1 : b.alwaysOwned <;> simp_all <;> omega

theorem t5_origin_pot_strict_decrease (maxH maxS : Nat) (a b : OriginSummary)
    (hb : originBounded maxH maxS b) (hstep : originStep a b) (hne : b ≠ a) :
    originPot maxH maxS b < originPot maxH maxS a := by
  rcases hstep with ⟨hh, hs, ha⟩
  rcases hb with ⟨hbh, hbs⟩
  unfold originPot
  cases a with
  | mk ah as_ ao =>
    cases b with
    | mk bh bs_ bo =>
      simp only at hh hs ha hbh hbs hne ⊢
      cases ao <;> cases bo <;> simp_all
      · by_cases h1 : ah = bh
        · by_cases h2 : as_ = bs_
          · subst h1; subst h2; exact absurd rfl (hne rfl)
          · omega
        · omega
      · omega
      · by_cases h1 : ah = bh
        · by_cases h2 : as_ = bs_
          · subst h1; subst h2; exact absurd rfl (hne rfl)
          · omega
        · omega

end V2Kb4FixedPoint
