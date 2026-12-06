namespace F6CodegenDecimalBuffer

def decimalBufferBytes : Nat := 21

def requiredBufferBytes (maxDigits : Nat) (signed : Bool) : Nat :=
  maxDigits + if signed then 1 else 0

def suffixLength (bufferBytes startSlot : Nat) : Option Nat :=
  if startSlot ≤ bufferBytes then some (bufferBytes - startSlot) else none

def thresholds : List Nat :=
  [10000000000000000000, 1000000000000000000, 100000000000000000, 10000000000000000,
   1000000000000000, 100000000000000, 10000000000000, 1000000000000,
   100000000000, 10000000000, 1000000000, 100000000,
   10000000, 1000000, 100000, 10000, 1000, 100, 10]

def digitCountGo (value : Nat) : List Nat → Nat
  | [] => 1
  | t :: ts => if value ≥ t then ts.length + 2 else digitCountGo value ts

def digitCountU64 (value : Nat) : Nat :=
  digitCountGo value thresholds

theorem bufferBytes_eq_21 : decimalBufferBytes = 21 := rfl

theorem u64_digits_fit_buffer :
    requiredBufferBytes 20 false ≤ decimalBufferBytes := by
  decide

theorem i64_signed_digits_fit_buffer :
    requiredBufferBytes 19 true ≤ decimalBufferBytes := by
  decide

theorem suffixLength_some_iff_le (bufferBytes startSlot : Nat) :
    (suffixLength bufferBytes startSlot).isSome = true ↔ startSlot ≤ bufferBytes := by
  by_cases h : startSlot ≤ bufferBytes <;> simp [suffixLength, h]

theorem suffixLength_add_start (bufferBytes startSlot len : Nat)
    (h : suffixLength bufferBytes startSlot = some len) :
    startSlot + len = bufferBytes := by
  by_cases hle : startSlot ≤ bufferBytes
  · simp [suffixLength, hle] at h
    omega
  · simp [suffixLength, hle] at h

theorem digitCountGo_bounds (value : Nat) (ts : List Nat) :
    1 ≤ digitCountGo value ts ∧ digitCountGo value ts ≤ ts.length + 1 := by
  induction ts with
  | nil => simp [digitCountGo]
  | cons t ts ih =>
    by_cases h : value ≥ t
    · simp [digitCountGo, h]
    · simp [digitCountGo, h]; omega

theorem digitCount_bounds (value : Nat) :
    1 ≤ digitCountU64 value ∧ digitCountU64 value ≤ 20 := by
  simpa [digitCountU64, thresholds] using digitCountGo_bounds value thresholds

end F6CodegenDecimalBuffer
