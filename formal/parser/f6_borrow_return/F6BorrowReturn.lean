/-
  F6 Slice 41: Borrow Return Source Resolution & Text Primitive Signature Contract
  (mirrors `crates/lang-frontend/src/type_checking/borrow_result_kernel.rs`
   and `crates/lang-frontend/src/type_checking/text_primitive.rs`).
-/

namespace F6BorrowReturn

inductive ParameterMode where
  | borrow | inout | own
  deriving DecidableEq, Repr

def receiverAllowsBorrowReturn : Option ParameterMode → Bool
  | some .borrow => true
  | some .inout  => true
  | _            => false

inductive ParameterBorrowDecision where
  | selected (index : Nat)
  | ownedParameter
  | notFound
  deriving DecidableEq, Repr

def runParamBorrowAux (offset : Nat) : List (Bool × Bool) → ParameterBorrowDecision
  | [] => .notFound
  | (matchesName, isOwned) :: rest =>
      if !matchesName then
        runParamBorrowAux (offset + 1) rest
      else if isOwned then
        .ownedParameter
      else
        .selected offset

def runParameterBorrowReturn (params : List (Bool × Bool)) : ParameterBorrowDecision :=
  runParamBorrowAux 0 params

inductive TextOperandType where
  | string | int | ubyte | bytes
  deriving DecidableEq, Repr

inductive TextPrimitiveKind where
  | byteLength | byteAt | utf8ErrorOffset | copyBytes | copySlice
  deriving DecidableEq, Repr

def textPrimitiveSignature : TextPrimitiveKind → List TextOperandType × TextOperandType
  | .byteLength      => ([.string], .int)
  | .byteAt          => ([.string, .int], .ubyte)
  | .utf8ErrorOffset => ([.bytes], .int)
  | .copyBytes       => ([.bytes], .string)
  | .copySlice       => ([.string, .int, .int], .string)

/-- Theorem 1 (`complete finite domain`): Receiver borrow return is allowed iff
    receiver mode is `some .borrow` or `some .inout`. -/
theorem receiverAllowsBorrowReturn_exact (r : Option ParameterMode) :
    receiverAllowsBorrowReturn r = true ↔ (r = some .borrow ∨ r = some .inout) := by
  cases r with
  | none => decide
  | some m => cases m <;> decide

private theorem runParamBorrowAux_notFound_iff (offset : Nat) :
    ∀ ps, runParamBorrowAux offset ps = .notFound ↔ ∀ p ∈ ps, p.1 = false
  | [] => by simp [runParamBorrowAux]
  | (m, o) :: rest => by
      cases m
      · simp [runParamBorrowAux, runParamBorrowAux_notFound_iff (offset + 1) rest]
      · cases o <;> simp [runParamBorrowAux]

/-- Theorem 2 (`unbounded`): `runParameterBorrowReturn` returns `.notFound` iff
    no parameter matches the requested name. -/
theorem runParameterBorrowReturn_notFound_iff (ps : List (Bool × Bool)) :
    runParameterBorrowReturn ps = .notFound ↔ ∀ p ∈ ps, p.1 = false :=
  runParamBorrowAux_notFound_iff 0 ps

private theorem runParamBorrowAux_selected_bounds (offset : Nat) :
    ∀ ps i, runParamBorrowAux offset ps = .selected i → offset ≤ i ∧ i < offset + ps.length
  | [], i, h => by simp [runParamBorrowAux] at h
  | (m, o) :: rest, i, h => by
      cases m
      · simp only [runParamBorrowAux, Bool.not_false, ↓reduceIte] at h
        have ⟨hlo, hhi⟩ := runParamBorrowAux_selected_bounds (offset + 1) rest i h
        simp only [List.length_cons]
        omega
      · cases o
        · simp only [runParamBorrowAux, Bool.not_true, Bool.false_eq_true, ↓reduceIte,
            ParameterBorrowDecision.selected.injEq] at h
          subst h
          simp only [List.length_cons]
          omega
        · simp [runParamBorrowAux] at h

/-- Theorem 3 (`unbounded`): Any selected parameter index is strictly `< ps.length`. -/
theorem runParameterBorrowReturn_selected_lt_length (ps : List (Bool × Bool)) (i : Nat) :
    runParameterBorrowReturn ps = .selected i → i < ps.length := by
  intro h
  have ⟨_, hhi⟩ := runParamBorrowAux_selected_bounds 0 ps i h
  omega

private theorem runParamBorrowAux_append_of_ne_notFound (offset : Nat) :
    ∀ pre suf, runParamBorrowAux offset pre ≠ .notFound →
      runParamBorrowAux offset (pre ++ suf) = runParamBorrowAux offset pre
  | [], _, h => absurd rfl h
  | (m, o) :: rest, suf, h => by
      cases m
      · simp only [List.cons_append, runParamBorrowAux, Bool.not_false, ↓reduceIte] at h ⊢
        exact runParamBorrowAux_append_of_ne_notFound (offset + 1) rest suf h
      · cases o <;> simp [List.cons_append, runParamBorrowAux]

/-- Theorem 4 (`unbounded`): Once a matching parameter appears in a prefix,
    any trailing parameters cannot alter the borrow-return decision. -/
theorem runParameterBorrowReturn_ignores_suffix_after_first_match
    (pre suf : List (Bool × Bool)) (h : runParameterBorrowReturn pre ≠ .notFound) :
    runParameterBorrowReturn (pre ++ suf) = runParameterBorrowReturn pre :=
  runParamBorrowAux_append_of_ne_notFound 0 pre suf h

/-- Theorem 5 (`complete finite domain`): All 5 text primitives have non-empty arity ≤ 3
    and exact parameter/return type contracts. -/
theorem textPrimitiveSignature_arity_and_types_exact (k : TextPrimitiveKind) :
    let (ps, res) := textPrimitiveSignature k
    1 ≤ ps.length ∧ ps.length ≤ 3 ∧
    (k = .byteLength → ps = [.string] ∧ res = .int) ∧
    (k = .byteAt → ps = [.string, .int] ∧ res = .ubyte) ∧
    (k = .utf8ErrorOffset → ps = [.bytes] ∧ res = .int) ∧
    (k = .copyBytes → ps = [.bytes] ∧ res = .string) ∧
    (k = .copySlice → ps = [.string, .int, .int] ∧ res = .string) := by
  cases k <;> decide

/-- Theorem 6 (`complete finite domain`): No text primitive returns raw `Bytes`,
    and every `Bytes`-consuming primitive is unary. -/
theorem textPrimitiveSignature_result_never_bytes (k : TextPrimitiveKind) :
    let (ps, res) := textPrimitiveSignature k
    res ≠ .bytes ∧ (.bytes ∈ ps → ps.length = 1) := by
  cases k <;> decide

end F6BorrowReturn
