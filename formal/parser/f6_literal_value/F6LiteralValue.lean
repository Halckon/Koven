/-!
# F6 Slice 36: Integer Literal Magnitude Decoding Kernel

Zero-Mathlib Lean 4 (`v4.14.0`) model mirroring
`crates/lang-frontend/src/type_checking/literal_value_kernel.rs`.
-/

namespace F6LiteralValue

inductive IntegerLiteralKind where
  | unsuffixed
  | long
  | unsigned
  | unsignedLong
  deriving DecidableEq, Repr

def asciiRawDigit (byte : Nat) : Option Nat :=
  if 48 ≤ byte ∧ byte ≤ 57 then some (byte - 48)
  else if 97 ≤ byte ∧ byte ≤ 102 then some (byte - 97 + 10)
  else if 65 ≤ byte ∧ byte ≤ 70 then some (byte - 65 + 10)
  else none

def asciiDigitValue (byte : Nat) (radix : Nat) : Option Nat :=
  match asciiRawDigit byte with
  | some d => if d < radix then some d else none
  | none => none

def splitRadix : List Nat → List Nat × Nat
  | 48 :: 120 :: rest => (rest, 16) -- '0', 'x'
  | 48 :: 88 :: rest => (rest, 16)  -- '0', 'X'
  | 48 :: 98 :: rest => (rest, 2)   -- '0', 'b'
  | 48 :: 66 :: rest => (rest, 2)   -- '0', 'B'
  | bs => (bs, 10)

def stripSuffixRev : List Nat → IntegerLiteralKind → Option (List Nat)
  | rev, .unsuffixed => some rev
  | 76 :: rest, .long => some rest -- 'L'
  | 117 :: rest, .unsigned => some rest -- 'u'
  | 85 :: rest, .unsigned => some rest  -- 'U'
  | 76 :: 117 :: rest, .unsignedLong => some rest
  | 76 :: 85 :: rest, .unsignedLong => some rest
  | _, _ => none

def decodeDigitsAux (radix : Nat) : List Nat → Nat → Bool → Option Nat
  | [], acc, prevDigit => if prevDigit then some acc else none
  | b :: rest, acc, prevDigit =>
      if b = 95 then
        if !prevDigit then none else decodeDigitsAux radix rest acc false
      else
        match asciiDigitValue b radix with
        | none => none
        | some d => decodeDigitsAux radix rest (acc * radix + d) true

def decodeDigits (radix : Nat) (bs : List Nat) : Option Nat :=
  decodeDigitsAux radix bs 0 false

/-- Theorem 1 (`unbounded`): `asciiDigitValue` only accepts digits strictly less than `radix`. -/
theorem asciiDigitValue_lt_radix (byte radix d : Nat)
    (h : asciiDigitValue byte radix = some d) : d < radix := by
  unfold asciiDigitValue at h
  cases hraw : asciiRawDigit byte with
  | none => simp [hraw] at h
  | some v =>
      simp only [hraw] at h
      by_cases hlt : v < radix
      · simp only [hlt, ↓reduceIte, Option.some.injEq] at h
        subst h
        exact hlt
      · simp [hlt] at h

/-- Theorem 2 (`unbounded`): Empty, leading-underscore, consecutive-underscore, and
    trailing-underscore digit sequences are always rejected by `decodeDigits`. -/
theorem decodeDigits_rejects_malformed_underscores
    (radix : Nat) (bs : List Nat) :
    decodeDigits radix [] = none ∧
    decodeDigits radix (95 :: bs) = none ∧
    (∀ acc, decodeDigitsAux radix (95 :: 95 :: bs) acc true = none) ∧
    (∀ acc prev, decodeDigitsAux radix (bs ++ [95]) acc prev = none) := by
  refine ⟨rfl, rfl, fun _ => rfl, ?_⟩
  induction bs with
  | nil =>
      intro acc prev
      cases prev <;> rfl
  | cons b rest ih =>
      intro acc prev
      by_cases h95 : b = 95
      · subst h95
        cases prev
        · rfl
        · simp only [List.cons_append, decodeDigitsAux, ↓reduceIte, Bool.not_true, Bool.false_eq_true]
          exact ih acc false
      · simp only [List.cons_append, decodeDigitsAux, h95, ↓reduceIte]
        cases hdig : asciiDigitValue b radix with
        | none => rfl
        | some d => exact ih (acc * radix + d) true

/-- Theorem 3 (`unbounded`): Appending a valid digit `b` (value `d`) to an accepted sequence
    multiplies the decoded value by `radix` and adds `d`. -/
