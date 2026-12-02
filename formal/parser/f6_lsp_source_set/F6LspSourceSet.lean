/-!
F6 Slice 71 (`SPEC-0573`): `lang-lsp/source_set` ADR-0021 v1 header metadata precedence,
segment validation, logical path structural guards, and schema field disjointness.

Evidence level: `proved (model, unbounded)` for Theorems 1–5;
`proved (model, complete finite domain)` for Theorem 6 (zero Mathlib, zero `sorry`).
-/

namespace F6LspSourceSet

inductive SourceSetMetaError where
  | invalidSchema
  | invalidVersion
  deriving DecidableEq, Repr

def validateSourceSetMeta (schemaMatches : Bool) (version : Option Nat) :
    Except SourceSetMetaError Unit :=
  if !schemaMatches then
    .error .invalidSchema
  else if version != some 1 then
    .error .invalidVersion
  else
    .ok ()

inductive PathByte where
  | dot
  | other
  deriving DecidableEq, Repr

def segmentValid (seg : List PathByte) : Bool :=
  match seg with
  | [] => false
  | [.dot] => false
  | [.dot, .dot] => false
  | _ => true

def segmentsValid : List (List PathByte) → Bool
  | [] => true
  | s :: rest => segmentValid s && segmentsValid rest

def logicalPathValid (nonEmpty startsWithSlash hasBackslash endsWithKo : Bool)
    (segs : List (List PathByte)) : Bool :=
  nonEmpty && !startsWithSlash && !hasBackslash && endsWithKo && segmentsValid segs

inductive SourceSetField where
  | schema
  | version
  | roots
  | sources
  deriving DecidableEq, Repr

inductive SourceField where
  | root
  | logicalPath
  | uri
  | text
  deriving DecidableEq, Repr

def sourceSetFieldName : SourceSetField → String
  | .schema => "schema"
  | .version => "version"
  | .roots => "roots"
  | .sources => "sources"

def sourceFieldName : SourceField → String
  | .root => "root"
  | .logicalPath => "logicalPath"
  | .uri => "uri"
  | .text => "text"

/-- Theorem 1 (unbounded): invalid schema strictly takes precedence over any version value. -/
theorem validateSourceSetMeta_schema_precedence (v : Option Nat) :
    validateSourceSetMeta false v = .error .invalidSchema := by
  rfl

/-- Theorem 2 (unbounded): metadata succeeds iff `schemaMatches = true` and `version = some 1`. -/
theorem validateSourceSetMeta_ok_iff (schemaMatches : Bool) (v : Option Nat) :
    validateSourceSetMeta schemaMatches v = .ok () ↔ schemaMatches = true ∧ v = some 1 := by
  cases schemaMatches
  · simp [validateSourceSetMeta]
  · cases v with
    | none => simp [validateSourceSetMeta]
    | some n =>
        unfold validateSourceSetMeta
        by_cases h : n = 1
        · subst h; simp
        · simp [h]

/-- Theorem 3 (unbounded): `segmentValid` rejects empty, `.`, and `..` segments. -/
theorem segmentValid_rejects_empty_dot_dotdot :
    segmentValid [] = false ∧
    segmentValid [.dot] = false ∧
    segmentValid [.dot, .dot] = false := by
  exact ⟨rfl, rfl, rfl⟩

/-- Theorem 4 (unbounded): `segmentsValid` holds iff every segment in the list satisfies `segmentValid`. -/
theorem segmentsValid_iff_forall :
    ∀ (segs : List (List PathByte)),
      segmentsValid segs = true ↔ ∀ s ∈ segs, segmentValid s = true
  | [] => by simp [segmentsValid]
  | s :: rest => by
      simp only [segmentsValid, Bool.and_eq_true, List.mem_cons, forall_eq_or_imp]
      rw [segmentsValid_iff_forall rest]

/-- Theorem 5 (unbounded): `logicalPathValid` rejects empty, leading-slash, backslash, or non-`.ko` paths. -/
theorem logicalPathValid_structural_guards (nonEmpty startsWithSlash hasBackslash endsWithKo : Bool)
    (segs : List (List PathByte)) :
    logicalPathValid nonEmpty startsWithSlash hasBackslash endsWithKo segs = true →
      nonEmpty = true ∧ startsWithSlash = false ∧ hasBackslash = false ∧ endsWithKo = true := by
  unfold logicalPathValid
  cases nonEmpty <;> cases startsWithSlash <;> cases hasBackslash <;> cases endsWithKo <;> simp

/-- Theorem 6 (complete finite domain): ADR-0021 v1 top-level `sourceSet` field names and
per-source entry field names are completely disjoint. -/
theorem knownFieldSets_disjoint (a : SourceSetField) (b : SourceField) :
    sourceSetFieldName a ≠ sourceFieldName b := by
  cases a <;> cases b <;> decide

end F6LspSourceSet
