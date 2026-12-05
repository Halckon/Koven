/-!
F6 (`SPEC-0577`): `lang-lsp/definition` strict/right-boundary span matching,
rename target arity gate, and reference declaration filtering.

Evidence level: `proved (model, unbounded)` for Theorems 1–5;
`proved (model, complete finite domain)` for Theorem 6 (zero Mathlib, zero `sorry`).
-/

namespace F6LspDefinition

def spanStrictlyContains (start stop offset : Nat) : Bool :=
  decide (start ≤ offset ∧ offset < stop ∧ start < stop)

def spanAtRightBoundary (start stop offset : Nat) : Bool :=
  decide (start < offset ∧ offset = stop)

def shouldIncludeReference (includeDecl isDeclEntry : Bool) : Bool :=
  includeDecl || !isDeclEntry

inductive RenameTargetArity where
  | empty
  | single
  | sharedOverload
  deriving DecidableEq, Repr

def classifyRenameArity : Nat → RenameTargetArity
  | 0 => .empty
  | 1 => .single
  | _ + 2 => .sharedOverload

/-- Theorem 1 (unbounded): strict interior matching and right-boundary matching are mutually exclusive. -/
theorem strict_and_right_disjoint (start stop offset : Nat) :
    !(spanStrictlyContains start stop offset && spanAtRightBoundary start stop offset) = true := by
  unfold spanStrictlyContains spanAtRightBoundary
  by_cases h1 : start ≤ offset ∧ offset < stop ∧ start < stop
  · have h2 : ¬ (start < offset ∧ offset = stop) := by omega
    simp [h1, h2]
  · simp [h1]

/-- Theorem 2 (unbounded): empty or inverted spans (`stop ≤ start`) never match either predicate. -/
theorem empty_span_never_matches (start stop offset : Nat) (h : stop ≤ start) :
    spanStrictlyContains start stop offset = false ∧
    spanAtRightBoundary start stop offset = false := by
  unfold spanStrictlyContains spanAtRightBoundary
  have h1 : ¬ (start ≤ offset ∧ offset < stop ∧ start < stop) := by omega
  have h2 : ¬ (start < offset ∧ offset = stop) := by omega
  simp [h1, h2]

/-- Theorem 3 (unbounded): `classifyRenameArity` returns `.empty` iff `n = 0`. -/
theorem classifyRenameArity_empty_iff (n : Nat) :
    classifyRenameArity n = .empty ↔ n = 0 := by
  cases n with
  | zero => simp [classifyRenameArity]
  | succ k => cases k <;> simp [classifyRenameArity]

/-- Theorem 4 (unbounded): `classifyRenameArity` returns `.single` iff `n = 1`. -/
theorem classifyRenameArity_single_iff (n : Nat) :
    classifyRenameArity n = .single ↔ n = 1 := by
  cases n with
  | zero => simp [classifyRenameArity]
  | succ k => cases k <;> simp [classifyRenameArity]

/-- Theorem 5 (unbounded): `classifyRenameArity` returns `.sharedOverload` iff `2 ≤ n`. -/
theorem classifyRenameArity_sharedOverload_iff (n : Nat) :
    classifyRenameArity n = .sharedOverload ↔ 2 ≤ n := by
  cases n with
  | zero => simp [classifyRenameArity]
  | succ k =>
      cases k with
      | zero => simp [classifyRenameArity]
      | succ m =>
          have hge : 2 ≤ m + 2 := by omega
          simp [classifyRenameArity, hge]

/-- Theorem 6 (complete finite domain): non-declaration references are always included regardless of `includeDecl`. -/
theorem shouldIncludeReference_nonDecl_always (includeDecl : Bool) :
    shouldIncludeReference includeDecl false = true := by
  cases includeDecl <;> rfl

end F6LspDefinition
