/-!
# F6 Slice 34: Name Resolution Scope Chain, Insertion, Overload & Reference Precedence Kernel

Zero-Mathlib Lean 4 (`v4.14.0`) model mirroring `crates/lang-frontend/src/name_resolution/kernel.rs`
and `ExternalDeclarations::has_compatible_ids` in `crates/lang-frontend/src/name_resolution/model.rs`.
-/

namespace F6NameResolution

inductive Namespace where
  | type
  | value
  deriving DecidableEq, Repr

inductive ExternalSymbolKind where
  | type
  | value
  | function
  deriving DecidableEq, Repr

inductive ExistingBindingKind where
  | single
  | functions
  deriving DecidableEq, Repr

inductive ExternalDeclareAction where
  | insertSingle
  | insertFunctions
  | appendOverload
  | conflict
  deriving DecidableEq, Repr

inductive ScopeInsertAction where
  | insertSingle
  | insertFunctions
  | appendOverload
  | replaceSyntheticIt
  | duplicate
  deriving DecidableEq, Repr

inductive ReferenceResolutionStage where
  | lexical
  | external
  | payloadCandidates
  | laterLocal
  | unresolved
  deriving DecidableEq, Repr

inductive SymbolKind where
  | classifier
  | objectValue
  | typeParameter
  | variable
  | constant
  | function
  | field
  | enumVariant
  | enumCaseType
  | valueParameter
  | lambdaParameter
  | forBinding
  | destructuringBinding
  deriving DecidableEq, Repr

def externalNamespace : ExternalSymbolKind → Namespace
  | .type => .type
  | .value => .value
  | .function => .value

def decideExternalDeclare :
    Option ExistingBindingKind → ExternalSymbolKind → ExternalDeclareAction
  | none, .function => .insertFunctions
  | none, .type => .insertSingle
  | none, .value => .insertSingle
  | some .functions, .function => .appendOverload
  | some _, _ => .conflict

def decideScopeInsert
    (existing : Option ExistingBindingKind)
    (isFunction firstIsSynthetic isImplicitItName : Bool) : ScopeInsertAction :=
  match existing, isFunction with
  | none, true => .insertFunctions
  | none, false => .insertSingle
  | some .functions, true => .appendOverload
  | some _, false =>
      if firstIsSynthetic && isImplicitItName then .replaceSyntheticIt else .duplicate
  | some _, true => .duplicate

def selectReferenceResolution
    (hasLexical hasExternal : Bool)
    (ns : Namespace)
    (hasPayload hasLater : Bool) : ReferenceResolutionStage :=
  if hasLexical then
    .lexical
  else if hasExternal then
    .external
  else if ns == .value then
    if hasPayload then
      .payloadCandidates
    else if hasLater then
      .laterLocal
    else
      .unresolved
  else
    .unresolved

def isForbiddenCompanionConstantBinding
    (ns : Namespace) (bindingIsFunctions : Bool) (singleKind : Option SymbolKind) : Bool :=
  if bindingIsFunctions then
    ns == .value
  else
    match singleKind with
    | some .field => true
    | some .typeParameter => true
    | _ => false

/-- Acyclic strictly-decreasing lexical scope chain walk with explicit termination. -/
def lookupScopeChainAux (parent : Nat → Option Nat) (hit : Nat → Bool) :
    Nat → Nat → Option Nat
  | 0, _ => none
  | fuel + 1, cur =>
      if hit cur then
        some cur
      else
        match parent cur with
        | some p => if p < cur then lookupScopeChainAux parent hit fuel p else none
        | none => none

def lookupScopeChain (parent : Nat → Option Nat) (hit : Nat → Bool) (start : Nat) : Option Nat :=
  lookupScopeChainAux parent hit (start + 1) start

/-- Reachability along strictly-decreasing parent links in at most `fuel` steps. -/
def chainFrom (parent : Nat → Option Nat) : Nat → Nat → List Nat
  | 0, _ => []
  | fuel + 1, cur =>
      cur :: match parent cur with
             | some p => if p < cur then chainFrom parent fuel p else []
             | none => []

theorem lookupScopeChainAux_eq_find (parent : Nat → Option Nat) (hit : Nat → Bool) :
    ∀ fuel cur,
      lookupScopeChainAux parent hit fuel cur = (chainFrom parent fuel cur).find? hit
  | 0, _ => rfl
  | fuel + 1, cur => by
      simp only [lookupScopeChainAux, chainFrom, List.find?]
      cases h : hit cur
      · cases hp : parent cur with
        | none => rfl
        | some p =>
            by_cases hlt : p < cur
            · simp [hlt, lookupScopeChainAux_eq_find parent hit fuel p]
            · simp [hlt]
      · rfl

/-- Theorem 1 (`unbounded`): For any strictly-decreasing parent function and arbitrary hit
    predicate, `lookupScopeChain` returns `some s` iff `s` is the first (innermost) hitting
    scope along the ancestor chain from `start`, and `none` iff no ancestor hits. -/
