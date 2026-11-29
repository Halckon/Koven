/-!
  F6 Slice 31 (`SPEC-0531`): Phase 1 `source` line-start index partitioning, span line-break
  query equivalence, UTF-16 column stepping / surrogate-pair detection, and CRLF line-content-end
  invariants.

  Covers:
  1. `partitionPoint_monotone` (unbounded over `List Nat` and `Nat`)
  2. `lineIndexForOffset_bounds_and_monotone` (unbounded over `List Nat` and `Nat`)
  3. `spanHasLineBreak_iff_exists_in_range` (unbounded over sorted `List Nat` and `Nat`)
  4. `utf16Step_bmp_and_surrogate_spec` (unbounded over `Nat`)
  5. `utf16Scan_end_and_outOfRange_spec` (unbounded over `List Nat` and `Nat`)
  6. `lineContentEnd_and_finishUtf16_spec` (unbounded over `Nat` and `Bool`)

  Evidence classification:
  - All 6 theorems: `proved (model, unbounded)`
  - Does NOT claim full-input production G4.
-/

namespace F6SourceIndex

/-! ### 1–3. Line-start partition point, line index & span line-break query (unbounded) -/

/-- Number of elements in a sorted list `ls` that are `≤ x` (models `slice::partition_point`). -/
def partitionPointLe : List Nat → Nat → Nat
  | [], _ => 0
  | a :: rest, x => if a ≤ x then 1 + partitionPointLe rest x else 0

def lineIndexForOffset (ls : List Nat) (offset : Nat) : Nat :=
  partitionPointLe ls offset - 1

def spanHasLineBreak (ls : List Nat) (start end_ : Nat) : Bool :=
  let next := partitionPointLe ls start
  match ls[next]? with
  | some s => decide (s ≤ end_)
  | none => false

/-- A list is sorted in ascending (weakly increasing) order. -/
def IsSorted : List Nat → Prop
  | [] => True
  | [_] => True
  | a :: b :: rest => a ≤ b ∧ IsSorted (b :: rest)

private theorem partitionPointLe_le_length (ls : List Nat) (x : Nat) :
    partitionPointLe ls x ≤ ls.length := by
  induction ls with
  | nil => simp [partitionPointLe]
  | cons a rest ih =>
      unfold partitionPointLe
      split
      · simp; omega
      · simp

/-- Theorem 1 (unbounded): `partitionPointLe` is monotone in the query offset `x`. -/
theorem partitionPoint_monotone (ls : List Nat) (o1 o2 : Nat) (h : o1 ≤ o2) :
    partitionPointLe ls o1 ≤ partitionPointLe ls o2 := by
  induction ls with
  | nil => simp [partitionPointLe]
  | cons a rest ih =>
      unfold partitionPointLe
      split
      · rename_i h1
        have h2 : a ≤ o2 := Nat.le_trans h1 h
        simp [h2]
        exact ih
      · simp

/-- Theorem 2 (unbounded): For any non-empty `lineStarts`, `lineIndexForOffset` is strictly
    within bounds (`< ls.length`) and monotone in `offset`. -/
theorem lineIndexForOffset_bounds_and_monotone (ls : List Nat) (hne : ls ≠ [])
    (o1 o2 : Nat) (h : o1 ≤ o2) :
    lineIndexForOffset ls o1 < ls.length ∧
    lineIndexForOffset ls o2 < ls.length ∧
    lineIndexForOffset ls o1 ≤ lineIndexForOffset ls o2 := by
  have hlen : 0 < ls.length := by
    cases ls with
    | nil => contradiction
    | cons _ _ => simp
  have hb1 := partitionPointLe_le_length ls o1
  have hb2 := partitionPointLe_le_length ls o2
  have hmono := partitionPoint_monotone ls o1 o2 h
  unfold lineIndexForOffset
  omega

private theorem isSorted_head_le_all {a : Nat} {rest : List Nat}
    (hs : IsSorted (a :: rest)) : ∀ y ∈ rest, a ≤ y := by
  induction rest generalizing a with
  | nil => intro y hy; cases hy
  | cons b tl ih =>
      intro y hy
      rcases hs with ⟨hab, htl⟩
      cases hy with
      | head => exact hab
      | tail _ hmem => exact Nat.le_trans hab (ih htl y hmem)

