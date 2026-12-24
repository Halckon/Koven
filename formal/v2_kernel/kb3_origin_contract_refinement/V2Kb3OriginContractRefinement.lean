/-
  V2 Kernel Design-Time Proof — KB3 Origin Path Coverage & Contract Refinement (K6/K12/K16/K20)
  =============================================================================================
  Models hierarchical origin selectors and contract refinement from:
    - docs/proposals/loan-kernel-calculus.md (§9 K12, §12 K16, §18 K20, §82 into v.origins)
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2 KB2/KB3)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb3OriginContractRefinement

/-- Origin selector in `from` / `flows` contracts and runtime origin tracking. -/
inductive OriginSel where
  | paramSelf (paramId : Nat)                   -- `x`: depends on holder `x` itself (top for `x`)
  | allOrigins (paramId : Nat)                  -- `x.origins`: forwards all origins carried by `x`
  | fieldPath (paramId : Nat) (path : List Nat) -- `x.f1.….fn`: specific borrow-field path
  | localVar (localId : Nat)                    -- local storage: NEVER escapable via any contract
  deriving DecidableEq, Repr

/-- `isPrefix p q` holds iff `p` is a prefix of `q`. -/
def isPrefix : List Nat → List Nat → Bool
  | [], _ => true
  | _ :: _, [] => false
  | x :: xs, y :: ys => (x == y) && isPrefix xs ys

/-- K6 / K12 / K16 coverage relation: `covers decl actual` holds iff a signature declaration
    `decl` covers an actual origin `actual`.
    - `paramSelf p` covers `paramSelf p`, `allOrigins p`, and any `fieldPath p path`.
    - `allOrigins p` covers `allOrigins p` and any `fieldPath p path`.
    - `fieldPath p d` covers `fieldPath p a` iff `isPrefix d a`.
    - No declaration can ever cover `localVar v` (K6: local storage never escapes). -/
def covers : OriginSel → OriginSel → Bool
  | .paramSelf p, .paramSelf q => p == q
  | .paramSelf p, .allOrigins q => p == q
  | .paramSelf p, .fieldPath q _ => p == q
  | .allOrigins p, .allOrigins q => p == q
  | .allOrigins p, .fieldPath q _ => p == q
  | .fieldPath p d, .fieldPath q a => (p == q) && isPrefix d a
  | _, _ => false

/-- An origin `actual` is covered by a signature's declared list `decls`. -/
def coveredByList (decls : List OriginSel) (actual : OriginSel) : Bool :=
  decls.any (fun d => covers d actual)

/-- K12 contract refinement: function `implDecls` refines signature `sigDecls`
    iff every declaration in `implDecls` is covered by `sigDecls`. -/
def contractRefines (implDecls sigDecls : List OriginSel) : Bool :=
  implDecls.all (fun d => coveredByList sigDecls d)

/-- §82 `flows` write-target validity: rejects `allOrigins` (`into v.origins`) and `localVar`
    at signature check (`SIG`) to prevent silent omission. -/
def validFlowTarget : OriginSel → Bool
  | .paramSelf _ => true
  | .fieldPath _ _ => true
  | .allOrigins _ => false
  | .localVar _ => false

-- ============================================================================
-- Helper lemmas for `isPrefix`
-- ============================================================================

theorem isPrefix_refl (xs : List Nat) : isPrefix xs xs = true := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp [isPrefix, ih]

theorem isPrefix_trans (a b c : List Nat)
    (hab : isPrefix a b = true) (hbc : isPrefix b c = true) :
    isPrefix a c = true := by
  induction a generalizing b c with
  | nil => rfl
  | cons x xs ih =>
    cases b with
    | nil => cases hab
    | cons y ys =>
      cases c with
      | nil => cases hbc
      | cons z zs =>
        simp only [isPrefix, Bool.and_eq_true, beq_iff_eq] at hab hbc ⊢
        exact ⟨hab.1.trans hbc.1, ih ys zs hab.2 hbc.2⟩

