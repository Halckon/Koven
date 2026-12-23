/-
  V2 Kernel Design-Time Proof — CFG Worklist Termination (T1 + T2)
  ================================================================
  Models multi-slot block entry merging and worklist termination from:
    - docs/proposals/offline-kernel-formal-verification.md (T1, T2)
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2)

  Bounds strict entry updates in the dual-table model and queue pops with
  held borrows (values + storage + held = 2S + H slots per block). Transfer
  functions need not be monotone.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2CfgWorklistTermination

/-- Three-valued slot availability (Empty / Present / Maybe). -/
inductive SlotVal where
  | empty
  | present
  | maybe
  deriving DecidableEq, Repr

/-- Join of two slot states (`empty ⊔ present = maybe`, `maybe` is top). -/
def mergeSlot : SlotVal → SlotVal → SlotVal
  | .empty, .empty => .empty
  | .present, .present => .present
  | _, _ => .maybe

/-- Pointwise merge of two slot vectors. -/
def mergeSlots : List SlotVal → List SlotVal → List SlotVal
  | [], _ => []
  | _, [] => []
  | a :: as, b :: bs => mergeSlot a b :: mergeSlots as bs

/-- Remaining upward steps for a single slot: 1 if not yet `maybe`, 0 if `maybe`. -/
def slotPot : SlotVal → Nat
  | .empty => 1
  | .present => 1
  | .maybe => 0

/-- Sum of remaining upward steps across a slot vector. -/
def slotsPot : List SlotVal → Nat
  | [] => 0
  | s :: ss => slotPot s + slotsPot ss

/-- Block entry state: `none` = unvisited; `some slots` = visited with `slots`.
    For a block with `W` slots (e.g. `W = 2 * S`), `none` has potential `1 + W`,
    and `some slots` has potential `slotsPot slots`. -/
def blockPot (W : Nat) : Option (List SlotVal) → Nat
  | none => 1 + W
  | some slots => slotsPot slots

/-- Total potential of all block entries in the CFG. -/
def cfgPot (W : Nat) : List (Option (List SlotVal)) → Nat
  | [] => 0
  | b :: bs => blockPot W b + cfgPot W bs

/-- A single worklist update at block index `i` with incoming slot vector `inc` of length `W`. -/
def updateBlock (inc : List SlotVal) : Option (List SlotVal) → Option (List SlotVal)
  | none => some inc
  | some cur => some (mergeSlots cur inc)

/-- Update block `idx` in a CFG entry table. -/
def updateCfg (idx : Nat) (inc : List SlotVal) :
    List (Option (List SlotVal)) → List (Option (List SlotVal))
  | [] => []
  | b :: bs =>
    match idx with
    | 0 => updateBlock inc b :: bs
    | k + 1 => b :: updateCfg k inc bs

/-- Well-formedness: every visited block has slot vector length `W`. -/
def wfCfg (W : Nat) (cfg : List (Option (List SlotVal))) : Prop :=
  ∀ b ∈ cfg, ∀ slots, b = some slots → slots.length = W

/-- A valid worklist step updates some block `idx < cfg.length` with `inc.length = W`
    such that the block's entry actually changes. -/
