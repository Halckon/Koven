/-
  V2 Kernel Design-Time Proof — KB3 Recursive View Folding & Cycle-Safe Propagation (K16)
  ======================================================================================
  Models recursive view path folding from:
    - docs/proposals/loan-kernel-calculus.md (§22.3 K16 folding, §63 mutual recursion)
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2 KB2/KB3)

  When a recursive view parameter (e.g. `Node(borrow next: Node, borrow data: Arr)` or
  mutually recursive `Even ↔ Odd`) revisits its own type family at prefix `foldPrefix`,
  every deeper path `foldPrefix ++ suffix` is folded onto `foldPrefix`.

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb3RecursiveViewFolding

def isPrefix : List Nat → List Nat → Bool
  | [], _ => true
  | _ :: _, [] => false
  | x :: xs, y :: ys => (x == y) && isPrefix xs ys

/-- K16 recursive folding operator: collapses any path extending `foldPrefix` back to `foldPrefix`,
    while leaving non-recursive / sibling paths unchanged. -/
def foldPath (foldPrefix path : List Nat) : List Nat :=
  if isPrefix foldPrefix path then foldPrefix else path

/-- Folded coverage: declaration `decl` covers `actual` under folding boundary `foldPrefix`
    iff `decl` is a prefix of `foldPath foldPrefix actual`. -/
def foldedCovers (foldPrefix decl actual : List Nat) : Bool :=
  isPrefix decl (foldPath foldPrefix actual)

-- ============================================================================
-- Helper lemmas for `isPrefix`
-- ============================================================================

theorem isPrefix_refl (xs : List Nat) : isPrefix xs xs = true := by
  induction xs with
  | nil => rfl
  | cons x xs ih => simp [isPrefix, ih]

theorem isPrefix_append_left (p s : List Nat) : isPrefix p (p ++ s) = true := by
  induction p with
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
-- Theorem 1–6: K16 folding idempotence, bounded depth, soundness & sibling isolation
-- ============================================================================

/-- Theorem 1: Folding is idempotent (`foldPath fp (foldPath fp p) = foldPath fp p`). -/
theorem foldPath_idempotent (fp p : List Nat) :
    foldPath fp (foldPath fp p) = foldPath fp p := by
  unfold foldPath
  by_cases h : isPrefix fp p = true
  · simp [h, isPrefix_refl]
  · simp [h]

/-- Theorem 2: Folding collapses ANY arbitrary-depth recursive extension `fp ++ suffix`
    to `fp`, guaranteeing bounded depth `fp.length`. -/
theorem foldPath_collapses_arbitrary_suffix (fp suffix : List Nat) :
    foldPath fp (fp ++ suffix) = fp ∧ (foldPath fp (fp ++ suffix)).length = fp.length := by
  have h := isPrefix_append_left fp suffix
  simp [foldPath, h]

/-- Theorem 3 (Conservativeness / Soundness): `foldPath fp p` is ALWAYS a prefix of `p`,
    so folding never invents a tighter (unsound) path. -/
theorem foldPath_is_prefix_of_actual (fp p : List Nat) :
    isPrefix (foldPath fp p) p = true := by
  unfold foldPath
  by_cases h : isPrefix fp p = true
  · simp [h]
  · simp [h, isPrefix_refl]

/-- Theorem 4: Declaring `from n.next` (`fp`) covers EVERY deeper recursive access
    `n.next.data`, `n.next.next.data`, ..., `fp ++ suffix`. -/
theorem decl_foldPrefix_covers_all_deeper (fp suffix : List Nat) :
    foldedCovers fp fp (fp ++ suffix) = true := by
  unfold foldedCovers
  rw [(foldPath_collapses_arbitrary_suffix fp suffix).1]
  exact isPrefix_refl fp

/-- Theorem 5 (Sibling Isolation, §63): A sibling field `f2 :: s2` distinct from the
    recursive head `f1 :: s1` is NOT folded and is NOT covered by the recursive boundary. -/