-- ============================================================================
-- Theorem 1–4: K6 / K16 coverage algebra
-- ============================================================================

/-- K6: No signature declaration can ever cover a local variable's storage. -/
theorem k6_local_never_covered (d : OriginSel) (v : Nat) :
    covers d (.localVar v) = false := by
  cases d <;> rfl

theorem k6_local_never_covered_by_list (decls : List OriginSel) (v : Nat) :
    coveredByList decls (.localVar v) = false := by
  induction decls with
  | nil => rfl
  | cons d ds ih =>
    simp [coveredByList, k6_local_never_covered, ih]

/-- `paramSelf p` (`from x`) is top for parameter `p`: covers every path under `p`. -/
theorem paramSelf_covers_all_paths (p : Nat) (path : List Nat) :
    covers (.paramSelf p) (.fieldPath p path) = true := by
  simp [covers]

/-- `allOrigins p` (`from x.origins`) covers every borrow-field path under `p`,
    but does NOT cover `paramSelf p` (which depends on the parameter's own storage). -/
theorem allOrigins_covers_paths_not_self (p : Nat) (path : List Nat) :
    covers (.allOrigins p) (.fieldPath p path) = true ∧
    covers (.allOrigins p) (.paramSelf p) = false := by
  simp [covers]

-- ============================================================================
-- Theorem 5–7: K12 / K16 transitivity & list-level contract refinement soundness
-- ============================================================================

theorem covers_trans (a b c : OriginSel)
    (hab : covers a b = true) (hbc : covers b c = true) :
    covers a c = true := by
  cases a with
  | localVar _ => cases b <;> cases hab
  | paramSelf pa =>
    cases b with
    | localVar _ => cases hab
    | paramSelf pb =>
      simp only [covers, beq_iff_eq] at hab
      subst hab
      exact hbc
    | allOrigins pb =>
      simp only [covers, beq_iff_eq] at hab
      subst hab
      cases c with
      | localVar _ => cases hbc
      | paramSelf _ => cases hbc
      | allOrigins pc =>
        simp only [covers, beq_iff_eq] at hbc ⊢
        exact hbc
      | fieldPath pc _ =>
        simp only [covers, beq_iff_eq] at hbc ⊢
        exact hbc
    | fieldPath pb _ =>
      simp only [covers, beq_iff_eq] at hab
      subst hab
      cases c with
      | fieldPath pc _ =>
        simp only [covers, Bool.and_eq_true, beq_iff_eq] at hbc ⊢
        exact hbc.1
      | _ => cases hbc
  | allOrigins pa =>
    cases b with
    | allOrigins pb =>
      simp only [covers, beq_iff_eq] at hab
      subst hab
      exact hbc
    | fieldPath pb _ =>
      simp only [covers, beq_iff_eq] at hab
      subst hab
      cases c with
      | fieldPath pc _ =>
        simp only [covers, Bool.and_eq_true, beq_iff_eq] at hbc ⊢
        exact hbc.1
      | _ => cases hbc
    | _ => cases hab
  | fieldPath pa da =>
    cases b with
    | fieldPath pb db =>
      cases c with
      | fieldPath pc dc =>
        simp only [covers, Bool.and_eq_true, beq_iff_eq] at hab hbc ⊢
        exact ⟨hab.1.trans hbc.1, isPrefix_trans da db dc hab.2 hbc.2⟩
      | _ => cases hbc
    | _ => cases hab

/-- K12 Main Theorem: If `implDecls` refines `sigDecls`, then EVERY actual origin
    covered by `implDecls` is also covered by `sigDecls`. -/
theorem k12_contract_refinement_sound
    (implDecls sigDecls : List OriginSel) (actual : OriginSel)
    (href : contractRefines implDecls sigDecls = true)
    (hcov : coveredByList implDecls actual = true) :
    coveredByList sigDecls actual = true := by
  unfold contractRefines at href
  unfold coveredByList at hcov ⊢
  rw [List.any_eq_true] at hcov ⊢
  rw [List.all_eq_true] at href
  rcases hcov with ⟨d, hd_mem, hd_cov⟩
  have hsig := href d hd_mem
  unfold coveredByList at hsig
  rw [List.any_eq_true] at hsig
  rcases hsig with ⟨s, hs_mem, hs_cov⟩
  exact ⟨s, hs_mem, covers_trans s d actual hs_cov hd_cov⟩

/-- §82: `flows` target gate rejects `allOrigins` (`into v.origins`) and `localVar`. -/
theorem k20_flow_target_rejects_allOrigins_and_local (p v : Nat) :
    validFlowTarget (.allOrigins p) = false ∧ validFlowTarget (.localVar v) = false := by
  exact ⟨rfl, rfl⟩

-- ============================================================================
-- Theorem 8–13: Non-local reflexivity, contract refinement transitivity & flow targets
-- ============================================================================

theorem covers_paramSelf_refl (p : Nat) :
    covers (.paramSelf p) (.paramSelf p) = true := by
  simp [covers]

theorem covers_allOrigins_refl (p : Nat) :
    covers (.allOrigins p) (.allOrigins p) = true := by
  simp [covers]

theorem covers_fieldPath_refl (p : Nat) (path : List Nat) :
    covers (.fieldPath p path) (.fieldPath p path) = true := by
  simp [covers, isPrefix_refl]

theorem contractRefines_nil_left (sigDecls : List OriginSel) :
    contractRefines [] sigDecls = true := rfl

theorem contractRefines_trans (a b c : List OriginSel)
    (hab : contractRefines a b = true) (hbc : contractRefines b c = true) :
    contractRefines a c = true := by
  unfold contractRefines at hab ⊢
  rw [List.all_eq_true] at hab ⊢
  intro d hd
  exact k12_contract_refinement_sound b c d hbc (hab d hd)

theorem coveredByList_append (d1 d2 : List OriginSel) (actual : OriginSel) :
    coveredByList (d1 ++ d2) actual = (coveredByList d1 actual || coveredByList d2 actual) := by
  simp [coveredByList, List.any_append]

theorem validFlowTarget_iff (s : OriginSel) :
    validFlowTarget s = true ↔ (∃ p, s = .paramSelf p) ∨ (∃ p path, s = .fieldPath p path) := by
  cases s with
  | paramSelf p => simp [validFlowTarget]
  | fieldPath p path => simp [validFlowTarget]
  | allOrigins _ => simp [validFlowTarget]
  | localVar _ => simp [validFlowTarget]

-- ============================================================================
-- Theorem 14–15: `return_origin` wrapper forwarding & 2-exit mismatch ordering
-- ============================================================================

/-- If a leaf returns field `f` of its `leafFrom` parameter and every wrapper exit
    forwards `wrapperFrom` into `leafFrom`, then `paramSelf wrapperFrom` covers the
    composed field origin. -/
theorem wrapper_forward_preserves_param_origin
    (wrapperFrom f : Nat) (actualArg : Nat) (heq : actualArg = wrapperFrom) :
    covers (.paramSelf wrapperFrom) (.fieldPath actualArg [f]) = true := by
  rw [heq]
  exact paramSelf_covers_all_paths wrapperFrom [f]

/-- Lexicographic key comparison for `(spanStart, spanEnd, actual)` used in
    `return_origin::prove` to pick the earliest source-ordered mismatch. -/
def mismatchKeyLe (k1 k2 : Nat × Nat × Nat) : Bool :=
  (k1.1 < k2.1) ||
  (k1.1 == k2.1 && k1.2.1 < k2.2.1) ||
  (k1.1 == k2.1 && k1.2.1 == k2.2.1 && k1.2.2 ≤ k2.2.2)

/-- Select the earliest mismatch across two wrapper exits. -/
def pickEarliestMismatch
    (e1 e2 : Option (Nat × Nat × Nat)) : Option (Nat × Nat × Nat) :=
  match e1, e2 with
  | none, none => none
  | some k, none => some k
  | none, some k => some k
  | some k1, some k2 => some (if mismatchKeyLe k1 k2 then k1 else k2)

theorem two_exit_mismatch_order_indep (e1 e2 : Option (Nat × Nat × Nat)) :
    pickEarliestMismatch e1 e2 = pickEarliestMismatch e2 e1 := by
  cases e1 with
  | none => cases e2 <;> rfl
  | some k1 =>
    cases e2 with
    | none => rfl
    | some k2 =>
      rcases k1 with ⟨s1, e1', a1⟩
      rcases k2 with ⟨s2, e2', a2⟩
      simp only [pickEarliestMismatch, mismatchKeyLe]
      by_cases hs : s1 < s2
      · have hs2 : ¬ s2 < s1 := by omega
        have hne1 : (s1 == s2) = false := beq_false_of_ne (by omega)
        have hne2 : (s2 == s1) = false := beq_false_of_ne (by omega)
        simp [hs, hs2, hne1, hne2]
      · by_cases hs2 : s2 < s1
        · have hne1 : (s1 == s2) = false := beq_false_of_ne (by omega)
          have hne2 : (s2 == s1) = false := beq_false_of_ne (by omega)
          simp [hs, hs2, hne1, hne2]
        · have hseq : s1 = s2 := by omega
          subst hseq
          by_cases he : e1' < e2'
          · have he2 : ¬ e2' < e1' := by omega
            have hne1 : (e1' == e2') = false := beq_false_of_ne (by omega)
            have hne2 : (e2' == e1') = false := beq_false_of_ne (by omega)
            simp [he, he2, hne1, hne2]
          · by_cases he2 : e2' < e1'
            · have hne1 : (e1' == e2') = false := beq_false_of_ne (by omega)
              have hne2 : (e2' == e1') = false := beq_false_of_ne (by omega)
              simp [he, he2, hne1, hne2]
            · have heeq : e1' = e2' := by omega
              subst heeq
              by_cases ha : a1 ≤ a2
              · by_cases ha2 : a2 ≤ a1
                · have haeq : a1 = a2 := by omega
                  subst haeq
                  simp
                · simp [ha, ha2]
              · have ha2 : a2 ≤ a1 := by omega
                simp [ha, ha2]

-- ============================================================================
-- Theorem 16–21: Local left-exclusion, refinement append & mismatch idempotence
-- ============================================================================

theorem covers_local_left_false (v : Nat) (actual : OriginSel) :
    covers (.localVar v) actual = false := by
  cases actual <;> rfl

theorem covers_distinct_param_false (p q : Nat) (hne : p ≠ q) :
    covers (.paramSelf p) (.paramSelf q) = false ∧
    covers (.allOrigins p) (.allOrigins q) = false := by
  have h : (p == q) = false := beq_false_of_ne hne
  simp [covers, h]

theorem coveredByList_nil_false (actual : OriginSel) :
    coveredByList [] actual = false := by
  rfl

theorem contractRefines_append_left (a b sig : List OriginSel) :
    contractRefines (a ++ b) sig = (contractRefines a sig && contractRefines b sig) := by
  simp [contractRefines, List.all_append]

theorem mismatchKeyLe_refl (k : Nat × Nat × Nat) :
    mismatchKeyLe k k = true := by
  rcases k with ⟨s, e, a⟩
  simp [mismatchKeyLe]

theorem pickEarliestMismatch_idem (e : Option (Nat × Nat × Nat)) :
    pickEarliestMismatch e e = e := by
  cases e with
  | none => rfl
  | some k => simp [pickEarliestMismatch, mismatchKeyLe_refl]

end V2Kb3OriginContractRefinement