private theorem isSorted_tail {a : Nat} {rest : List Nat}
    (hs : IsSorted (a :: rest)) : IsSorted rest := by
  cases rest with
  | nil => trivial
  | cons _ _ => exact hs.2

/-- Theorem 3 (unbounded): For any sorted `lineStarts`, `spanHasLineBreak ls start end_` holds
    iff there exists an entry `s ∈ ls` with `start < s ∧ s ≤ end_`. -/
theorem spanHasLineBreak_iff_exists_in_range (ls : List Nat) (hs : IsSorted ls)
    (start end_ : Nat) :
    spanHasLineBreak ls start end_ = true ↔ ∃ s ∈ ls, start < s ∧ s ≤ end_ := by
  induction ls with
  | nil =>
      simp [spanHasLineBreak, partitionPointLe]
  | cons a rest ih =>
      have htail : IsSorted rest := isSorted_tail hs
      unfold spanHasLineBreak partitionPointLe
      by_cases ha : a ≤ start
      · simp only [ha, ↓reduceIte]
        have hstep : (a :: rest)[1 + partitionPointLe rest start]? = rest[partitionPointLe rest start]? := by
          simp [Nat.add_comm]
        rw [hstep]
        have hih := ih htail
        unfold spanHasLineBreak at hih
        rw [hih]
        constructor
        · rintro ⟨s, hs_in, h1, h2⟩
          exact ⟨s, List.mem_cons_of_mem a hs_in, h1, h2⟩
        · rintro ⟨s, hs_in, h1, h2⟩
          cases hs_in with
          | head => omega
          | tail _ hm => exact ⟨s, hm, h1, h2⟩
      · simp only [ha, ↓reduceIte]
        have hgt : start < a := by omega
        simp only [List.getElem?_cons_zero]
        constructor
        · intro hdec
          have hle : a ≤ end_ := of_decide_eq_true hdec
          exact ⟨a, List.mem_cons_self a rest, hgt, hle⟩
        · rintro ⟨s, hs_in, _, h2⟩
          have hal : a ≤ s := by
            cases hs_in with
            | head => exact Nat.le_refl a
            | tail _ hm => exact isSorted_head_le_all hs s hm
          have hle : a ≤ end_ := Nat.le_trans hal h2
          exact decide_eq_true hle

/-! ### 4–6. UTF-16 column stepping, scan & CRLF content end (unbounded) -/

inductive Utf16StepOutcome where
  | matched
  | insideSurrogatePair
  | cont (next : Nat)
  deriving DecidableEq, Repr

inductive Utf16Offset where
  | byte (off : Nat)
  | outOfRange
  | insideSurrogatePair
  deriving DecidableEq, Repr

def stepUtf16Column (utf16 target charLenUtf16 : Nat) : Utf16StepOutcome :=
  if utf16 = target then
    .matched
  else if utf16 + charLenUtf16 > target then
    .insideSurrogatePair
  else
    .cont (utf16 + charLenUtf16)

def finishUtf16Column (utf16 target contentEnd : Nat) : Utf16Offset :=
  if utf16 = target then .byte contentEnd else .outOfRange

def scanUtf16 (utf16 target contentEnd : Nat) : List Nat → Utf16Offset
  | [] => finishUtf16Column utf16 target contentEnd
  | len :: rest =>
      match stepUtf16Column utf16 target len with
      | .matched => .byte utf16
      | .insideSurrogatePair => .insideSurrogatePair
      | .cont next => scanUtf16 next target contentEnd rest

def lineContentEnd (end_ : Nat) (crlf : Bool) : Nat :=
  if crlf then end_ - 1 else end_

/-- Theorem 4 (unbounded): When `utf16 ≤ target`, a BMP scalar (`len = 1`) never triggers
    `.insideSurrogatePair`, and a supplementary scalar (`len = 2`) triggers `.insideSurrogatePair`
    iff `target = utf16 + 1`. -/
theorem utf16Step_bmp_and_surrogate_spec (utf16 target : Nat) (hle : utf16 ≤ target) :
    stepUtf16Column utf16 target 1 ≠ .insideSurrogatePair ∧
    (stepUtf16Column utf16 target 2 = .insideSurrogatePair ↔ target = utf16 + 1) := by
  unfold stepUtf16Column
  constructor
  · split
    · decide
    · split
      · omega
      · intro h; cases h
  · split
    · constructor
      · intro h; cases h
      · intro h; omega
    · split
      · constructor
        · intro _; omega
        · intro _; rfl
      · constructor
        · intro h; cases h
        · intro h; omega

