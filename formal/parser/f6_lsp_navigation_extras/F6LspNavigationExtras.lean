/-!
F6 (`SPEC-0578`): `lang-lsp/navigation_extras` folding end-line trimming,
consecutive line-comment run stepping, and innermost-expression strict order.

Evidence level: `proved (model, unbounded)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspNavigationExtras

def regionFoldEndLine (startLine endLine : Nat) : Option Nat :=
  if endLine ≤ startLine then
    none
  else if endLine > startLine + 1 then
    some (endLine - 1)
  else
    some endLine

inductive CommentRunStep where
  | extend (startLine endLine : Nat)
  | flushAndStart (flushed : Option (Nat × Nat)) (newStart newEnd : Nat)
  deriving DecidableEq, Repr

def stepCommentRun (cur : Option (Nat × Nat)) (line : Nat) : CommentRunStep :=
  match cur with
  | some (s, e) =>
      if line = e + 1 then
        .extend s line
      else
        .flushAndStart (some (s, e)) line line
  | none => .flushAndStart none line line

def shouldReplaceInnermost (best : Option Nat) (cand : Nat) : Bool :=
  match best with
  | none => true
  | some b => decide (cand < b)

/-- Theorem 1 (unbounded): `regionFoldEndLine` returns `none` iff `endLine ≤ startLine`. -/
theorem regionFoldEndLine_none_iff (startLine endLine : Nat) :
    regionFoldEndLine startLine endLine = none ↔ endLine ≤ startLine := by
  unfold regionFoldEndLine
  by_cases h1 : endLine ≤ startLine
  · simp [h1]
  · by_cases h2 : endLine > startLine + 1 <;> simp [h1, h2]

/-- Theorem 2 (unbounded): any returned fold end line satisfies `startLine < out ≤ endLine`
and trims at most 1 line. -/
theorem regionFoldEndLine_bounds (startLine endLine out : Nat)
    (h : regionFoldEndLine startLine endLine = some out) :
    startLine < out ∧ out ≤ endLine ∧ endLine - out ≤ 1 := by
  unfold regionFoldEndLine at h
  split at h
  · cases h
  · split at h
    · cases h; omega
    · cases h; omega

/-- Theorem 3 (unbounded): extending an adjacent comment line (`line = e + 1`) strictly
increases the span (`s < line`) when `s ≤ e`. -/
theorem stepCommentRun_extend_adjacent (s e : Nat) (hle : s ≤ e) :
    stepCommentRun (some (s, e)) (e + 1) = .extend s (e + 1) ∧ s < e + 1 := by
  refine ⟨by simp [stepCommentRun], by omega⟩

/-- Theorem 4 (unbounded): non-adjacent comment line flushes the previous run and resets to `(line, line)`. -/
theorem stepCommentRun_nonAdjacent_flushes (s e line : Nat) (hne : line ≠ e + 1) :
    stepCommentRun (some (s, e)) line = .flushAndStart (some (s, e)) line line := by
  simp [stepCommentRun, hne]

/-- Theorem 5 (unbounded): `shouldReplaceInnermost` is irreflexive on `some a`. -/
theorem shouldReplaceInnermost_irrefl (a : Nat) :
    shouldReplaceInnermost (some a) a = false := by
  simp [shouldReplaceInnermost]

/-- Theorem 6 (unbounded): `shouldReplaceInnermost` is transitive on `some` states. -/
theorem shouldReplaceInnermost_trans (a b c : Nat)
    (h1 : shouldReplaceInnermost (some a) b = true)
    (h2 : shouldReplaceInnermost (some b) c = true) :
    shouldReplaceInnermost (some a) c = true := by
  simp only [shouldReplaceInnermost, decide_eq_true_eq] at h1 h2 ⊢
  omega

end F6LspNavigationExtras
