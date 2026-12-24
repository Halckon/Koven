/-
  V2 Kernel Design-Time Proof — KB3 Single-Ledger Origins, Live Lookup & Multi-Target Join (K20)
  ==============================================================================================
  Models K20 ("one ledger on the owning variable, live lookup through borrow paths") from:
    - docs/proposals/loan-kernel-calculus.md (§18, §22.1, §23.2, §33–§38, §85)
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2 KB2/KB3)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb3AliasPathLiveLookup

/-- Owner-indexed origin ledger: each owner `oid` maps to a finite list of loan IDs. -/
abbrev Ledger := Nat → List Nat

def emptyLedger : Ledger := fun _ => []

/-- Update a single owner's origin set by replacement (used ONLY when `targets.length == 1`
    under direct assignment `*x = e` / `x.f = e`). -/
def replaceOwner (L : Ledger) (oid : Nat) (newOrigins : List Nat) : Ledger :=
  fun k => if k == oid then newOrigins else L k

/-- Conservatively merge `newOrigins` into every owner in `targets` (used by `flows` calls
    and multi-target assignments where `targets.length > 1`). -/
def mergeTargets (L : Ledger) (targets : List Nat) (newOrigins : List Nat) : Ledger :=
  fun k => if k ∈ targets then L k ++ newOrigins else L k

/-- K20 write dispatch: replaces old origins ONLY on direct overwrite of a unique target;
    otherwise merges into all possible targets (never drops old origins). -/
def writeOrigins (isFlowCall : Bool) (L : Ledger) (targets : List Nat) (newOrigins : List Nat) : Ledger :=
  match isFlowCall, targets with
  | false, [single] => replaceOwner L single newOrigins
  | _, _ => mergeTargets L targets newOrigins

/-- K20 live lookup through a borrow alias that may point to any owner in `targets`:
    reads the union of current origins from the owning variables in `L` (no stale copy). -/
def liveLookup (L : Ledger) (targets : List Nat) : List Nat :=
  targets.foldl (fun acc oid => acc ++ L oid) []

/-- K20 caller-liveness rule (§23.2): an origin `lid` flowed into a caller-owned holder
    stays live until function return iff it is present in the caller parameter's ledger. -/
def callerHolderKeepsLive (callerLedger : Ledger) (callerParamOid lid : Nat) : Prop :=
  lid ∈ callerLedger callerParamOid

-- ============================================================================
-- Helper lemmas
-- ============================================================================

theorem mem_foldl_append_acc (targets : List Nat) (L : Ledger) (acc : List Nat) (x : Nat)
    (hx : x ∈ acc) :
    x ∈ targets.foldl (fun a oid => a ++ L oid) acc := by
  induction targets generalizing acc with
  | nil => exact hx
  | cons t ts ih =>
    simp only [List.foldl_cons]
    exact ih (acc ++ L t) (List.mem_append_left (L t) hx)

theorem mem_liveLookup_iff (L : Ledger) (targets : List Nat) (lid : Nat) :
    lid ∈ liveLookup L targets ↔ ∃ oid ∈ targets, lid ∈ L oid := by
  unfold liveLookup
  suffices ∀ acc, lid ∈ targets.foldl (fun a oid => a ++ L oid) acc ↔
      lid ∈ acc ∨ ∃ oid ∈ targets, lid ∈ L oid by
    simpa using this []
  intro acc
  induction targets generalizing acc with
  | nil => simp
  | cons t ts ih =>
    simp only [List.foldl_cons]
    rw [ih (acc ++ L t), List.mem_append]
    constructor
    · intro h
      rcases h with (hacc | ht) | ⟨oid, hmem, hoid⟩
      · exact Or.inl hacc
      · exact Or.inr ⟨t, List.mem_cons_self t ts, ht⟩
      · exact Or.inr ⟨oid, List.mem_cons_of_mem t hmem, hoid⟩
    · intro h
      rcases h with hacc | ⟨oid, hmem, hoid⟩
      · exact Or.inl (Or.inl hacc)
      · cases hmem with
        | head => exact Or.inl (Or.inr hoid)
        | tail _ hmem' => exact Or.inr ⟨oid, hmem', hoid⟩