private theorem scanUtf16_sum_helper (lens : List Nat) (utf16 contentEnd : Nat)
    (hpos : ∀ l ∈ lens, 0 < l) :
    scanUtf16 utf16 (utf16 + lens.sum) contentEnd lens = .byte contentEnd ∧
    ∀ extra : Nat, scanUtf16 utf16 (utf16 + lens.sum + extra + 1) contentEnd lens = .outOfRange := by
  induction lens generalizing utf16 with
  | nil =>
      constructor
      · simp [scanUtf16, finishUtf16Column]
      · intro extra
        simp [scanUtf16, finishUtf16Column]
        omega
  | cons l rest ih =>
      have hl : 0 < l := hpos l (List.mem_cons_self l rest)
      have hrest : ∀ x ∈ rest, 0 < x := fun x hx => hpos x (List.mem_cons_of_mem l hx)
      have hih := ih (utf16 + l) hrest
      constructor
      · unfold scanUtf16 stepUtf16Column
        have hne : ¬ (utf16 = utf16 + (l :: rest).sum) := by simp; omega
        have hng : ¬ (utf16 + l > utf16 + (l :: rest).sum) := by simp [List.sum_cons, Nat.add_assoc]
        simp only [hne, hng, ↓reduceIte]
        have hsum : utf16 + (l :: rest).sum = utf16 + l + rest.sum := by simp [Nat.add_assoc]
        rw [hsum]
        exact hih.1
      · intro extra
        unfold scanUtf16 stepUtf16Column
        have hne : ¬ (utf16 = utf16 + (l :: rest).sum + extra + 1) := by simp; omega
        have hng : ¬ (utf16 + l > utf16 + (l :: rest).sum + extra + 1) := by simp [List.sum_cons]; omega
        simp only [hne, hng, ↓reduceIte]
        have hsum : utf16 + (l :: rest).sum + extra + 1 = utf16 + l + rest.sum + extra + 1 := by
          simp [Nat.add_assoc]
        rw [hsum]
        exact hih.2 extra

/-- Theorem 5 (unbounded): For any list of positive UTF-16 character widths, scanning to
    `target = lens.sum` lands at `.byte contentEnd`, and any `target > lens.sum` returns `.outOfRange`. -/
theorem utf16Scan_end_and_outOfRange_spec (lens : List Nat) (contentEnd : Nat)
    (hpos : ∀ l ∈ lens, 0 < l) :
    scanUtf16 0 lens.sum contentEnd lens = .byte contentEnd ∧
    ∀ target : Nat, lens.sum < target → scanUtf16 0 target contentEnd lens = .outOfRange := by
  have h := scanUtf16_sum_helper lens 0 contentEnd hpos
  simp only [Nat.zero_add] at h
  refine ⟨h.1, ?_⟩
  intro target hgt
  obtain ⟨extra, rfl⟩ : ∃ extra, target = lens.sum + extra + 1 := ⟨target - lens.sum - 1, by omega⟩
  exact h.2 extra

/-- Theorem 6 (unbounded): `lineContentEnd` strips exactly 1 byte iff `crlf = true`, and
    `finishUtf16Column` returns `.byte contentEnd` iff `utf16 = target`. -/
theorem lineContentEnd_and_finishUtf16_spec (end_ utf16 target contentEnd : Nat) (crlf : Bool) :
    lineContentEnd end_ crlf ≤ end_ ∧
    (crlf = false → lineContentEnd end_ crlf = end_) ∧
    (crlf = true → end_ > 0 → lineContentEnd end_ crlf + 1 = end_) ∧
    (finishUtf16Column utf16 target contentEnd = .byte contentEnd ↔ utf16 = target) := by
  unfold lineContentEnd finishUtf16Column
  refine ⟨?_, ?_, ?_, ?_⟩
  · cases crlf <;> simp
  · intro h; simp [h]
  · intro h hpos; simp [h]; omega
  · by_cases h : utf16 = target <;> simp [h]

end F6SourceIndex
