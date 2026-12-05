namespace F6CodegenLlvmIntWidth

inductive LlvmIntWidth where
  | i8
  | i16
  | i32
  | i64
  deriving DecidableEq, Repr

def classifyWidth (bits : Nat) : Option LlvmIntWidth :=
  match bits with
  | 8 => some .i8
  | 16 => some .i16
  | 32 => some .i32
  | 64 => some .i64
  | _ => none

def widthBits (w : LlvmIntWidth) : Nat :=
  match w with
  | .i8 => 8
  | .i16 => 16
  | .i32 => 32
  | .i64 => 64

theorem classify_roundtrip (bits : Nat) (w : LlvmIntWidth)
    (h : classifyWidth bits = some w) :
    widthBits w = bits := by
  unfold classifyWidth at h
  split at h <;> cases h <;> rfl

theorem widthBits_classify_roundtrip (w : LlvmIntWidth) :
    classifyWidth (widthBits w) = some w := by
  cases w <;> rfl

theorem classify_some_iff (bits : Nat) :
    (classifyWidth bits).isSome = true ↔ bits = 8 ∨ bits = 16 ∨ bits = 32 ∨ bits = 64 := by
  unfold classifyWidth
  split <;> simp_all

theorem classify_injective (b1 b2 : Nat) (w : LlvmIntWidth)
    (h1 : classifyWidth b1 = some w) (h2 : classifyWidth b2 = some w) :
    b1 = b2 := by
  have hb1 := classify_roundtrip b1 w h1
  have hb2 := classify_roundtrip b2 w h2
  omega

theorem widthBits_div_8 (w : LlvmIntWidth) :
    widthBits w % 8 = 0 := by
  cases w <;> decide

theorem classify_nonstandard_none (bits : Nat)
    (h8 : bits ≠ 8) (h16 : bits ≠ 16) (h32 : bits ≠ 32) (h64 : bits ≠ 64) :
    classifyWidth bits = none := by
  unfold classifyWidth
  split
  · contradiction
  · contradiction
  · contradiction
  · contradiction
  · rfl

end F6CodegenLlvmIntWidth
