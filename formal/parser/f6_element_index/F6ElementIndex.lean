namespace F6ElementIndex

def maxI128Nat : Nat := 170141183460469231731687303715884105727
def maxI128 : Int := 170141183460469231731687303715884105727
def minI128 : Int := -170141183460469231731687303715884105728

inductive ElementIndexIdentity where
  | known (value : Int)
  | unknown
  deriving DecidableEq, Repr

def foldIntegerMagnitude (magnitude : Option Nat) : Option Int :=
  match magnitude with
  | none => none
  | some m => if m <= maxI128Nat then some (Int.ofNat m) else none

def foldPrefixMinus (operand : Option Int) : Option Int :=
  match operand with
  | none => none
  | some v =>
    let neg := -v
    if minI128 <= neg && neg <= maxI128 then some neg else none

def foldPrefixPlus (operand : Option Int) : Option Int :=
  operand

def indexIdentityFromValue (value : Option Int) : ElementIndexIdentity :=
  match value with
  | some v => .known v
  | none => .unknown

def foldPrefixIdentity (isMinus : Bool) (operand : ElementIndexIdentity) : ElementIndexIdentity :=
  let raw := match operand with
    | .known v => some v
    | .unknown => none
  let folded := if isMinus then foldPrefixMinus raw else foldPrefixPlus raw
  indexIdentityFromValue folded

/-- 定理 1（unbounded）：无符号幅值转换成功当且仅当 `m ≤ 2^127 - 1`。 -/
theorem foldIntegerMagnitude_some_iff_le_max (m : Nat) :
    foldIntegerMagnitude (some m) = some (Int.ofNat m) ↔ m ≤ maxI128Nat := by
  unfold foldIntegerMagnitude
  by_cases h : m ≤ maxI128Nat
  · simp [h]
  · simp [h]

/-- 定理 2（unbounded）：一元正号在任意 `Option Int` 上恒为恒等映射。 -/
theorem foldPrefixPlus_identity (x : Option Int) :
    foldPrefixPlus x = x := by
  rfl

/-- 定理 3（unbounded）：在 `i128` 值域 `[minI128, maxI128]` 内，取反溢出（返回 `none`）当且仅当 `x = minI128`。 -/
theorem foldPrefixMinus_overflow_iff_min (x : Int) (hlo : minI128 ≤ x) (hhi : x ≤ maxI128) :
    foldPrefixMinus (some x) = none ↔ x = minI128 := by
  unfold foldPrefixMinus minI128 maxI128 at *
  by_cases heq : x = -170141183460469231731687303715884105728
  · subst heq
    simp
  · have h1 : -170141183460469231731687303715884105728 ≤ -x := by omega
    have h2 : -x ≤ 170141183460469231731687303715884105727 := by omega
    simp [heq, h1, h2]

/-- 定理 4（unbounded）：在 `i128` 非最小值域 `(minI128, maxI128]` 上，两次受检取反构成精确对合律。 -/
theorem foldPrefixMinus_involutive_nonMin (x : Int) (hlo : minI128 < x) (hhi : x ≤ maxI128) :
    foldPrefixMinus (foldPrefixMinus (some x)) = some x := by
  unfold foldPrefixMinus minI128 maxI128 at *
  have h1 : -170141183460469231731687303715884105728 ≤ -x := by omega
  have h2 : -x ≤ 170141183460469231731687303715884105727 := by omega
  simp [h1, h2]
  omega

/-- 定理 5（complete finite domain）：`Unknown` 对任意一元符号折叠均保持吸收。 -/
theorem foldPrefixIdentity_unknown_absorbing (isMinus : Bool) :
    foldPrefixIdentity isMinus .unknown = .unknown := by
  cases isMinus <;> rfl

/-- 定理 6（unbounded）：`indexIdentityFromValue` 与 `foldPrefixIdentity false` 在任意已知整数上保持恒等。 -/
theorem foldPrefixIdentity_plus_known (x : Int) :
    foldPrefixIdentity false (.known x) = .known x := by
  rfl

end F6ElementIndex
