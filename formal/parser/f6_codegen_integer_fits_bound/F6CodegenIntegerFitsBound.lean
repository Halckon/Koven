/-!
# F6 Codegen Integer Fits Width Bound — Machine-Checked Proofs (SPEC-0676)
-/

namespace F6CodegenIntegerFitsBound

def integerFitsWidth (value : Int) (bits : Nat) (signed : Bool) : Bool :=
  if bits < 1 || bits > 128 then
    false
  else if signed then
    if bits == 128 then
      true
    else
      let limit : Int := Int.ofNat (2 ^ (bits - 1))
      decide (-limit ≤ value ∧ value < limit)
  else if value < 0 then
    false
  else if bits == 128 then
    true
  else
    decide (value < Int.ofNat (2 ^ bits))

def isBitwiseIntegerWidth (bits : Nat) : Bool :=
  decide (bits = 8 ∨ bits = 16 ∨ bits = 32 ∨ bits = 64)

def isKovenIntWidth (bits : Nat) (signed : Bool) : Bool :=
  decide (bits = 32) && signed

theorem integerFits_zero_width_false (v : Int) (s : Bool) :
    integerFitsWidth v 0 s = false := rfl

theorem integerFits_gt128_false (v : Int) (b : Nat) (s : Bool) (h : b > 128) :
    integerFitsWidth v b s = false := by
  unfold integerFitsWidth
  have hb : (decide (b < 1) || decide (b > 128)) = true := by simp [h]
  simp only [hb, ↓reduceIte]

theorem integerFits_unsigned_negative_false (v : Int) (b : Nat) (h : v < 0) :
    integerFitsWidth v b false = false := by
  unfold integerFitsWidth
  by_cases h1 : (decide (b < 1) || decide (b > 128)) = true
  · simp only [h1, ↓reduceIte]
  · simp only [h1, Bool.false_eq_true, ↓reduceIte, h]

theorem integerFits_zero_always_fits (b : Nat) (s : Bool) (h1 : 1 ≤ b) (h2 : b ≤ 128) :
    integerFitsWidth 0 b s = true := by
  unfold integerFitsWidth
  have hrange : (b < 1 || b > 128) = false := by
    have ha : ¬ b < 1 := Nat.not_lt.mpr h1
    have hb : ¬ b > 128 := Nat.not_lt.mpr h2
    simp [ha, hb]
  simp only [hrange, Bool.false_eq_true, ↓reduceIte]
  cases s with
  | true =>
    simp only [↓reduceIte]
    by_cases h128 : (b == 128) = true
    · simp [h128]
    · simp only [h128, Bool.false_eq_true, ↓reduceIte, decide_eq_true_eq]
      have hpos : 0 < (2 ^ (b - 1) : Nat) := Nat.pow_pos (by decide : 0 < 2)
      have hposI : (0 : Int) < Int.ofNat (2 ^ (b - 1)) := Int.ofNat_lt.mpr hpos
      exact ⟨Int.le_trans (Int.neg_nonpos_of_nonneg (Int.ofNat_nonneg _)) (Int.le_refl 0), hposI⟩
  | false =>
    simp only [Bool.false_eq_true, ↓reduceIte, Int.lt_irrefl]
    by_cases h128 : (b == 128) = true
    · simp [h128]
    · simp only [h128, Bool.false_eq_true, ↓reduceIte, decide_eq_true_eq]
      have hpos : 0 < (2 ^ b : Nat) := Nat.pow_pos (by decide : 0 < 2)
      exact Int.ofNat_lt.mpr hpos

theorem isBitwiseWidth_iff (b : Nat) :
    isBitwiseIntegerWidth b = true ↔ b = 8 ∨ b = 16 ∨ b = 32 ∨ b = 64 := by
  simp [isBitwiseIntegerWidth]

theorem isKovenInt_iff (b : Nat) (s : Bool) :
    isKovenIntWidth b s = true ↔ b = 32 ∧ s = true := by
  simp [isKovenIntWidth]

end F6CodegenIntegerFitsBound
