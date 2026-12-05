/-!
F6 (`SPEC-0580`): `lang-lsp/completion` snippet classification, member/top-level
visibility gates, and symbol-kind projection.

Evidence level: `proved (model, complete finite domain)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspCompletion

inductive ItemKindClass where
  | none
  | function
  | method
  | other
  deriving DecidableEq, Repr

inductive SnippetAction where
  | keepPlain
  | emptyParens
  | placeholderArg
  deriving DecidableEq, Repr

def classifySnippet (k : ItemKindClass) (hasInsert emptyParams : Bool) : SnippetAction :=
  if hasInsert then
    .keepPlain
  else
    match k with
    | .function | .method =>
        if emptyParams then .emptyParens else .placeholderArg
    | .none | .other => .keepPlain

inductive Visibility where
  | pub
  | internal
  | priv
  deriving DecidableEq, Repr

def memberAccessible (inside : Bool) (v : Visibility) : Bool :=
  inside || v != .priv

def topLevelAccessible (sameUnit : Bool) (v : Visibility) : Bool :=
  sameUnit || v == .pub || v == .internal

inductive FrontKind where
  | function
  | constant
  | variable
  | valueParam
  | forBinding
  | lambdaParam
  | field
  | enumVariant
  | classifier
  | typeParam
  | other
  deriving DecidableEq, Repr

inductive CompletionKind where
  | function
  | constant
  | variable
  | field
  | enumMember
  | cls
  | typeParam
  | text
  deriving DecidableEq, Repr

def mapCompletionKind : FrontKind → CompletionKind
  | .function => .function
  | .constant => .constant
  | .variable | .valueParam | .forBinding | .lambdaParam => .variable
  | .field => .field
  | .enumVariant => .enumMember
  | .classifier => .cls
  | .typeParam => .typeParam
  | .other => .text

/-- Theorem 1 (complete finite domain): existing `insert_text` always suppresses snippet rewriting. -/
theorem classifySnippet_existingInsert_plain (k : ItemKindClass) (emptyParams : Bool) :
    classifySnippet k true emptyParams = .keepPlain := by
  cases k <;> cases emptyParams <;> rfl

/-- Theorem 2 (complete finite domain): non-callable kinds never produce snippets. -/
theorem classifySnippet_nonCallable_plain (hasInsert emptyParams : Bool) :
    classifySnippet .none hasInsert emptyParams = .keepPlain ∧
    classifySnippet .other hasInsert emptyParams = .keepPlain := by
  cases hasInsert <;> cases emptyParams <;> exact ⟨rfl, rfl⟩

/-- Theorem 3 (complete finite domain): callable kind without existing `insert_text`
partitions exactly into `.emptyParens` / `.placeholderArg` by `emptyParams`. -/
theorem classifySnippet_callable_partition (emptyParams : Bool) :
    classifySnippet .function false emptyParams =
      (if emptyParams then .emptyParens else .placeholderArg) ∧
    classifySnippet .method false emptyParams =
      (if emptyParams then .emptyParens else .placeholderArg) := by
  cases emptyParams <;> exact ⟨rfl, rfl⟩

/-- Theorem 4 (complete finite domain): `memberAccessible` and `topLevelAccessible` agree
on every `(sameScope, visibility)` pair. -/
theorem visibility_gates_agree (sameScope : Bool) (v : Visibility) :
    memberAccessible sameScope v = topLevelAccessible sameScope v := by
  cases sameScope <;> cases v <;> rfl

/-- Theorem 5 (complete finite domain): all 4 local value/parameter kinds map to `.variable`. -/
theorem mapCompletionKind_locals_to_variable :
    mapCompletionKind .variable = .variable ∧
    mapCompletionKind .valueParam = .variable ∧
    mapCompletionKind .forBinding = .variable ∧
    mapCompletionKind .lambdaParam = .variable := by
  exact ⟨rfl, rfl, rfl, rfl⟩

/-- Theorem 6 (complete finite domain): `mapCompletionKind` is surjective onto all 8 LSP completion kinds. -/
theorem mapCompletionKind_surjective (y : CompletionKind) :
    ∃ x : FrontKind, mapCompletionKind x = y := by
  cases y
  · exact ⟨.function, rfl⟩
  · exact ⟨.constant, rfl⟩
  · exact ⟨.variable, rfl⟩
  · exact ⟨.field, rfl⟩
  · exact ⟨.enumVariant, rfl⟩
  · exact ⟨.classifier, rfl⟩
  · exact ⟨.typeParam, rfl⟩
  · exact ⟨.other, rfl⟩

end F6LspCompletion
