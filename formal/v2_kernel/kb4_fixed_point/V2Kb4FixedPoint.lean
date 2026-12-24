/-
  V2 Kernel Design-Time Proof — KB4 Generic Fixed-Point Convergence & T5 Origin Monotonicity
  ==========================================================================================
  Models:
    1. KB4 greatest-fixed-point capability derivation over `D` declarations × `7` capabilities,
       where each declaration has at most `P` type parameters. Each `(decl, cap)` condition is
       either `unsat` (potential `0`) or a requirement set with `missingReqs ≤ 7 * P` remaining
       `(typeParam, Cap)` requirements not yet added (potential `1 + missingReqs`).
       Proves termination in at most `7 * D * (1 + 7 * P)` strict tightening steps
       (specializing to `7 * D` when `P = 0` for non-generic declarations).
    2. T5 origin/cleanup analysis monotonicity from `offline-kernel-formal-verification.md`:
       `(holders, sites, alwaysOwned)` under bounded universe `(maxH, maxS)` only grows
       `holders`/`sites` and only flips `alwaysOwned` from `true → false`, strictly
       decreasing potential on every change and guaranteeing termination.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb4FixedPoint

/-- Abstract state of one `(decl, cap)` entry in the generic KB4 fixed-point table:
    - `unsat = true` means unsatisfiable (bottom; potential 0).
    - `unsat = false` means satisfiable subject to a requirement set; `missingReqs` is the
      number of `(typeParam, Cap)` requirements NOT yet added (at most `7 * P`). -/
structure CondEntry where
  unsat : Bool
  missingReqs : Nat
  deriving DecidableEq, Repr

/-- Remaining strict tightening steps for one `(decl, cap)` entry:
    0 if `unsat`, else `1 + missingReqs` (1 step to reach `unsat` + `missingReqs` requirement additions). -/
def entryPot (e : CondEntry) : Nat :=
  if e.unsat then 0 else 1 + e.missingReqs

/-- Total remaining strict tightening potential across a capability condition table. -/
def tablePot : List CondEntry → Nat
  | [] => 0
  | e :: es => entryPot e + tablePot es

/-- Monotone tightening order on a single `(decl, cap)` entry:
    - `unsat` stays `unsat` (with canonical `missingReqs = 0`),
    - satisfiable may transition to `unsat`, OR stay satisfiable with `missingReqs` non-increasing
      (i.e. requirement set only grows). -/
def entryTightened (a b : CondEntry) : Prop :=
  match a.unsat, b.unsat with
  | true, true => b.missingReqs = a.missingReqs
  | true, false => False
  | false, true => True
  | false, false => b.missingReqs ≤ a.missingReqs

/-- Pointwise monotone tightening across the full `(decl, cap)` table. -/
def tableTightened : List CondEntry → List CondEntry → Prop
  | [], [] => True
  | a :: as, b :: bs => entryTightened a b ∧ tableTightened as bs
  | _, _ => False

/-- Strict tightening trace of length `n`: each step tightens and strictly changes the table. -/
inductive TightenTrace : Nat → List CondEntry → List CondEntry → Prop where
  | nil (s : List CondEntry) : TightenTrace 0 s s
  | step {n : Nat} {s0 s1 s2 : List CondEntry} :
      tableTightened s0 s1 → s1 ≠ s0 → TightenTrace n s1 s2 → TightenTrace (n + 1) s0 s2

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
-- Theorem 1–5: KB4 generic greatest-fixed-point termination bound `7 * D * (1 + 7 * P)`
-- ============================================================================

theorem tablePot_replicate (n : Nat) (e : CondEntry) :
    tablePot (List.replicate n e) = n * entryPot e := by
  induction n with
  | zero => simp [tablePot]
  | succ k ih =>
    simp only [List.replicate_succ, tablePot, ih, Nat.succ_mul]
    omega

theorem entryPot_tightened_le (a b : CondEntry) (h : entryTightened a b) :
    entryPot b ≤ entryPot a := by
  cases a with
  | mk au am =>
    cases b with
    | mk bu bm =>
      cases au <;> cases bu <;> simp [entryTightened, entryPot] at h ⊢ <;> omega

theorem entryPot_tightened_lt_of_ne (a b : CondEntry) (h : entryTightened a b) (hne : b ≠ a) :
    entryPot b < entryPot a := by
  cases a with
  | mk au am =>
    cases b with
    | mk bu bm =>
      cases au <;> cases bu <;> simp [entryTightened, entryPot] at h ⊢
      · by_cases hm : bm = am
        · subst hm; exact absurd rfl hne
        · omega
      · omega
      · subst h; exact absurd rfl hne

theorem tablePot_tightened_le (a b : List CondEntry) (h : tableTightened a b) :
    tablePot b ≤ tablePot a := by
  induction a generalizing b with
  | nil =>
    cases b with
    | nil => exact Nat.le_refl 0
    | cons _ _ => cases h
  | cons x xs ih =>
    cases b with
    | nil => cases h
    | cons y ys =>
      have h1 := entryPot_tightened_le x y h.1
      have h2 := ih ys h.2
      simp only [tablePot]
      omega

