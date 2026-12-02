namespace F6CallableProvenance

inductive OriginValue where
  | bottom
  | known (id : Nat)
  | unknown
  deriving DecidableEq, Repr

def join : OriginValue → OriginValue → OriginValue
  | .bottom, v => v
  | v, .bottom => v
  | .known a, .known b => if a == b then .known a else .unknown
  | _, _ => .unknown

def rank : OriginValue → Nat
  | .bottom => 0
  | .known _ => 1
  | .unknown => 2

def fromLeaf (origin : Nat) (isValid : Bool) : OriginValue :=
  if isValid then .known origin else .unknown

def intoKnown : OriginValue → Option Nat
  | .known id => some id
  | _ => none

/-- 定理 1（unbounded）：平坦来源半格的 `join` 满足交换律。 -/
theorem join_comm (a b : OriginValue) : join a b = join b a := by
  cases a with
  | bottom => cases b <;> rfl
  | unknown => cases b <;> rfl
  | known x =>
    cases b with
    | bottom => rfl
    | unknown => rfl
    | known y =>
      by_cases h : x = y
      · subst h; simp [join]
      · have hyx : y ≠ x := Ne.symm h
        simp [join, h, hyx]

/-- 定理 2（unbounded）：平坦来源半格的 `join` 满足结合律。 -/
theorem join_assoc (a b c : OriginValue) : join (join a b) c = join a (join b c) := by
  cases a with
  | bottom => simp [join]
  | unknown =>
    cases b with
    | bottom => cases c <;> rfl
    | unknown => cases c <;> rfl
    | known y =>
      cases c with
      | bottom => rfl
      | unknown => rfl
      | known z => by_cases h : y = z <;> simp [join, h]
  | known x =>
    cases b with
    | bottom => simp [join]
    | unknown => cases c <;> rfl
    | known y =>
      cases c with
      | bottom => by_cases h : x = y <;> simp [join, h]
      | unknown => by_cases h : x = y <;> simp [join, h]
      | known z =>
        by_cases hxy : x = y
        · subst hxy
          by_cases hxz : x = z <;> simp [join, hxz]
        · by_cases hyz : y = z
          · subst hyz; simp [join, hxy]
          · simp [join, hxy, hyz]

/-- 定理 3（unbounded）：平坦来源半格的 `join` 满足幂等律。 -/
theorem join_idem (a : OriginValue) : join a a = a := by
  cases a <;> simp [join]

/-- 定理 4（unbounded）：`bottom` 为单位元，`unknown` 为吸收元。 -/
theorem join_bottom_and_top (a : OriginValue) :
    join .bottom a = a ∧ join .unknown a = .unknown := by
  cases a <;> simp [join]

/-- 定理 5（unbounded）：半格秩单调递增且严格受限于高度 2（每节点最多上升两次）。 -/
theorem join_height_bound (a b : OriginValue) :
    rank a ≤ rank (join a b) ∧ rank (join a b) ≤ 2 := by
  cases a with
  | bottom =>
    cases b <;> simp [join, rank]
  | unknown =>
    cases b <;> simp [join, rank]
  | known x =>
    cases b with
    | bottom => simp [join, rank]
    | unknown => simp [join, rank]
    | known y =>
      by_cases h : x = y <;> simp [join, rank, h]

/-- 定理 6（unbounded）：叶子构造与唯一来源提取精确互逆。 -/
theorem leaf_and_extract_exact (o : Nat) :
    intoKnown (fromLeaf o true) = some o ∧ intoKnown (fromLeaf o false) = none := by
  simp [fromLeaf, intoKnown]

end F6CallableProvenance