-- ============================================================================
-- Theorem 1–6: K20 replacement vs conservative merge, target isolation & live lookup
-- ============================================================================

/-- Theorem 1 (§33): Direct overwrite of a unique target `[oid]` replaces old origins
    completely (old origin `oldLid` is released if not in `newOrigins`). -/
theorem unique_direct_overwrite_releases_old (L : Ledger) (oid oldLid : Nat) (newOrigins : List Nat)
    (hnot : oldLid ∉ newOrigins) :
    oldLid ∉ liveLookup (writeOrigins false L [oid] newOrigins) [oid] := by
  rw [mem_liveLookup_iff]
  intro ⟨k, hk, hmem⟩
  simp only [List.mem_singleton] at hk
  subst hk
  simp [writeOrigins, replaceOwner] at hmem
  exact hnot hmem

/-- Theorem 2 (§35–§36): Both `flows` calls (even on a unique target) AND multi-target
    assignments preserve EVERY old origin on every possible target. -/
theorem flow_or_multi_target_preserves_old (isFlow : Bool) (L : Ledger)
    (targets : List Nat) (newOrigins : List Nat) (oid oldLid : Nat)
    (hnonuniq : isFlow = true ∨ targets.length ≠ 1)
    (htgt : oid ∈ targets) (hold : oldLid ∈ L oid) :
    oldLid ∈ liveLookup (writeOrigins isFlow L targets newOrigins) targets := by
  rw [mem_liveLookup_iff]
  refine ⟨oid, htgt, ?_⟩
  cases isFlow with
  | true =>
    simp [writeOrigins, mergeTargets, htgt, hold]
  | false =>
    rcases hnonuniq with h | hlen
    · cases h
    · cases targets with
      | nil => cases htgt
      | cons t ts =>
        cases ts with
        | nil => simp at hlen
        | cons t2 ts2 =>
          simp [writeOrigins, mergeTargets, htgt, hold]

/-- Theorem 3 (§37): A `flows` call targeting `targets` NEVER pollutes an unrelated owner
    `other ∉ targets` (preserving branch/owner isolation). -/
theorem flow_never_pollutes_untargeted_owner (isFlow : Bool) (L : Ledger)
    (targets : List Nat) (newOrigins : List Nat) (other : Nat) (hnot : other ∉ targets) :
    writeOrigins isFlow L targets newOrigins other = L other := by
  cases isFlow with
  | true =>
    simp [writeOrigins, mergeTargets, hnot]
  | false =>
    cases targets with
    | nil => simp [writeOrigins, mergeTargets, hnot]
    | cons t ts =>
      cases ts with
      | nil =>
        have hne : (other == t) = false := beq_false_of_ne (fun h => hnot (by simp [h]))
        simp [writeOrigins, replaceOwner, hne]
      | cons t2 ts2 =>
        simp [writeOrigins, mergeTargets, hnot]

/-- Theorem 4 (§22.1 / §85): After flowing `newLid` into any target `oid ∈ targets`,
    live lookup through any alias pointing to `targets` immediately observes `newLid`
    (no stale-copy omission). -/
theorem liveLookup_observes_new_flow (isFlow : Bool) (L : Ledger)
    (targets : List Nat) (newOrigins : List Nat) (oid newLid : Nat)
    (htgt : oid ∈ targets) (hnew : newLid ∈ newOrigins) :
    newLid ∈ liveLookup (writeOrigins isFlow L targets newOrigins) targets := by
  rw [mem_liveLookup_iff]
  refine ⟨oid, htgt, ?_⟩
  cases isFlow with
  | true => simp [writeOrigins, mergeTargets, htgt, hnew]
  | false =>
    cases targets with
    | nil => cases htgt
    | cons t ts =>
      cases ts with
      | nil =>
        simp only [List.mem_singleton] at htgt
        subst htgt
        simp [writeOrigins, replaceOwner, hnew]
      | cons t2 ts2 =>
        simp [writeOrigins, mergeTargets, htgt, hnew]

/-- Theorem 5 (§23.2 K20 Liveness): Flowing `newLid` into caller parameter `paramOid`
    keeps `newLid` live in the caller holder until return. -/