theorem tablePot_tightened_lt_of_ne (a b : List CondEntry) (h : tableTightened a b) (hne : b ≠ a) :
    tablePot b < tablePot a := by
  induction a generalizing b with
  | nil =>
    cases b with
    | nil => exact absurd rfl hne
    | cons _ _ => cases h
  | cons x xs ih =>
    cases b with
    | nil => cases h
    | cons y ys =>
      simp only [tablePot]
      by_cases hxy : y = x
      · subst hxy
        have hys : ys ≠ xs := fun heq => hne (by simp [heq])
        have hlt := ih ys h.2 hys
        omega
      · have hlt := entryPot_tightened_lt_of_ne x y h.1 hxy
        have hle := tablePot_tightened_le xs ys h.2
        omega

/-- KB4 Generic Fixed-Point Convergence Bound: Any strict tightening trace terminates
    in at most `tablePot s0` steps. -/
theorem kb4_gfp_terminates_within_bound (n : Nat) (s0 sEnd : List CondEntry)
    (ht : TightenTrace n s0 sEnd) :
    n ≤ tablePot s0 := by
  induction ht with
  | nil s => exact Nat.zero_le _
  | step htight hne _ ih =>
    have hlt := tablePot_tightened_lt_of_ne _ _ htight hne
    omega

/-- For `D` declarations × `7` capabilities with at most `P` type parameters per declaration
    (so each entry starts unconditional with `7 * P` unadded `(param, cap)` requirements),
    any strict tightening trace terminates in at most `7 * D * (1 + 7 * P)` iterations. -/
theorem kb4_gfp_generic_decl_bound (D P n : Nat) (sEnd : List CondEntry)
    (ht : TightenTrace n (List.replicate (7 * D) { unsat := false, missingReqs := 7 * P }) sEnd) :
    n ≤ 7 * D * (1 + 7 * P) := by
  have h := kb4_gfp_terminates_within_bound n _ sEnd ht
  rw [tablePot_replicate] at h
  simpa [entryPot] using h

-- ============================================================================
-- Theorem 6–7: T5 origin/cleanup monotone merge strictly decreases potential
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

/-- Project a resource map at a fixed (owner, construction site).
    A missing key is distinct from an owner holding only other sites.
    The two bits are membership of this site and the owner's always_owned. -/
abbrev OwnerSite := Option (Bool × Bool)

/-- uniform::merge inserts a new key with a missing predecessor. For existing
    keys Origins::merge_predecessor unions sites and intersects ownership. -/
def mergeSite : OwnerSite → OwnerSite → OwnerSite
  | none, none => none
  | some (s, _), none | none, some (s, _) => some (s, false)
  | some (s, a), some (t, b) => some (s || t, a && b)

def siteSummary : OwnerSite → OriginSummary
  | none => ⟨0, 0, false⟩
  | some (s, a) => ⟨1, if s then 1 else 0, a⟩

/-- Exact key/site union and ownership intersection, including missing keys. -/
theorem t5_merge_site_facts (a b : OwnerSite) :
    let x := siteSummary a
    let y := siteSummary b
    let z := siteSummary (mergeSite a b)
    z.holders = max x.holders y.holders ∧
    z.sites = max x.sites y.sites ∧
    z.alwaysOwned = (x.alwaysOwned && y.alwaysOwned) := by
  rcases a with _ | ⟨_ | _, _ | _⟩ <;> rcases b with _ | ⟨_ | _, _ | _⟩ <;> decide

private theorem site_change_lt (a b : OwnerSite) (hne : mergeSite a b ≠ a) :
    originPot 1 1 (siteSummary (mergeSite a b)) < originPot 1 1 (siteSummary a) := by
  apply t5_origin_pot_strict_decrease
  · generalize mergeSite a b = x
    rcases x with _ | ⟨_ | _, _⟩ <;> simp [originBounded, siteSummary]
  · rcases t5_merge_site_facts a b with ⟨hk, hs, ha⟩
    unfold originStep
    rw [hk, hs, ha, Bool.and_eq_true]
    exact ⟨Nat.le_max_left _ _, Nat.le_max_left _ _, And.left⟩
  · intro heq
    apply hne
    generalize mergeSite a b = x at *
    rcases a with _ | ⟨_ | _, _⟩ <;> rcases x with _ | ⟨_ | _, _⟩ <;>
      simp_all [siteSummary]

/-- Enumerate all (owner, site) pairs over a fixed finite input in the same
    order on both sides. Repeating the owner bits yields a conservative rank. -/
def mapPot : List OwnerSite → Nat
  | [] => 0
  | x :: xs => originPot 1 1 (siteSummary x) + mapPot xs

