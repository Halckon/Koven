/-!
F6 Slice 65 (`SPEC-0567`): `lang-lsp/position_adapter` line-bounds scanning,
UTF-16 column step, and byte-range / u32-position guards.

Evidence level: `proved (model, unbounded)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspPosition

/-- Byte categories relevant to line termination: CR (13), LF (10), or Other. -/
inductive LineByte where
  | cr
  | lf
  | other
  deriving DecidableEq, Repr

/-- Structural-recursion core of `next_line_bounds` on the suffix starting at `i`. -/
def scanLineBoundsAux (i : Nat) : List LineByte → Nat × Nat
  | [] => (i, i)
  | .lf :: _ => (i, i + 1)
  | .cr :: .lf :: _ => (i, i + 2)
  | .cr :: _ => (i, i + 1)
  | .other :: rest => scanLineBoundsAux (i + 1) rest

/-- Pure model of `next_line_bounds(bytes, start)` scanning from index `start`. -/
def scanLineBounds (bytes : List LineByte) (start : Nat) : Nat × Nat :=
  scanLineBoundsAux start (bytes.drop start)

/-- UTF-16 column step decision matching `position_adapter_kernel::Utf16ColumnStep`. -/
inductive Utf16ColumnStep where
  | hit
  | splitSurrogate
  | advance (next : Nat)
  deriving DecidableEq, Repr

def utf16ColumnStep (utf16 charLenUtf16 targetCol : Nat) : Utf16ColumnStep :=
  if utf16 = targetCol then
    .hit
  else if utf16 + charLenUtf16 > targetCol then
    .splitSurrogate
  else
    .advance (utf16 + charLenUtf16)

def changeByteRangeValid (startByte endByte : Nat) : Bool :=
  decide (startByte ≤ endByte)

private theorem scanLineBoundsAux_bounds (rest : List LineByte) :
    ∀ i : Nat,
      i ≤ (scanLineBoundsAux i rest).1 ∧
      (scanLineBoundsAux i rest).1 ≤ (scanLineBoundsAux i rest).2 ∧
      (scanLineBoundsAux i rest).2 ≤ i + rest.length := by
  induction rest with
  | nil =>
    intro i; simp [scanLineBoundsAux]
  | cons b tl ih =>
    intro i
    cases b with
    | lf => simp [scanLineBoundsAux]
    | cr =>
      cases tl with
      | nil => simp [scanLineBoundsAux]
      | cons b2 tl2 =>
        cases b2 <;> simp [scanLineBoundsAux] <;> omega
    | other =>
      simp only [scanLineBoundsAux, List.length_cons]
      have h := ih (i + 1)
      omega

private theorem scanLineBoundsAux_progress_iff (rest : List LineByte) :
    ∀ i : Nat,
      (scanLineBoundsAux i rest).2 = (scanLineBoundsAux i rest).1 ↔
      (scanLineBoundsAux i rest).1 = i + rest.length := by
  induction rest with
  | nil =>
    intro i; simp [scanLineBoundsAux]
  | cons b tl ih =>
    intro i
    cases b with
    | lf => simp [scanLineBoundsAux]
    | cr =>
      cases tl with
      | nil => simp [scanLineBoundsAux]
      | cons b2 tl2 =>
        cases b2 <;> simp [scanLineBoundsAux]
    | other =>
      simp only [scanLineBoundsAux, List.length_cons]
      have h := ih (i + 1)
      have heq : i + 1 + tl.length = i + (tl.length + 1) := by omega
      rw [← heq]
      exact h

private theorem scanLineBoundsAux_step_le_two (rest : List LineByte) :
    ∀ i : Nat, (scanLineBoundsAux i rest).2 - (scanLineBoundsAux i rest).1 ≤ 2 := by
  induction rest with
  | nil => intro i; simp [scanLineBoundsAux]
  | cons b tl ih =>
    intro i
    cases b with
    | lf => simp [scanLineBoundsAux]; omega
    | cr =>
      cases tl with
      | nil => simp [scanLineBoundsAux]; omega
      | cons b2 tl2 =>
        cases b2 <;> (simp [scanLineBoundsAux]; omega)
    | other =>
      simp only [scanLineBoundsAux]
      exact ih (i + 1)

/-- Theorem 1 (unbounded): `scanLineBounds` always satisfies
`start ≤ content_end ≤ next_start ≤ bytes.length`. -/
theorem scanLineBounds_bounds (bytes : List LineByte) (start : Nat) (h : start ≤ bytes.length) :
    start ≤ (scanLineBounds bytes start).1 ∧
    (scanLineBounds bytes start).1 ≤ (scanLineBounds bytes start).2 ∧
    (scanLineBounds bytes start).2 ≤ bytes.length := by
  unfold scanLineBounds
  have hb := scanLineBoundsAux_bounds (bytes.drop start) start
  rw [List.length_drop] at hb
  omega

/-- Theorem 2 (unbounded): `next_start = content_end` iff `content_end = bytes.length`
(strict progress whenever a line terminator is found). -/
theorem scanLineBounds_progress_iff (bytes : List LineByte) (start : Nat) (h : start ≤ bytes.length) :
    (scanLineBounds bytes start).2 = (scanLineBounds bytes start).1 ↔
    (scanLineBounds bytes start).1 = bytes.length := by
  unfold scanLineBounds
  have hp := scanLineBoundsAux_progress_iff (bytes.drop start) start
  rw [List.length_drop] at hp
  have hsum : start + (bytes.length - start) = bytes.length := by omega
  rw [hsum] at hp
  exact hp

/-- Theorem 3 (unbounded): terminator width `next_start - content_end` is at most 2 bytes. -/
theorem scanLineBounds_step_le_two (bytes : List LineByte) (start : Nat) :
    (scanLineBounds bytes start).2 - (scanLineBounds bytes start).1 ≤ 2 := by
  unfold scanLineBounds
  exact scanLineBoundsAux_step_le_two (bytes.drop start) start

/-- Theorem 4 (unbounded): exact three-way partition of `utf16ColumnStep`. -/
theorem utf16ColumnStep_exact_partition (utf16 charLenUtf16 targetCol : Nat) :
    (utf16 = targetCol → utf16ColumnStep utf16 charLenUtf16 targetCol = .hit) ∧
    (utf16 ≠ targetCol ∧ targetCol < utf16 + charLenUtf16 →
      utf16ColumnStep utf16 charLenUtf16 targetCol = .splitSurrogate) ∧
    (utf16 ≠ targetCol ∧ utf16 + charLenUtf16 ≤ targetCol →
      utf16ColumnStep utf16 charLenUtf16 targetCol = .advance (utf16 + charLenUtf16)) := by
  unfold utf16ColumnStep
  refine ⟨?_, ?_, ?_⟩
  · intro heq; simp [heq]
  · intro ⟨hne, hlt⟩
    have hgt : utf16 + charLenUtf16 > targetCol := hlt
    simp [hne, hgt]
  · intro ⟨hne, hle⟩
    have hngt : ¬ (utf16 + charLenUtf16 > targetCol) := by omega
    simp [hne, hngt]

/-- Theorem 5 (unbounded): a BMP scalar (`charLenUtf16 = 1`) never splits a surrogate pair
when `utf16 ≤ targetCol`. -/
theorem utf16ColumnStep_bmp_never_splits (utf16 targetCol : Nat) (hle : utf16 ≤ targetCol) :
    utf16ColumnStep utf16 1 targetCol ≠ .splitSurrogate := by
  unfold utf16ColumnStep
  by_cases h1 : utf16 = targetCol
  · simp [h1]
  · have hngt : ¬ (utf16 + 1 > targetCol) := by omega
    simp [h1, hngt]

/-- Theorem 6 (unbounded): `changeByteRangeValid` holds iff `startByte ≤ endByte`. -/
theorem changeByteRangeValid_iff_le (startByte endByte : Nat) :
    changeByteRangeValid startByte endByte = true ↔ startByte ≤ endByte := by
  simp [changeByteRangeValid]

end F6LspPosition
