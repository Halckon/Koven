/-
  V2 Kernel Design-Time Proof — KB2 Closure Capture Permissions & L0137 Escape Prohibition
  ========================================================================================
  Models closure environment desugaring, capture capability derivation, and L0137 escape
  prohibition from:
    - docs/proposals/loan-kernel-calculus.md (§16, §77 Guide 07 table, §83 L0137)
    - docs/proposals/v2-kernel-formal-verification-plan.md (§2)

  Zero Mathlib; pinned to Lean 4 v4.14.0.
  Evidence level: proved (model, unbounded).
-/

namespace V2Kb2ClosureCaptureAndEscape

inductive CaptureMode where
  | byValue
  | byShared
  | byExclusive
  deriving DecidableEq, Repr

structure CaptureEntry where
  mode : CaptureMode
  valCopyable : Bool
  valTransferable : Bool
  valShareable : Bool
  valEscapable : Bool
  deriving DecidableEq, Repr

/-- A single captured binding's contribution to closure `Copyable`:
    - `byShared`: always copyable (read-only borrow)
    - `byExclusive`: never copyable (K8)
    - `byValue`: copyable iff captured value is `Copyable` -/
def entryCopyable (e : CaptureEntry) : Bool :=
  match e.mode with
  | .byShared => true
  | .byExclusive => false
  | .byValue => e.valCopyable

/-- A single captured binding's contribution to closure `Escapable` (L0137):
    - `byShared` or `byExclusive`: NEVER escapable (triggers L0137 on return/field/own/yield)
    - `byValue`: escapable iff captured value is `Escapable` -/
def entryEscapable (e : CaptureEntry) : Bool :=
  match e.mode with
  | .byShared => false
  | .byExclusive => false
  | .byValue => e.valEscapable

/-- A single captured binding's contribution to closure `Transferable` (§77 / C3):
    - `byValue` or `byExclusive`: requires captured value `Transferable`
    - `byShared`: requires captured target `Shareable` (excludes `cell` and `local`) -/
def entryTransferable (e : CaptureEntry) : Bool :=
  match e.mode with
  | .byValue => e.valTransferable
  | .byExclusive => e.valTransferable
  | .byShared => e.valShareable

def closureCopyable (env : List CaptureEntry) : Bool := env.all entryCopyable
def closureEscapable (env : List CaptureEntry) : Bool := env.all entryEscapable
def closureTransferable (env : List CaptureEntry) : Bool := env.all entryTransferable

/-- First-class closure escape gate (§83 L0137): a closure may escape via `return`,
    field store, `own` param, or `yield` iff `closureEscapable env = true` (even if
    the enclosing function declares `from`!). -/
def allowClosureEscape (env : List CaptureEntry) (_hasFromDecl : Bool) : Bool :=
  closureEscapable env

-- ============================================================================
-- Theorem 1–4: Zero-capture, mutating capture, and L0137 escape prohibition
-- ============================================================================

/-- Theorem 1: A zero-capture lambda is unconditionally Copyable, Escapable, and Transferable. -/
theorem empty_closure_all_caps :
    closureCopyable [] = true ∧
    closureEscapable [] = true ∧
    closureTransferable [] = true := by
  exact ⟨rfl, rfl, rfl⟩

/-- Theorem 2 (K8): Any exclusive capture makes a mutating closure non-Copyable. -/
theorem exclusive_capture_forbids_copyable (env : List CaptureEntry) (e : CaptureEntry)
    (hmem : e ∈ env) (hexcl : e.mode = .byExclusive) :
    closureCopyable env = false := by
  unfold closureCopyable
  cases h : env.all entryCopyable
  · rfl
  · rw [List.all_eq_true] at h
    have he := h e hmem
    simp [entryCopyable, hexcl] at he

/-- Theorem 3 (L0137): Any borrowed capture (shared or exclusive) blocks closure escape,
    regardless of whether the enclosing function declares `from`. -/
theorem borrow_capture_triggers_l0137 (env : List CaptureEntry) (e : CaptureEntry)
    (hasFrom : Bool) (hmem : e ∈ env)
    (hbor : e.mode = .byShared ∨ e.mode = .byExclusive) :
    allowClosureEscape env hasFrom = false := by
  unfold allowClosureEscape closureEscapable
  cases h : env.all entryEscapable
  · rfl
  · rw [List.all_eq_true] at h
    have he := h e hmem
    cases hbor with
    | inl hs => simp [entryEscapable, hs] at he
    | inr hx => simp [entryEscapable, hx] at he

/-- Theorem 4 (§16): A closure containing ONLY shared captures is always Copyable. -/
theorem shared_only_closure_is_copyable (env : List CaptureEntry)
    (hsh : ∀ e ∈ env, e.mode = .byShared) :
    closureCopyable env = true := by
  unfold closureCopyable
  rw [List.all_eq_true]
  intro e hmem
  simp [entryCopyable, hsh e hmem]

-- ============================================================================
-- Theorem 5–7: C3 / §77 Transferable soundness for parallel scopes
-- ============================================================================

/-- Theorem 5: Capturing a non-Shareable (`cell` or `local`) target by shared borrow
    blocks `Transferable` for parallel scopes. -/
theorem non_shareable_shared_capture_blocks_transferable (env : List CaptureEntry) (e : CaptureEntry)
    (hmem : e ∈ env) (hsh : e.mode = .byShared) (hns : e.valShareable = false) :
    closureTransferable env = false := by
  unfold closureTransferable
  cases h : env.all entryTransferable
  · rfl
  · rw [List.all_eq_true] at h
    have he := h e hmem
    simp [entryTransferable, hsh, hns] at he

/-- Theorem 6: Capturing a non-Transferable (`Rc` / `local`) value by value or exclusive
    borrow blocks `Transferable`. -/
theorem non_transferable_val_or_excl_blocks_transferable (env : List CaptureEntry) (e : CaptureEntry)
    (hmem : e ∈ env) (hmode : e.mode = .byValue ∨ e.mode = .byExclusive)
    (hnt : e.valTransferable = false) :
    closureTransferable env = false := by
  unfold closureTransferable
  cases h : env.all entryTransferable
  · rfl
  · rw [List.all_eq_true] at h
    have he := h e hmem
    cases hmode with
    | inl hv => simp [entryTransferable, hv, hnt] at he
    | inr hx => simp [entryTransferable, hx, hnt] at he

/-- Theorem 7: A read-only closure capturing only Shareable targets is Transferable
    (enabling scoped parallel read-only tasks per §77 / C3). -/
theorem shared_shareable_closure_is_transferable (env : List CaptureEntry)
    (h : ∀ e ∈ env, e.mode = .byShared ∧ e.valShareable = true) :
    closureTransferable env = true := by
  unfold closureTransferable
  rw [List.all_eq_true]
  intro e hmem
  rcases h e hmem with ⟨hm, hs⟩
  simp [entryTransferable, hm, hs]

end V2Kb2ClosureCaptureAndEscape