theorem t5_map_merge_strict (xs ys : List OwnerSite) (hlen : xs.length = ys.length)
    (hne : List.zipWith mergeSite xs ys ≠ xs) :
    mapPot (List.zipWith mergeSite xs ys) < mapPot xs := by
  induction xs generalizing ys with
  | nil => simp at hne
  | cons x xs ih =>
    cases ys with
    | nil => cases hlen
    | cons y ys =>
      simp only [List.length_cons, Nat.succ.injEq] at hlen
      simp only [List.zipWith, mapPot] at hne ⊢
      by_cases hh : mergeSite x y = x
      · rw [hh] at hne ⊢
        exact Nat.add_lt_add_left (ih ys hlen (fun h => hne (by rw [h]))) _
      · have hlt := site_change_lt x y hh
        by_cases ht : List.zipWith mergeSite xs ys = xs
        · rw [ht]
          omega
        · have := ih ys hlen ht
          omega

-- ============================================================================
-- Theorem 8–16: Preorder laws, non-generic `7 * D` specialization & `mergeSite` algebra
-- ============================================================================

theorem entryTightened_refl (a : CondEntry) : entryTightened a a := by
  cases a with
  | mk u m =>
    cases u <;> simp [entryTightened]

theorem entryTightened_trans (a b c : CondEntry)
    (hab : entryTightened a b) (hbc : entryTightened b c) :
    entryTightened a c := by
  cases a with
  | mk au am =>
    cases b with
    | mk bu bm =>
      cases c with
      | mk cu cm =>
        cases au <;> cases bu <;> cases cu <;> simp [entryTightened] at hab hbc ⊢ <;> omega

theorem tableTightened_refl (t : List CondEntry) : tableTightened t t := by
  induction t with
  | nil => trivial
  | cons x xs ih => exact ⟨entryTightened_refl x, ih⟩

theorem tableTightened_trans (a b c : List CondEntry)
    (hab : tableTightened a b) (hbc : tableTightened b c) :
    tableTightened a c := by
  induction a generalizing b c with
  | nil =>
    cases b with
    | nil =>
      cases c with
      | nil => trivial
      | cons _ _ => cases hbc
    | cons _ _ => cases hab
  | cons x xs ih =>
    cases b with
    | nil => cases hab
    | cons y ys =>
      cases c with
      | nil => cases hbc
      | cons z zs =>
        exact ⟨entryTightened_trans x y z hab.1 hbc.1, ih ys zs hab.2 hbc.2⟩

theorem kb4_gfp_non_generic_decl_bound (D n : Nat) (sEnd : List CondEntry)
    (ht : TightenTrace n (List.replicate (7 * D) { unsat := false, missingReqs := 0 }) sEnd) :
    n ≤ 7 * D := by
  have h := kb4_gfp_generic_decl_bound D 0 n sEnd (by simpa using ht)
  simpa using h

theorem originStep_refl (a : OriginSummary) : originStep a a :=
  ⟨Nat.le_refl _, Nat.le_refl _, id⟩

theorem originStep_trans (a b c : OriginSummary)
    (hab : originStep a b) (hbc : originStep b c) :
    originStep a c :=
  ⟨Nat.le_trans hab.1 hbc.1, Nat.le_trans hab.2.1 hbc.2.1, fun h => hab.2.2 (hbc.2.2 h)⟩

theorem mergeSite_comm (a b : OwnerSite) : mergeSite a b = mergeSite b a := by
  rcases a with _ | ⟨_ | _, _ | _⟩ <;> rcases b with _ | ⟨_ | _, _ | _⟩ <;> rfl

theorem mergeSite_idem (a : OwnerSite) : mergeSite a a = a := by
  rcases a with _ | ⟨_ | _, _ | _⟩ <;> rfl

-- ============================================================================
-- Theorem 17–22: Potential helpers, `mergeSite` unit & zero-potential characterization
-- ============================================================================

theorem entryPot_unsat_zero (m : Nat) :
    entryPot { unsat := true, missingReqs := m } = 0 := rfl

theorem entryPot_sat_pos (m : Nat) :
    0 < entryPot { unsat := false, missingReqs := m } := by
  simp [entryPot]
  omega

theorem tablePot_nil :
    tablePot [] = 0 := rfl

theorem tablePot_append (a b : List CondEntry) :
    tablePot (a ++ b) = tablePot a + tablePot b := by
  induction a with
  | nil => simp [tablePot]
  | cons x xs ih =>
    change entryPot x + tablePot (xs ++ b) = (entryPot x + tablePot xs) + tablePot b
    rw [ih]
    omega

theorem mergeSite_none_none :
    mergeSite none none = none := rfl

theorem originPot_bounded_zero_iff (maxH maxS : Nat) (s : OriginSummary)
    (hb : originBounded maxH maxS s) :
    originPot maxH maxS s = 0 ↔ s.holders = maxH ∧ s.sites = maxS ∧ s.alwaysOwned = false := by
  rcases hb with ⟨hh, hs⟩
  unfold originPot
  cases ha : s.alwaysOwned <;> simp [ha] <;> omega

end V2Kb4FixedPoint