theorem sibling_field_isolated_from_fold (f1 f2 : Nat) (s1 s2 : List Nat) (hne : f1 ≠ f2) :
    foldPath (f1 :: s1) (f2 :: s2) = f2 :: s2 ∧
    foldedCovers (f1 :: s1) (f1 :: s1) (f2 :: s2) = false := by
  have hne_b : (f1 == f2) = false := beq_false_of_ne hne
  have hpref : isPrefix (f1 :: s1) (f2 :: s2) = false := by simp [isPrefix, hne_b]
  simp [foldPath, foldedCovers, hpref]

/-- Theorem 6 (Monotonicity): Any coarser declaration prefix `d1` of `d2` preserves folded coverage. -/
theorem foldedCovers_monotone (fp d1 d2 actual : List Nat)
    (hle : isPrefix d1 d2 = true) (hcov : foldedCovers fp d2 actual = true) :
    foldedCovers fp d1 actual = true := by
  exact isPrefix_trans d1 d2 (foldPath fp actual) hle hcov

-- ============================================================================
-- Theorem 7–12: Length contraction, non-prefix invariance & coverage soundness
-- ============================================================================

theorem isPrefix_le_length (a b : List Nat) (h : isPrefix a b = true) :
    a.length ≤ b.length := by
  induction a generalizing b with
  | nil => simp
  | cons x xs ih =>
    cases b with
    | nil => cases h
    | cons y ys =>
      simp only [isPrefix, Bool.and_eq_true] at h
      have hsub := ih ys h.2
      simp only [List.length_cons]
      omega

theorem foldPath_length_le (fp p : List Nat) :
    (foldPath fp p).length ≤ p.length :=
  isPrefix_le_length (foldPath fp p) p (foldPath_is_prefix_of_actual fp p)

theorem foldPath_nil_prefix (p : List Nat) :
    foldPath [] p = [] := by
  simp [foldPath, isPrefix]

theorem foldPath_eq_self_of_not_prefix (fp p : List Nat) (h : isPrefix fp p = false) :
    foldPath fp p = p := by
  simp [foldPath, h]

theorem foldedCovers_implies_actual_prefix (fp decl actual : List Nat)
    (h : foldedCovers fp decl actual = true) :
    isPrefix decl actual = true :=
  isPrefix_trans decl (foldPath fp actual) actual h (foldPath_is_prefix_of_actual fp actual)

theorem foldedCovers_refl_foldPath (fp actual : List Nat) :
    foldedCovers fp (foldPath fp actual) actual = true :=
  isPrefix_refl (foldPath fp actual)

-- ============================================================================
-- Theorem 13–18: `isPrefix` base & antisymmetry laws, `foldPath_self` & `foldedCovers`
-- ============================================================================

theorem isPrefix_nil_left (xs : List Nat) : isPrefix [] xs = true := rfl

theorem isPrefix_cons_nil_false (x : Nat) (xs : List Nat) :
    isPrefix (x :: xs) [] = false := rfl

theorem isPrefix_antisymm (a b : List Nat)
    (hab : isPrefix a b = true) (hba : isPrefix b a = true) : a = b := by
  induction a generalizing b with
  | nil =>
    cases b with
    | nil => rfl
    | cons _ _ => cases hba
  | cons x xs ih =>
    cases b with
    | nil => cases hab
    | cons y ys =>
      simp only [isPrefix, Bool.and_eq_true, beq_iff_eq] at hab hba
      rw [hab.1, ih ys hab.2 hba.2]

theorem foldPath_self (fp : List Nat) : foldPath fp fp = fp := by
  simp [foldPath, isPrefix_refl]

theorem foldedCovers_nil_decl (fp actual : List Nat) :
    foldedCovers fp [] actual = true := rfl

theorem foldedCovers_eq_isPrefix_of_not_prefix (fp decl actual : List Nat)
    (h : isPrefix fp actual = false) :
    foldedCovers fp decl actual = isPrefix decl actual := by
  simp [foldedCovers, foldPath, h]

end V2Kb3RecursiveViewFolding