def validStep (W : Nat) (cfg cfg' : List (Option (List SlotVal))) : Prop :=
  ∃ idx inc,
    idx < cfg.length ∧
    inc.length = W ∧
    cfg' = updateCfg idx inc cfg ∧
    cfg' ≠ cfg

-- ============================================================================
-- Lemma 1–4: Slot & vector potential bounds
-- ============================================================================

theorem mergeSlot_comm (a b : SlotVal) : mergeSlot a b = mergeSlot b a := by
  cases a <;> cases b <;> rfl

theorem mergeSlot_idem (a : SlotVal) : mergeSlot a a = a := by
  cases a <;> rfl

theorem slotsPot_le_length (ss : List SlotVal) : slotsPot ss ≤ ss.length := by
  induction ss with
  | nil => simp [slotsPot]
  | cons s ss ih =>
    cases s <;> simp [slotsPot, slotPot] <;> omega

theorem slotPot_merge_le (a b : SlotVal) : slotPot (mergeSlot a b) ≤ slotPot a := by
  cases a <;> cases b <;> decide

theorem slotPot_merge_lt_of_ne (a b : SlotVal) (hne : mergeSlot a b ≠ a) :
    slotPot (mergeSlot a b) < slotPot a := by
  cases a <;> cases b <;> simp [mergeSlot, slotPot] at hne ⊢

theorem slotsPot_merge_le (a b : List SlotVal) (hlen : a.length = b.length) :
    slotsPot (mergeSlots a b) ≤ slotsPot a := by
  induction a generalizing b with
  | nil => simp [mergeSlots, slotsPot]
  | cons x xs ih =>
    cases b with
    | nil => cases hlen
    | cons y ys =>
      simp only [List.length_cons, Nat.succ.injEq] at hlen
      simp only [mergeSlots, slotsPot]
      have h1 := slotPot_merge_le x y
      have h2 := ih ys hlen
      omega

theorem slotsPot_merge_lt_of_ne (a b : List SlotVal) (hlen : a.length = b.length)
    (hne : mergeSlots a b ≠ a) :
    slotsPot (mergeSlots a b) < slotsPot a := by
  induction a generalizing b with
  | nil => simp [mergeSlots] at hne
  | cons x xs ih =>
    cases b with
    | nil => cases hlen
    | cons y ys =>
      simp only [List.length_cons, Nat.succ.injEq] at hlen
      simp only [mergeSlots, slotsPot]
      by_cases hx : mergeSlot x y = x
      · have hxs : mergeSlots xs ys ≠ xs := by
          intro heq
          apply hne
          simp [mergeSlots, hx, heq]
        have hlt := ih ys hlen hxs
        have hle := slotPot_merge_le x y
        omega
      · have hlt := slotPot_merge_lt_of_ne x y hx
        have hle := slotsPot_merge_le xs ys hlen
        omega

-- ============================================================================
-- Theorem 5–6: Strict potential decrease on every changing CFG worklist step
-- ============================================================================

theorem blockPot_update_lt_of_ne (W : Nat) (b : Option (List SlotVal)) (inc : List SlotVal)
    (hinc : inc.length = W)
    (hb : ∀ s, b = some s → s.length = W)
    (hne : updateBlock inc b ≠ b) :
    blockPot W (updateBlock inc b) < blockPot W b := by
  cases b with
  | none =>
    simp only [updateBlock, blockPot]
    have hle := slotsPot_le_length inc
    omega
  | some cur =>
    simp only [updateBlock, blockPot]
    have hcur : cur.length = W := hb cur rfl
    have hneq : mergeSlots cur inc ≠ cur := by
      intro heq
      apply hne
      simp [updateBlock, heq]
    exact slotsPot_merge_lt_of_ne cur inc (by omega) hneq

theorem cfgPot_update_lt_of_ne (W idx : Nat) (inc : List SlotVal)
    (cfg : List (Option (List SlotVal)))
    (hinc : inc.length = W)
    (hwf : wfCfg W cfg)
    (hne : updateCfg idx inc cfg ≠ cfg) :
    cfgPot W (updateCfg idx inc cfg) < cfgPot W cfg := by
  induction cfg generalizing idx with
  | nil => simp [updateCfg] at hne
  | cons b bs ih =>
    cases idx with
    | zero =>
      simp only [updateCfg, cfgPot]
      have hbne : updateBlock inc b ≠ b := by
        intro heq
        apply hne
        simp [updateCfg, heq]
      have hbwf : ∀ s, b = some s → s.length = W := fun s hs => hwf b (List.mem_cons_self b bs) s hs
      have hlt := blockPot_update_lt_of_ne W b inc hinc hbwf hbne
      omega
    | succ k =>
      simp only [updateCfg, cfgPot]
      have hbsne : updateCfg k inc bs ≠ bs := by
        intro heq
        apply hne
        simp [updateCfg, heq]
      have hbswf : wfCfg W bs := fun x hx s hs => hwf x (List.mem_cons_of_mem b hx) s hs
      have hlt := ih k hbswf hbsne
      omega

theorem mergeSlots_length (a b : List SlotVal) (hlen : a.length = b.length) :
    (mergeSlots a b).length = a.length := by
  induction a generalizing b with
  | nil => simp [mergeSlots]
  | cons x xs ih =>
    cases b with
    | nil => cases hlen
    | cons y ys =>
      simp only [List.length_cons, Nat.succ.injEq] at hlen
      simp [mergeSlots, ih ys hlen]

theorem updateCfg_preserves_wf (W idx : Nat) (inc : List SlotVal)
    (cfg : List (Option (List SlotVal)))
    (hinc : inc.length = W)
    (hwf : wfCfg W cfg) :
    wfCfg W (updateCfg idx inc cfg) := by
  induction cfg generalizing idx with
  | nil =>
    intro b hb
    simp [updateCfg] at hb
  | cons b bs ih =>
    cases idx with
    | zero =>
      intro x hx s hs
      simp only [updateCfg, List.mem_cons] at hx
      cases hx with
      | inl hxeq =>
        subst hxeq
        cases b with
        | none =>
          simp [updateBlock] at hs
          subst hs
          exact hinc
        | some cur =>
          simp [updateBlock] at hs
          subst hs
          have hcur := hwf (some cur) (List.mem_cons_self _ _) cur rfl
          rw [mergeSlots_length cur inc (by omega), hcur]
      | inr hxmem =>
        exact hwf x (List.mem_cons_of_mem b hxmem) s hs
    | succ k =>
      intro x hx s hs
      simp only [updateCfg, List.mem_cons] at hx
      cases hx with
      | inl hxeq =>
        subst hxeq
        exact hwf x (List.mem_cons_self _ _) s hs
      | inr hxmem =>
        have hbswf : wfCfg W bs := fun y hy => hwf y (List.mem_cons_of_mem b hy)
        exact ih k hbswf x hxmem s hs

-- ============================================================================
-- Theorem 7–8: Exact T2 bound — at most B * (1 + 2 * S) worklist updates
-- ============================================================================

/-- Initial potential of `B` unvisited blocks with `W` slots is `B * (1 + W)`. -/
theorem cfgPot_replicate_none (B W : Nat) :
    cfgPot W (List.replicate B none) = B * (1 + W) := by
  induction B with
  | zero => simp [cfgPot]
  | succ k ih =>
    simp only [List.replicate_succ, cfgPot, blockPot, ih, Nat.succ_mul]
    omega

/-- A valid worklist trace of `n` steps from a well-formed CFG decreases potential by at least `n`. -/
inductive WorklistTrace (W : Nat) : Nat → List (Option (List SlotVal)) → List (Option (List SlotVal)) → Prop where
  | nil (cfg : List (Option (List SlotVal))) : WorklistTrace W 0 cfg cfg
  | step {n : Nat} {c0 c1 c2 : List (Option (List SlotVal))} :
      validStep W c0 c1 →
      WorklistTrace W n c1 c2 →
      WorklistTrace W (n + 1) c0 c2

theorem worklist_steps_le_pot (W n : Nat) (c0 c1 : List (Option (List SlotVal)))
    (hwf : wfCfg W c0) (ht : WorklistTrace W n c0 c1) :
    n ≤ cfgPot W c0 := by
  induction ht with
  | nil cfg => exact Nat.zero_le _
  | step hstep hrest ih =>
    rcases hstep with ⟨idx, inc, _, hinc, rfl, hne⟩
    have hlt := cfgPot_update_lt_of_ne W idx inc _ hinc hwf hne
    have hwf' := updateCfg_preserves_wf W idx inc _ hinc hwf
    have hbound := ih hwf'
    omega

/-- T2 Main Theorem: Starting from `B` unvisited blocks with `S` value slots and `S` storage slots
    (`W = 2 * S`), ANY valid worklist trace executes at most `B * (1 + 2 * S)` block updates. -/
theorem t2_worklist_termination_bound (B S n : Nat) (cEnd : List (Option (List SlotVal)))
    (ht : WorklistTrace (2 * S) n (List.replicate B none) cEnd) :
    n ≤ B * (1 + 2 * S) := by
  have hwf : wfCfg (2 * S) (List.replicate B none) := by
    intro b hb s hs
    have hnone := List.eq_of_mem_replicate hb
    rw [hnone] at hs
    cases hs
  have hle := worklist_steps_le_pot (2 * S) n (List.replicate B none) cEnd hwf ht
  rw [cfgPot_replicate_none] at hle
  exact hle

/-- Queue accounting for graph::entries_along. The initial seed is the first
    changed entry. A later change enqueues once unless already queued. Stable
    merges contribute neither a change nor a push and can be omitted. A pop
    pays for one block transfer, including when no successor changes. -/
inductive QueueTrace (W : Nat) : Nat → List (Option (List SlotVal)) → Nat → Prop where
  | stop {q cfg} : QueueTrace W q cfg 0
  | pop {q cfg n} : QueueTrace W q cfg n → QueueTrace W (q + 1) cfg (n + 1)
  | changed {q cfg cfg' n} (queued : Bool) :
      validStep W cfg cfg' →
      QueueTrace W (if queued then q else q + 1) cfg' n →
      QueueTrace W q cfg n

theorem queue_pops_le_pot (W q n : Nat) (cfg : List (Option (List SlotVal)))
    (hwf : wfCfg W cfg) (ht : QueueTrace W q cfg n) :
    n ≤ q + cfgPot W cfg := by
  induction ht with
  | stop => exact Nat.zero_le _
  | pop _ ih =>
    have h := ih hwf
    omega
  | changed queued hstep _ ih =>
    rcases hstep with ⟨idx, inc, _, hinc, rfl, hne⟩
    have hlt := cfgPot_update_lt_of_ne W idx inc _ hinc hwf hne
    have h := ih (updateCfg_preserves_wf W idx inc _ hinc hwf)
    split at h <;> omega

/-- Flatten the equal-width values, storage and held tables of FlowState.
    Roots are fixed during propagation. H = 0 recovers the dual-table bound. -/
theorem t2_queue_transfer_bound (B S H n : Nat)
    (ht : QueueTrace (2 * S + H) 0 (List.replicate B none) n) :
    n ≤ B * (1 + 2 * S + H) := by
  have hwf : wfCfg (2 * S + H) (List.replicate B none) := by
    intro b hb s hs
    rw [List.eq_of_mem_replicate hb] at hs
    cases hs
  simpa [cfgPot_replicate_none, Nat.add_assoc] using queue_pops_le_pot _ _ _ _ hwf ht

-- ============================================================================
-- Theorem 9: Join-semilattice & structural preservation laws
-- ============================================================================

theorem mergeSlot_assoc (a b c : SlotVal) :
    mergeSlot (mergeSlot a b) c = mergeSlot a (mergeSlot b c) := by
  cases a <;> cases b <;> cases c <;> rfl

theorem mergeSlots_comm (a b : List SlotVal) :
    mergeSlots a b = mergeSlots b a := by
  induction a generalizing b with
  | nil => cases b <;> rfl
  | cons x xs ih =>
    cases b with
    | nil => rfl
    | cons y ys => simp [mergeSlots, mergeSlot_comm, ih]

theorem mergeSlots_idem (a : List SlotVal) :
    mergeSlots a a = a := by
  induction a with
  | nil => rfl
  | cons x xs ih => simp [mergeSlots, mergeSlot_idem, ih]

theorem mergeSlots_assoc (a b c : List SlotVal) :
    mergeSlots (mergeSlots a b) c = mergeSlots a (mergeSlots b c) := by
  induction a generalizing b c with
  | nil => simp [mergeSlots]
  | cons x xs ih =>
    cases b with
    | nil => simp [mergeSlots]
    | cons y ys =>
      cases c with
      | nil => simp [mergeSlots]
      | cons z zs => simp [mergeSlots, mergeSlot_assoc, ih]

theorem updateBlock_idem (inc : List SlotVal) :
    updateBlock inc (some inc) = some inc := by
  simp [updateBlock, mergeSlots_idem]

theorem updateCfg_preserves_length (idx : Nat) (inc : List SlotVal)
    (cfg : List (Option (List SlotVal))) :
    (updateCfg idx inc cfg).length = cfg.length := by
  induction cfg generalizing idx with
  | nil => simp [updateCfg]
  | cons b bs ih =>
    cases idx with
    | zero => rfl
    | succ k => simp [updateCfg, ih]

theorem validStep_irrefl (W : Nat) (cfg : List (Option (List SlotVal))) :
    ¬ validStep W cfg cfg := by
  intro ⟨_, _, _, _, _, hne⟩
  exact hne rfl

-- ============================================================================
-- Theorem 10–13: `ownership::prior_move::Entry` lattice & 3*B termination bound
-- ============================================================================

/-- Prior-move path state (`ownership::prior_move::State`). -/
inductive PriorState where
  | available
  | moved (site : Nat × Nat)
  | unknown
  deriving DecidableEq, Repr

/-- Per-block entry table (`ownership::prior_move::Entry`). -/
structure PriorEntry where
  available : Bool := false
  unavailable : Option PriorState := none
  deriving DecidableEq, Repr

/-- Admits a state into `PriorEntry`, returning `(updatedEntry, emittedState)`. -/
def admitPrior (e : PriorEntry) (s : PriorState) : PriorEntry × Option PriorState :=
  match s with
  | .available =>
      if e.available then (e, none)
      else ({ e with available := true }, some .available)
  | u =>
      match e.unavailable with
      | none => ({ e with unavailable := some u }, some u)
      | some prev =>
          if prev == u || prev == .unknown then (e, none)
          else ({ e with unavailable := some .unknown }, some .unknown)

/-- Potential of a `PriorEntry` (at most 3: 1 for `available` + 2 for `unavailable`). -/
def priorEntryPot (e : PriorEntry) : Nat :=
  (if e.available then 0 else 1) +
  match e.unavailable with
  | none => 2
  | some .unknown => 0
  | some _ => 1

theorem priorMove_admit_available_idem (e : PriorEntry) :
    let e1 := (admitPrior e .available).1
    admitPrior e1 .available = (e1, none) := by
  cases e with
  | mk avail unavail =>
    cases avail <;> simp [admitPrior]

theorem priorMove_admit_unknown_absorbing (e : PriorEntry) (s : PriorState)
    (hu : e.unavailable = some .unknown) (hnot : s ≠ .available) :
    admitPrior e s = (e, none) := by
  cases e with
  | mk avail unavail =>
    simp only at hu
    subst hu
    cases s with
    | available => exact absurd rfl hnot
    | moved site => simp [admitPrior]
    | unknown => simp [admitPrior]

theorem priorMove_admit_comm (e : PriorEntry) (s1 s2 : PriorState) :
    (admitPrior (admitPrior e s1).1 s2).1 = (admitPrior (admitPrior e s2).1 s1).1 := by
  cases e with
  | mk avail unavail =>
    cases unavail with
    | none =>
      cases s1 with
      | available =>
        cases s2 <;> cases avail <;> simp [admitPrior]
      | moved p1 =>
        cases s2 with
        | available => cases avail <;> simp [admitPrior]
        | moved p2 =>
          by_cases h : p1 = p2
          · subst h; simp [admitPrior]
          · have hne : p2 ≠ p1 := Ne.symm h
            simp [admitPrior, h, hne]
        | unknown => simp [admitPrior]
      | unknown =>
        cases s2 <;> cases avail <;> simp [admitPrior]
    | some prev =>
      cases prev with
      | available =>
        cases s1 with
        | available => cases s2 <;> cases avail <;> simp [admitPrior]
        | moved p1 => cases s2 <;> cases avail <;> simp [admitPrior]
        | unknown => cases s2 <;> cases avail <;> simp [admitPrior]
      | moved p0 =>
        cases s1 with
        | available =>
          cases s2 with
          | available => cases avail <;> simp [admitPrior]
          | moved p2 =>
            by_cases h : p0 = p2 <;> cases avail <;> simp_all [admitPrior]
          | unknown => cases avail <;> simp [admitPrior]
        | moved p1 =>
          cases s2 with
          | available =>
            by_cases h : p0 = p1 <;> cases avail <;> simp_all [admitPrior]
          | moved p2 =>
            by_cases h1 : p0 = p1 <;> by_cases h2 : p0 = p2 <;> simp_all [admitPrior]
          | unknown =>
            by_cases h1 : p0 = p1 <;> simp_all [admitPrior]
        | unknown =>
          cases s2 with
          | available => cases avail <;> simp [admitPrior]
          | moved p2 =>
            by_cases h2 : p0 = p2 <;> simp_all [admitPrior]
          | unknown => simp [admitPrior]
      | unknown =>
        cases s1 <;> cases s2 <;> cases avail <;> simp [admitPrior]

theorem priorMove_admit_pot_strict_decrease (e : PriorEntry) (s out : PriorState)
    (h : (admitPrior e s).2 = some out) :
    priorEntryPot (admitPrior e s).1 < priorEntryPot e := by
  cases e with
  | mk avail unavail =>
    cases s with
    | available =>
      cases avail
      · simp [admitPrior, priorEntryPot]
      · simp [admitPrior] at h
    | moved p =>
      cases unavail with
      | none =>
        cases avail <;> simp [admitPrior, priorEntryPot]
      | some prev =>
        cases prev with
        | available => cases avail <;> simp [admitPrior, priorEntryPot]
        | moved p0 =>
          by_cases heq : p0 = p
          · subst heq; simp [admitPrior] at h
          · cases avail <;> simp [admitPrior, priorEntryPot, heq]
        | unknown => simp [admitPrior] at h
    | unknown =>
      cases unavail with
      | none =>
        cases avail <;> simp [admitPrior, priorEntryPot]
      | some prev =>
        cases prev with
        | available => cases avail <;> simp [admitPrior, priorEntryPot]
        | moved p0 => cases avail <;> simp [admitPrior, priorEntryPot]
        | unknown => simp [admitPrior] at h

-- ============================================================================
-- Theorem 14–19: Slot absorption, potential bounds & prior_move stability
-- ============================================================================

theorem mergeSlot_maybe_left (a : SlotVal) : mergeSlot .maybe a = .maybe := by
  cases a <;> rfl

theorem mergeSlot_maybe_right (a : SlotVal) : mergeSlot a .maybe = .maybe := by
  cases a <;> rfl

theorem slotPot_le_one (s : SlotVal) : slotPot s ≤ 1 := by
  cases s <;> decide

theorem priorEntryPot_le_three (e : PriorEntry) : priorEntryPot e ≤ 3 := by
  cases e with
  | mk avail unavail =>
    cases avail <;> cases unavail with
    | none => simp [priorEntryPot]
    | some u => cases u <;> simp [priorEntryPot]

theorem priorMove_admit_none_preserves_entry (e : PriorEntry) (s : PriorState)
    (h : (admitPrior e s).2 = none) :
    (admitPrior e s).1 = e := by
  cases e with
  | mk avail unavail =>
    cases s with
    | available =>
      cases avail <;> simp [admitPrior] at h ⊢
    | moved p =>
      cases unavail with
      | none => simp [admitPrior] at h
      | some prev =>
        by_cases hcond : (prev == .moved p || prev == .unknown) = true
        · simp [admitPrior, hcond]
        · simp [admitPrior, hcond] at h
    | unknown =>
      cases unavail with
      | none => simp [admitPrior] at h
      | some prev =>
        by_cases hcond : prev = .unknown
        · simp [admitPrior, hcond]
        · simp [admitPrior, hcond] at h

theorem priorMove_admit_pot_le (e : PriorEntry) (s : PriorState) :
    priorEntryPot (admitPrior e s).1 ≤ priorEntryPot e := by
  cases hout : (admitPrior e s).2 with
  | none =>
    rw [priorMove_admit_none_preserves_entry e s hout]
    exact Nat.le_refl _
  | some out =>
    exact Nat.le_of_lt (priorMove_admit_pot_strict_decrease e s out hout)

end V2CfgWorklistTermination