theorem decodeDigitsAux_append_digit (radix : Nat) (bs : List Nat) (b d : Nat)
    (hdig : asciiDigitValue b radix = some d) (hne : b ≠ 95) :
    ∀ acc prev val,
      decodeDigitsAux radix bs acc prev = some val →
      decodeDigitsAux radix (bs ++ [b]) acc prev = some (val * radix + d) := by
  induction bs with
  | nil =>
      intro acc prev val h
      cases prev
      · cases h
      · simp only [decodeDigitsAux, ↓reduceIte, Option.some.injEq] at h
        subst h
        simp [decodeDigitsAux, hne, hdig]
  | cons x rest ih =>
      intro acc prev val h
      by_cases hx : x = 95
      · subst hx
        cases prev
        · cases h
        · simp only [decodeDigitsAux, ↓reduceIte, Bool.not_true, Bool.false_eq_true] at h
          simp only [List.cons_append, decodeDigitsAux, ↓reduceIte, Bool.not_true, Bool.false_eq_true]
          exact ih acc false val h
      · simp only [decodeDigitsAux, hx, ↓reduceIte] at h
        simp only [List.cons_append, decodeDigitsAux, hx, ↓reduceIte]
        cases hxd : asciiDigitValue x radix with
        | none => simp [hxd] at h
        | some dx =>
            simp only [hxd] at h ⊢
            exact ih (acc * radix + dx) true val h

/-- Theorem 4 (`unbounded`): Inserting a single underscore between two valid digit sequences
    preserves the exact decoded value. -/
theorem decodeDigitsAux_single_underscore (radix : Nat) (prefixBs suffixBs : List Nat)
    (acc val : Nat) (prev : Bool) (hpref : decodeDigitsAux radix prefixBs acc prev = some val) :
    decodeDigitsAux radix (prefixBs ++ 95 :: suffixBs) acc prev =
      decodeDigitsAux radix suffixBs val false := by
  induction prefixBs generalizing acc prev with
  | nil =>
      cases prev
      · cases hpref
      · simp only [decodeDigitsAux, ↓reduceIte, Option.some.injEq] at hpref
        subst hpref
        rfl
  | cons x rest ih =>
      by_cases hx : x = 95
      · subst hx
        cases prev
        · cases hpref
        · simp only [decodeDigitsAux, ↓reduceIte, Bool.not_true, Bool.false_eq_true] at hpref
          simp only [List.cons_append, decodeDigitsAux, ↓reduceIte, Bool.not_true, Bool.false_eq_true]
          exact ih acc false hpref
      · simp only [decodeDigitsAux, hx, ↓reduceIte] at hpref
        simp only [List.cons_append, decodeDigitsAux, hx, ↓reduceIte]
        cases hxd : asciiDigitValue x radix with
        | none => simp [hxd] at hpref
        | some dx =>
            simp only [hxd] at hpref ⊢
            exact ih (acc * radix + dx) true hpref

/-- Theorem 5 (`unbounded`): `splitRadix` always yields a valid radix in `{2, 10, 16}` and
    reduces length by exactly 2 when a `0x`/`0X`/`0b`/`0B` prefix is present. -/
theorem splitRadix_radix_and_length (bs : List Nat) :
    let p := splitRadix bs
    (p.2 = 2 ∨ p.2 = 10 ∨ p.2 = 16) ∧
    (p.2 = 10 → p.1 = bs) ∧
    (p.2 ≠ 10 → p.1.length + 2 = bs.length) := by
  cases bs with
  | nil => simp [splitRadix]
  | cons a t =>
      cases t with
      | nil => simp [splitRadix]
      | cons b rest =>
          dsimp only [splitRadix]
          split <;> simp_all

/-- Theorem 6 (`unbounded`): `stripSuffixRev` strips exactly 0, 1, or 2 bytes according to
    `IntegerLiteralKind`. -/
theorem stripSuffixRev_length_delta (rev rest : List Nat) (kind : IntegerLiteralKind)
    (h : stripSuffixRev rev kind = some rest) :
    match kind with
    | .unsuffixed => rest.length = rev.length
    | .long => rest.length + 1 = rev.length
    | .unsigned => rest.length + 1 = rev.length
    | .unsignedLong => rest.length + 2 = rev.length := by
  cases kind with
  | unsuffixed =>
      simp only [stripSuffixRev, Option.some.injEq] at h
      subst h; rfl
  | long =>
      cases rev with
      | nil => cases h
      | cons a t =>
          by_cases ha : a = 76
          · subst ha; simp only [stripSuffixRev, Option.some.injEq] at h; subst h; simp
          · unfold stripSuffixRev at h; split at h <;> simp_all
  | unsigned =>
      cases rev with
      | nil => cases h
      | cons a t =>
          by_cases ha1 : a = 117
          · subst ha1; simp only [stripSuffixRev, Option.some.injEq] at h; subst h; simp
          · by_cases ha2 : a = 85
            · subst ha2; simp only [stripSuffixRev, Option.some.injEq] at h; subst h; simp
            · unfold stripSuffixRev at h; split at h <;> simp_all
  | unsignedLong =>
      cases rev with
      | nil => cases h
      | cons a t =>
          cases t with
          | nil => unfold stripSuffixRev at h; split at h <;> simp_all
          | cons b t2 =>
              by_cases hab1 : a = 76 ∧ b = 117
              · rcases hab1 with ⟨rfl, rfl⟩
                simp only [stripSuffixRev, Option.some.injEq] at h; subst h; simp
              · by_cases hab2 : a = 76 ∧ b = 85
                · rcases hab2 with ⟨rfl, rfl⟩
                  simp only [stripSuffixRev, Option.some.injEq] at h; subst h; simp
                · unfold stripSuffixRev at h; split at h <;> simp_all

end F6LiteralValue