theorem caller_flow_keeps_origin_live (L : Ledger) (paramOid newLid : Nat)
    (newOrigins : List Nat) (hnew : newLid ∈ newOrigins) :
    callerHolderKeepsLive (writeOrigins true L [paramOid] newOrigins) paramOid newLid := by
  simp [callerHolderKeepsLive, writeOrigins, mergeTargets, hnew]

-- ============================================================================
-- Theorem 6–11: Empty ledger, singleton lookup, target monotonicity & owner update
-- ============================================================================

theorem liveLookup_nil_targets (L : Ledger) :
    liveLookup L [] = [] := rfl

theorem liveLookup_singleton (L : Ledger) (oid : Nat) :
    liveLookup L [oid] = L oid := by
  simp [liveLookup]

theorem emptyLedger_liveLookup_none (targets : List Nat) (lid : Nat) :
    lid ∉ liveLookup emptyLedger targets := by
  rw [mem_liveLookup_iff]
  intro ⟨_, _, hmem⟩
  simp [emptyLedger] at hmem

theorem liveLookup_mono_targets (L : Ledger) (t1 t2 : List Nat)
    (hsub : ∀ oid ∈ t1, oid ∈ t2) (lid : Nat)
    (hmem : lid ∈ liveLookup L t1) :
    lid ∈ liveLookup L t2 := by
  rw [mem_liveLookup_iff] at hmem ⊢
  rcases hmem with ⟨oid, hoid, hlid⟩
  exact ⟨oid, hsub oid hoid, hlid⟩

theorem replaceOwner_self (L : Ledger) (oid : Nat) (newOrigins : List Nat) :
    replaceOwner L oid newOrigins oid = newOrigins := by
  simp [replaceOwner]

theorem replaceOwner_other (L : Ledger) (oid k : Nat) (newOrigins : List Nat)
    (hne : k ≠ oid) :
    replaceOwner L oid newOrigins k = L k := by
  have hb : (k == oid) = false := beq_false_of_ne hne
  simp [replaceOwner, hb]

-- ============================================================================
-- Theorem 12–17: Empty ledger, idempotent replace, target merge & append lookup
-- ============================================================================

theorem emptyLedger_apply_nil (oid : Nat) :
    emptyLedger oid = [] := rfl

theorem replaceOwner_idempotent (L : Ledger) (oid : Nat) (a b : List Nat) :
    replaceOwner (replaceOwner L oid a) oid b = replaceOwner L oid b := by
  funext k
  unfold replaceOwner
  by_cases h : (k == oid) = true <;> simp [h]

theorem mergeTargets_nil_targets (L : Ledger) (newOrigins : List Nat) :
    mergeTargets L [] newOrigins = L := by
  funext k
  simp [mergeTargets]

theorem mergeTargets_preserves_existing (L : Ledger) (targets : List Nat)
    (newOrigins : List Nat) (oid oldLid : Nat)
    (htgt : oid ∈ targets) (hold : oldLid ∈ L oid) :
    oldLid ∈ mergeTargets L targets newOrigins oid := by
  simp [mergeTargets, htgt, hold]

theorem writeOrigins_flow_single_preserves_existing (L : Ledger) (oid oldLid : Nat)
    (newOrigins : List Nat) (hold : oldLid ∈ L oid) :
    oldLid ∈ writeOrigins true L [oid] newOrigins oid := by
  simp [writeOrigins, mergeTargets, hold]

theorem mem_liveLookup_append_iff (L : Ledger) (t1 t2 : List Nat) (lid : Nat) :
    lid ∈ liveLookup L (t1 ++ t2) ↔ lid ∈ liveLookup L t1 ∨ lid ∈ liveLookup L t2 := by
  simp only [mem_liveLookup_iff, List.mem_append]
  constructor
  · rintro ⟨oid, h1 | h2, hmem⟩
    · exact Or.inl ⟨oid, h1, hmem⟩
    · exact Or.inr ⟨oid, h2, hmem⟩
  · rintro (⟨oid, h1, hmem⟩ | ⟨oid, h2, hmem⟩)
    · exact ⟨oid, Or.inl h1, hmem⟩
    · exact ⟨oid, Or.inr h2, hmem⟩

end V2Kb3AliasPathLiveLookup
