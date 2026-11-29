/-
  F6 第四十六片：`type_checking/nullable_when` 与 `control_body` 形式化模型。
  对应生产内核：`crates/lang-frontend/src/type_checking/nullable_when_kernel.rs`
-/

namespace F6NullableWhen

inductive WhenDomainTag where
  | empty
  | null
  | nonNull
  | nullable
  | finite
  deriving DecidableEq, Repr

inductive Atom where
  | boolVal (b : Bool)
  | null
  | enumCase (id : Nat)
  deriving DecidableEq, Repr

inductive ControlBodyStmtKind where
  | controlBody
  | expression
  | other
  deriving DecidableEq, Repr

inductive ControlBodyTailStep where
  | descendLast
  | yieldExpression
  | stop
  deriving DecidableEq, Repr

inductive NullExprShape where
  | group
  | nullLiteral
  | other
  deriving DecidableEq, Repr

inductive NullExprStep where
  | unwrapGroup
  | isNull
  | notNull
  deriving DecidableEq, Repr

def atomsContainNull : List Atom → Bool
  | [] => false
  | .null :: _ => true
  | _ :: rest => atomsContainNull rest

def whenDomainIsEmpty (tag : WhenDomainTag) (finiteLen : Nat) : Bool :=
  match tag with
  | .empty => true
  | .finite => decide (finiteLen = 0)
  | .null | .nonNull | .nullable => false

def whenDomainIsNonNull (tag : WhenDomainTag) (finiteLen : Nat) (containsNull : Bool) : Bool :=
  match tag with
  | .nonNull => true
  | .finite => decide (0 < finiteLen) && !containsNull
  | .empty | .null | .nullable => false

def functionEndSpanStart (spanEnd : Nat) (endsWithCloseBrace : Bool) : Nat :=
  if endsWithCloseBrace then spanEnd - 1 else spanEnd

def controlBodyTailStep : ControlBodyStmtKind → Bool → ControlBodyTailStep
  | .controlBody, true => .descendLast
  | .controlBody, false => .stop
  | .expression, _ => .yieldExpression
  | .other, _ => .stop

def nullExprStep : NullExprShape → NullExprStep
  | .group => .unwrapGroup
  | .nullLiteral => .isNull
  | .other => .notNull

theorem atomsContainNull_iff_mem (atoms : List Atom) :
    atomsContainNull atoms = true ↔ Atom.null ∈ atoms := by
  induction atoms with
  | nil => simp [atomsContainNull]
  | cons head tail ih =>
    cases head <;> simp [atomsContainNull, ih]

/-- 1. 无界定理：`whenDomainIsEmpty` 与 `whenDomainIsNonNull` 对任意标签、长度与标志严格互斥。 -/
theorem whenDomain_empty_and_nonNull_disjoint
    (tag : WhenDomainTag) (finiteLen : Nat) (containsNull : Bool) :
    !(whenDomainIsEmpty tag finiteLen && whenDomainIsNonNull tag finiteLen containsNull) = true := by
  cases tag
  · simp [whenDomainIsEmpty, whenDomainIsNonNull]
  · simp [whenDomainIsEmpty, whenDomainIsNonNull]
  · simp [whenDomainIsEmpty, whenDomainIsNonNull]
  · simp [whenDomainIsEmpty, whenDomainIsNonNull]
  · cases finiteLen <;> simp [whenDomainIsEmpty, whenDomainIsNonNull]

/-- 2. 无界定理：对任意长度 `atoms : List Atom`，有限域判空与判非空与列表成员关系精确等价。 -/
theorem whenDomain_finite_exact (atoms : List Atom) :
    (whenDomainIsEmpty .finite atoms.length = true ↔ atoms = []) ∧
    (whenDomainIsNonNull .finite atoms.length (atomsContainNull atoms) = true ↔
      atoms ≠ [] ∧ Atom.null ∉ atoms) := by
  constructor
  · cases atoms <;> simp [whenDomainIsEmpty]
  · rw [whenDomainIsNonNull]
    simp only [Bool.and_eq_true, decide_eq_true_eq, Bool.not_eq_true']
    constructor
    · intro ⟨hpos, hno⟩
      refine ⟨?_, ?_⟩
      · intro hnil; subst hnil; simp at hpos
      · intro hmem
        have htrue := (atomsContainNull_iff_mem atoms).mpr hmem
        rw [hno] at htrue
        contradiction
    · intro ⟨hne, hnotmem⟩
      refine ⟨Nat.pos_of_ne_zero (by intro h0; exact hne (List.eq_nil_of_length_eq_zero h0)), ?_⟩
      cases h : atomsContainNull atoms
      · rfl
      · exact False.elim (hnotmem ((atomsContainNull_iff_mem atoms).mp h))

/-- 3. 无界定理：函数尾范围起点永不超过 `spanEnd`，且当以 `}` 结尾且 `spanEnd > 0` 时精确减 1。 -/
theorem functionEndSpanStart_bounds (spanEnd : Nat) (endsWithBrace : Bool) :
    functionEndSpanStart spanEnd endsWithBrace ≤ spanEnd ∧
    (endsWithBrace = true → 0 < spanEnd → functionEndSpanStart spanEnd true + 1 = spanEnd) := by
  cases endsWithBrace
  · simp [functionEndSpanStart]
  · constructor
    · simp [functionEndSpanStart]
    · intro _ hpos
      simp [functionEndSpanStart]
      omega

/-- 4. 完整有限域定理：4 个非有限 `WhenDomainTag` 的判空与判非空真值表。 -/
theorem whenDomain_open_variants_exact (finiteLen : Nat) (containsNull : Bool) :
    whenDomainIsEmpty .empty finiteLen = true ∧
    whenDomainIsNonNull .empty finiteLen containsNull = false ∧
    whenDomainIsEmpty .null finiteLen = false ∧
    whenDomainIsNonNull .null finiteLen containsNull = false ∧
    whenDomainIsEmpty .nonNull finiteLen = false ∧
    whenDomainIsNonNull .nonNull finiteLen containsNull = true ∧
    whenDomainIsEmpty .nullable finiteLen = false ∧
    whenDomainIsNonNull .nullable finiteLen containsNull = false := by
  simp [whenDomainIsEmpty, whenDomainIsNonNull]

/-- 5. 完整有限域定理：`controlBodyTailStep` 精确划分 3 类语句与 `hasLast` 标志。 -/
theorem controlBodyTailStep_exact_partition (k : ControlBodyStmtKind) (hasLast : Bool) :
    (controlBodyTailStep k hasLast = .descendLast ↔ k = .controlBody ∧ hasLast = true) ∧
    (controlBodyTailStep k hasLast = .yieldExpression ↔ k = .expression) := by
  cases k <;> cases hasLast <;> simp [controlBodyTailStep]

/-- 6. 完整有限域定理：`nullExprStep` 精确划分 Group / NullLiteral / Other。 -/
theorem nullExprStep_exact_partition (s : NullExprShape) :
    (nullExprStep s = .unwrapGroup ↔ s = .group) ∧
    (nullExprStep s = .isNull ↔ s = .nullLiteral) ∧
    (nullExprStep s = .notNull ↔ s = .other) := by
  cases s <;> simp [nullExprStep]

end F6NullableWhen
