/-!
F6 Slice 67 (`SPEC-0569`): `lang-lsp/rename` offset shifting, non-overlapping edit span
validation, and slice bounds checking.

Evidence level: `proved (model, unbounded)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspRename

def shiftOffsetAux (offset newLen : Nat) (delta : Int) : List (Nat × Nat) → Nat
  | [] => Int.toNat ((offset : Int) + delta)
  | (s, e) :: rest =>
    if e ≤ offset then
      shiftOffsetAux offset newLen (delta + (newLen : Int) - ((e - s : Nat) : Int)) rest
    else if s ≤ offset then
      Int.toNat ((s : Int) + delta) + newLen
    else
      Int.toNat ((offset : Int) + delta)

def shiftOffset (offset : Nat) (edits : List (Nat × Nat)) (newLen : Nat) : Nat :=
  shiftOffsetAux offset newLen 0 edits

def editSpanValid (cursor start end_ textLen : Nat) : Bool :=
  decide (cursor ≤ start ∧ start ≤ end_ ∧ end_ ≤ textLen)

def spanSliceInBounds (start end_ textLen : Nat) : Bool :=
  decide (start ≤ end_ ∧ end_ ≤ textLen)

/-- Theorem 1 (unbounded): empty edit list leaves any offset unchanged. -/
theorem shiftOffset_nil (offset newLen : Nat) :
    shiftOffset offset [] newLen = offset := by
  simp [shiftOffset, shiftOffsetAux]

/-- Theorem 2 (unbounded): if the first edit starts strictly after `offset`, `shiftOffset`
short-circuits immediately and returns `offset` regardless of trailing edits. -/
theorem shiftOffset_after_shortCircuit (offset s e newLen : Nat) (rest : List (Nat × Nat))
    (hs : offset < s) (hle : s ≤ e) :
    shiftOffset offset ((s, e) :: rest) newLen = offset := by
  unfold shiftOffset shiftOffsetAux
  have h1 : ¬ (e ≤ offset) := by omega
  have h2 : ¬ (s ≤ offset) := by omega
  simp [h1, h2]

/-- Theorem 3 (unbounded): if `offset` falls inside `[s, e)` of the first edit, `shiftOffset`
maps it to `s + newLen` immediately. -/
theorem shiftOffset_inside_first (offset s e newLen : Nat) (rest : List (Nat × Nat))
    (hs : s ≤ offset) (he : offset < e) :
    shiftOffset offset ((s, e) :: rest) newLen = s + newLen := by
  unfold shiftOffset shiftOffsetAux
  have h1 : ¬ (e ≤ offset) := by omega
  simp [h1, hs]

/-- Theorem 4 (unbounded): single-edit exact formula for `e ≤ offset`. -/
theorem shiftOffset_single_after (offset s e newLen : Nat) (hs : s ≤ e) (he : e ≤ offset) :
    shiftOffset offset [(s, e)] newLen = offset - (e - s) + newLen := by
  simp only [shiftOffset, shiftOffsetAux, he, ↓reduceIte, Int.zero_add]
  omega

/-- Theorem 5 (unbounded): `editSpanValid` implies both `[start, end_]` and `[cursor, start]`
are valid in-bounds slices. -/
theorem editSpanValid_implies_sliceBounds (cursor start end_ textLen : Nat)
    (h : editSpanValid cursor start end_ textLen = true) :
    spanSliceInBounds start end_ textLen = true ∧
    spanSliceInBounds cursor start textLen = true := by
  simp only [editSpanValid, spanSliceInBounds, decide_eq_true_eq] at *
  omega

/-- Theorem 6 (unbounded): `spanSliceInBounds` holds iff `start ≤ end_ ∧ end_ ≤ textLen`. -/
theorem spanSliceInBounds_iff (start end_ textLen : Nat) :
    spanSliceInBounds start end_ textLen = true ↔ start ≤ end_ ∧ end_ ≤ textLen := by
  simp [spanSliceInBounds]

end F6LspRename