theorem lookupScopeChain_sound_and_innermost
    (parent : Nat → Option Nat) (hit : Nat → Bool) (start : Nat) :
    lookupScopeChain parent hit start = (chainFrom parent (start + 1) start).find? hit ∧
    (lookupScopeChain parent hit start = none ↔
      ∀ s ∈ chainFrom parent (start + 1) start, hit s = false) := by
  have heq := lookupScopeChainAux_eq_find parent hit (start + 1) start
  refine ⟨heq, ?_⟩
  unfold lookupScopeChain
  rw [heq]
  simp [List.find?_eq_none]

/-- Prefix-compatibility of append-only external declaration tables. -/
def compatiblePrefix {α : Type} (xs ys : List α) : Prop :=
  xs.take (min xs.length ys.length) = ys.take (min xs.length ys.length)

/-- Theorem 2 (`unbounded`): Prefix compatibility of external declaration tables is reflexive,
    symmetric, and preserved under arbitrary appends. -/
theorem compatiblePrefix_refl_symm_append {α : Type} (xs ys suffix : List α) :
    compatiblePrefix xs xs ∧
    (compatiblePrefix xs ys → compatiblePrefix ys xs) ∧
    compatiblePrefix xs (xs ++ suffix) := by
  refine ⟨rfl, ?_, ?_⟩
  · intro h
    unfold compatiblePrefix at h ⊢
    rw [Nat.min_comm]
    exact h.symm
  · unfold compatiblePrefix
    have hmin : min xs.length (xs ++ suffix).length = xs.length := by
      simp [Nat.min_eq_left]
    rw [hmin, List.take_length, List.take_left]

/-- Theorem 3 (`complete finite domain`): Exact namespace routing and overload/conflict rule
    for `NameEnvironment::declare`. -/
theorem decideExternalDeclare_namespace_and_overload
    (existing : Option ExistingBindingKind) (kind : ExternalSymbolKind) :
    (externalNamespace kind = .type ↔ kind = .type) ∧
    (decideExternalDeclare existing kind = .appendOverload ↔
      existing = some .functions ∧ kind = .function) ∧
    (decideExternalDeclare existing kind = .conflict ↔
      existing.isSome ∧ ¬(existing = some .functions ∧ kind = .function)) := by
  cases existing with
  | none => cases kind <;> decide
  | some b => cases b <;> cases kind <;> decide

/-- Theorem 4 (`complete finite domain`): Exact partition of scope insertion, function overload
    appending, implicit-`it` replacement, and duplicate detection. -/
theorem decideScopeInsert_exact_partition
    (existing : Option ExistingBindingKind)
    (isFunction firstIsSynthetic isImplicitItName : Bool) :
    (decideScopeInsert existing isFunction firstIsSynthetic isImplicitItName = .appendOverload ↔
      existing = some .functions ∧ isFunction = true) ∧
    (decideScopeInsert existing isFunction firstIsSynthetic isImplicitItName = .replaceSyntheticIt ↔
      existing.isSome ∧ isFunction = false ∧ firstIsSynthetic = true ∧ isImplicitItName = true) ∧
    (decideScopeInsert existing isFunction firstIsSynthetic isImplicitItName = .insertSingle ↔
      existing = none ∧ isFunction = false) ∧
    (decideScopeInsert existing isFunction firstIsSynthetic isImplicitItName = .insertFunctions ↔
      existing = none ∧ isFunction = true) := by
  cases existing with
  | none => cases isFunction <;> cases firstIsSynthetic <;> cases isImplicitItName <;> decide
  | some b => cases b <;> cases isFunction <;> cases firstIsSynthetic <;> cases isImplicitItName <;> decide

/-- Theorem 5 (`complete finite domain`): Reference resolution precedence and `Type` namespace
    isolation from payload candidates and later-local diagnostics. -/
theorem selectReferenceResolution_precedence_and_type_isolation
    (hasLexical hasExternal : Bool) (ns : Namespace) (hasPayload hasLater : Bool) :
    (hasLexical = true →
      selectReferenceResolution hasLexical hasExternal ns hasPayload hasLater = .lexical) ∧
    (hasLexical = false → hasExternal = true →
      selectReferenceResolution hasLexical hasExternal ns hasPayload hasLater = .external) ∧
    (ns = .type →
      selectReferenceResolution hasLexical hasExternal ns hasPayload hasLater ≠ .payloadCandidates ∧
      selectReferenceResolution hasLexical hasExternal ns hasPayload hasLater ≠ .laterLocal) := by
  cases hasLexical <;> cases hasExternal <;> cases ns <;> cases hasPayload <;> cases hasLater <;> decide

/-- Theorem 6 (`complete finite domain`): Exact companion-constant forbidden instance-binding
    predicate across all 13 `SymbolKind` variants and both namespaces. -/
theorem isForbiddenCompanionConstantBinding_exact
    (ns : Namespace) (bindingIsFunctions : Bool) (singleKind : Option SymbolKind) :
    isForbiddenCompanionConstantBinding ns bindingIsFunctions singleKind = true ↔
      (bindingIsFunctions = true ∧ ns = .value) ∨
      (bindingIsFunctions = false ∧ (singleKind = some .field ∨ singleKind = some .typeParameter)) := by
  cases ns <;> cases bindingIsFunctions <;> cases singleKind with
  | none => decide
  | some k => cases k <;> decide

end F6NameResolution
