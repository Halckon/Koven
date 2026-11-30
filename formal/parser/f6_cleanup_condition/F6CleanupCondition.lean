namespace F6CleanupCondition

def ALWAYS : Nat := 0
def NEVER : Nat := 1

def combineBounds (conj : Bool) : Nat × Nat :=
  if conj then (ALWAYS, NEVER) else (NEVER, ALWAYS)

def reduceCombine (left right : Nat) (conj : Bool) : Option Nat :=
  let (id, abs) := combineBounds conj
  if left == abs || right == abs then
    some abs
  else if left == id || left == right then
    some right
  else if right == id then
    some left
  else
    none

def allEq (target : Nat) : List Nat → Bool
  | [] => true
  | x :: xs => (x == target) && allEq target xs

def uniformBranchTarget : List Nat → Option Nat
  | [] => none
  | x :: xs => if allEq x xs then some x else none

def whenAlternativeIndex (matched : Bool) : Nat :=
  if matched then 0 else 1

/-- 定理 1（unbounded）：吸收元在左右两侧均恒吸收任意条件编号。 -/
theorem reduceCombine_absorbing_left_right (x : Nat) (conj : Bool) :
    let (_, abs) := combineBounds conj
    reduceCombine abs x conj = some abs ∧ reduceCombine x abs conj = some abs := by
  cases conj <;> simp [combineBounds, reduceCombine, ALWAYS, NEVER]

/-- 定理 2（unbounded）：单位元在左右两侧均恒保持另一操作数不变。 -/
theorem reduceCombine_identity_left_right (x : Nat) (conj : Bool) :
    let (id, _) := combineBounds conj
    reduceCombine id x conj = some x ∧ reduceCombine x id conj = some x := by
  cases conj
  · by_cases h0 : x = 0 <;> by_cases h1 : x = 1 <;>
      simp [combineBounds, reduceCombine, ALWAYS, NEVER, h0, h1]
  · by_cases h0 : x = 0 <;> by_cases h1 : x = 1 <;>
      simp [combineBounds, reduceCombine, ALWAYS, NEVER, h0, h1]

/-- 定理 3（unbounded）：终端化简满足无界幂等律 `reduceCombine x x conj = some x`。 -/
theorem reduceCombine_idempotent (x : Nat) (conj : Bool) :
    reduceCombine x x conj = some x := by
  cases conj
  · by_cases h0 : x = 0 <;> by_cases h1 : x = 1 <;>
      simp [combineBounds, reduceCombine, ALWAYS, NEVER, h0, h1]
  · by_cases h0 : x = 0 <;> by_cases h1 : x = 1 <;>
      simp [combineBounds, reduceCombine, ALWAYS, NEVER, h0, h1]

/-- 定理 4（unbounded）：终端化简对任意 `(x, y : Nat)` 满足交换律。 -/
theorem reduceCombine_commutative (x y : Nat) (conj : Bool) :
    reduceCombine x y conj = reduceCombine y x conj := by
  by_cases hxy : x = y
  · subst hxy; rfl
  · have hyx : y ≠ x := Ne.symm hxy
    cases conj
    · by_cases hx0 : x = 0 <;> by_cases hx1 : x = 1 <;>
      by_cases hy0 : y = 0 <;> by_cases hy1 : y = 1 <;>
        simp [combineBounds, reduceCombine, ALWAYS, NEVER, hx0, hx1, hy0, hy1, hxy, hyx]
    · by_cases hx0 : x = 0 <;> by_cases hx1 : x = 1 <;>
      by_cases hy0 : y = 0 <;> by_cases hy1 : y = 1 <;>
        simp [combineBounds, reduceCombine, ALWAYS, NEVER, hx0, hx1, hy0, hy1, hxy, hyx]

/-- 定理 5（complete finite domain）：`whenAlternativeIndex` 恒小于 2，且为 0 当且仅当 `matched = true`。 -/
theorem whenAlternativeIndex_lt_two (matched : Bool) :
    whenAlternativeIndex matched < 2 ∧ (whenAlternativeIndex matched = 0 ↔ matched = true) := by
  cases matched <;> simp [whenAlternativeIndex]

private theorem allEq_iff (target : Nat) (xs : List Nat) :
    allEq target xs = true ↔ ∀ y ∈ xs, y = target := by
  induction xs with
  | nil => simp [allEq]
  | cons hd tl ih =>
    simp [allEq, ih]

/-- 定理 6（unbounded）：非空分支列表折叠为 `some x` 当且仅当后续所有元素均等于 `x`。 -/
theorem uniformBranchTarget_all_eq (x : Nat) (xs : List Nat) :
    uniformBranchTarget (x :: xs) = some x ↔ ∀ y ∈ xs, y = x := by
  simp [uniformBranchTarget, allEq_iff]

end F6CleanupCondition
