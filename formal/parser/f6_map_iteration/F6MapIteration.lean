namespace F6MapIteration

inductive IntrinsicCtor where
  | box
  | rc
  | array
  | list
  | mutableList
  | map
  | mutableMap
  | view
  deriving DecidableEq, Repr

inductive MapIterKind where
  | map
  | mutableMap
  deriving DecidableEq, Repr

def fromConstructor : IntrinsicCtor → Option MapIterKind
  | .map => some .map
  | .mutableMap => some .mutableMap
  | _ => none

def toConstructor : MapIterKind → IntrinsicCtor
  | .map => .map
  | .mutableMap => .mutableMap

def sourceAccessConsistent (originTemp accessTemp : Bool) : Bool :=
  originTemp == accessTemp

def componentEntryValid (symOk sharedOk regOk loanOk : Bool) : Bool :=
  symOk && sharedOk && regOk && loanOk

/-- 定理 1（complete finite domain）：`fromConstructor (toConstructor k) = some k`。 -/
theorem fromConstructor_toConstructor_roundtrip (k : MapIterKind) :
    fromConstructor (toConstructor k) = some k := by
  cases k <;> rfl

/-- 定理 2（complete finite domain）：若 `fromConstructor c = some k`，则 `toConstructor k = c`。 -/
theorem toConstructor_fromConstructor_roundtrip (c : IntrinsicCtor) (k : MapIterKind) :
    fromConstructor c = some k → toConstructor k = c := by
  cases c <;> cases k <;> simp [fromConstructor, toConstructor]

/-- 定理 3（complete finite domain）：非 `map`/`mutableMap` 构造器一律返回 `none`。 -/
theorem fromConstructor_nonMap_none (c : IntrinsicCtor) :
    fromConstructor c = none ↔ c ≠ .map ∧ c ≠ .mutableMap := by
  cases c <;> simp [fromConstructor]

/-- 定理 4（complete finite domain）：来源访问一致性精确等价于布尔相等。 -/
theorem sourceAccessConsistent_iff_eq (a b : Bool) :
    sourceAccessConsistent a b = true ↔ a = b := by
  cases a <;> cases b <;> simp [sourceAccessConsistent]

/-- 定理 5（complete finite domain）：分量校验门为真当且仅当四项条件全部成立。 -/
theorem componentEntryValid_exact (s sh reg loan : Bool) :
    componentEntryValid s sh reg loan = true ↔
      s = true ∧ sh = true ∧ reg = true ∧ loan = true := by
  cases s <;> cases sh <;> cases reg <;> cases loan <;> simp [componentEntryValid]

/-- 定理 6（complete finite domain）：非 `Shared` 绑定恒被分量校验门拒绝。 -/
theorem componentEntryValid_nonShared_false (s reg loan : Bool) :
    componentEntryValid s false reg loan = false := by
  cases s <;> cases reg <;> cases loan <;> rfl

end F6MapIteration
