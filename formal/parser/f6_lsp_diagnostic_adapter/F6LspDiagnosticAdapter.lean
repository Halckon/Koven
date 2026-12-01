/-!
F6 Slice 68 (`SPEC-0570`): `lang-lsp/diagnostic_adapter` severity bijection,
snippet eligibility gate, and related-label routing.

Evidence level: 2 `proved (model, unbounded)` + 4 `proved (model, complete finite domain)`
(zero Mathlib, zero `sorry`).
-/

namespace F6LspDiagnosticAdapter

inductive FrontSeverity where
  | error
  | warning
  deriving DecidableEq, Repr

inductive LspSeverity where
  | error
  | warning
  deriving DecidableEq, Repr

def mapSeverity : FrontSeverity → LspSeverity
  | .error => .error
  | .warning => .warning

def snippetEligible (trimmedLen : Nat) (hasNewline : Bool) : Bool :=
  decide (0 < trimmedLen ∧ trimmedLen ≤ 60 ∧ hasNewline = false)

inductive RelatedLabelRoute where
  | relatedLocation
  | fallbackNote
  | unknownSource
  deriving DecidableEq, Repr

def classifyRelatedLabelRoute (hasUri isEmbedded : Bool) : RelatedLabelRoute :=
  if hasUri then
    .relatedLocation
  else if isEmbedded then
    .fallbackNote
  else
    .unknownSource

/-- Theorem 1 (complete finite domain): `mapSeverity` is injective. -/
theorem mapSeverity_injective (a b : FrontSeverity) :
    mapSeverity a = mapSeverity b → a = b := by
  cases a <;> cases b <;> decide

/-- Theorem 2 (complete finite domain): `mapSeverity` is surjective. -/
theorem mapSeverity_surjective (y : LspSeverity) :
    ∃ x : FrontSeverity, mapSeverity x = y := by
  cases y
  · exact ⟨.error, rfl⟩
  · exact ⟨.warning, rfl⟩

/-- Theorem 3 (unbounded): `snippetEligible` holds iff `1 ≤ trimmedLen ≤ 60 ∧ ¬hasNewline`. -/
theorem snippetEligible_iff (trimmedLen : Nat) (hasNewline : Bool) :
    snippetEligible trimmedLen hasNewline = true ↔
      1 ≤ trimmedLen ∧ trimmedLen ≤ 60 ∧ hasNewline = false := by
  cases hasNewline <;> simp only [snippetEligible, decide_eq_true_eq] <;> constructor <;> intro h <;> simp_all <;> omega

/-- Theorem 4 (unbounded): empty or multiline snippets are always rejected. -/
theorem snippetEligible_rejects_empty_and_newline (trimmedLen : Nat) (hasNewline : Bool) :
    (trimmedLen = 0 ∨ hasNewline = true) → snippetEligible trimmedLen hasNewline = false := by
  intro h
  simp only [snippetEligible, decide_eq_false_iff_not]
  rcases h with rfl | rfl <;> simp

/-- Theorem 5 (complete finite domain): `hasUri = true` always selects `relatedLocation`,
taking strict precedence over `isEmbedded`. -/
theorem relatedLabelRoute_uri_precedence (isEmbedded : Bool) :
    classifyRelatedLabelRoute true isEmbedded = .relatedLocation := by
  cases isEmbedded <;> rfl

/-- Theorem 6 (complete finite domain): exact partition when `hasUri = false`. -/
theorem relatedLabelRoute_missingUri_partition (isEmbedded : Bool) :
    (isEmbedded = true → classifyRelatedLabelRoute false isEmbedded = .fallbackNote) ∧
    (isEmbedded = false → classifyRelatedLabelRoute false isEmbedded = .unknownSource) := by
  cases isEmbedded <;> decide

end F6LspDiagnosticAdapter
