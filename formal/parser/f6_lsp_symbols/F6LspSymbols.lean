/-!
F6 Slice 72 (`SPEC-0574`): `lang-lsp/symbols` declaration namespace deduplication,
outer member span selection order, and symbol-kind projection.

Evidence level: `proved (model, unbounded)` for Theorems 3–5;
`proved (model, complete finite domain)` for Theorems 1–2 and 6 (zero Mathlib, zero `sorry`).
-/

namespace F6LspSymbols

inductive Namespace where
  | typeNs
  | valueNs
  deriving DecidableEq, Repr

def shouldReplaceDecl (existing : Option Namespace) : Bool :=
  match existing with
  | some .typeNs => false
  | _ => true

def shouldReplaceMemberSpan (best : Option Nat) (cand : Nat) : Bool :=
  match best with
  | none => true
  | some b => decide (cand > b)

inductive FrontSymbolKind where
  | function
  | constant
  | variable
  | field
  | enumVariant
  | classifier
  | typeParameter
  | other
  deriving DecidableEq, Repr

inductive LspSymbolKind where
  | function
  | constant
  | variable
  | field
  | enumMember
  | cls
  | typeParameter
  | obj
  deriving DecidableEq, Repr

def mapSymbolKind : FrontSymbolKind → LspSymbolKind
  | .function => .function
  | .constant => .constant
  | .variable => .variable
  | .field => .field
  | .enumVariant => .enumMember
  | .classifier => .cls
  | .typeParameter => .typeParameter
  | .other => .obj

/-- Theorem 1 (complete finite domain): `shouldReplaceDecl` returns `false` iff an existing
declaration is already in `Namespace.typeNs`. -/
theorem shouldReplaceDecl_iff (existing : Option Namespace) :
    shouldReplaceDecl existing = false ↔ existing = some .typeNs := by
  cases existing with
  | none => simp [shouldReplaceDecl]
  | some ns => cases ns <;> simp [shouldReplaceDecl]

/-- Theorem 2 (complete finite domain): `mapSymbolKind` is a bijection on the 8 modeled symbol kinds. -/
theorem mapSymbolKind_bijective (a b : FrontSymbolKind) :
    mapSymbolKind a = mapSymbolKind b ↔ a = b := by
  cases a <;> cases b <;> decide

/-- Theorem 3 (unbounded): any candidate span replaces `none`. -/
theorem shouldReplaceMemberSpan_none (cand : Nat) :
    shouldReplaceMemberSpan none cand = true := by
  rfl

/-- Theorem 4 (unbounded): `shouldReplaceMemberSpan (some a) b` is irreflexive. -/
theorem shouldReplaceMemberSpan_irrefl (a : Nat) :
    shouldReplaceMemberSpan (some a) a = false := by
  simp [shouldReplaceMemberSpan]

/-- Theorem 5 (unbounded): `shouldReplaceMemberSpan (some a) b` is transitive. -/
theorem shouldReplaceMemberSpan_trans (a b c : Nat)
    (h1 : shouldReplaceMemberSpan (some a) b = true)
    (h2 : shouldReplaceMemberSpan (some b) c = true) :
    shouldReplaceMemberSpan (some a) c = true := by
  simp only [shouldReplaceMemberSpan, decide_eq_true_eq] at h1 h2 ⊢
  omega

/-- Theorem 6 (complete finite domain): every `LspSymbolKind` is hit by some `FrontSymbolKind`. -/
theorem mapSymbolKind_surjective (y : LspSymbolKind) :
    ∃ x : FrontSymbolKind, mapSymbolKind x = y := by
  cases y
  · exact ⟨.function, rfl⟩
  · exact ⟨.constant, rfl⟩
  · exact ⟨.variable, rfl⟩
  · exact ⟨.field, rfl⟩
  · exact ⟨.enumVariant, rfl⟩
  · exact ⟨.classifier, rfl⟩
  · exact ⟨.typeParameter, rfl⟩
  · exact ⟨.other, rfl⟩

end F6LspSymbols
