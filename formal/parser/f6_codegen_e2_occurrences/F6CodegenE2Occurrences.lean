namespace F6CodegenE2Occurrences

inductive Arity where
  | single
  | pair
  deriving DecidableEq, Repr

def classifyArity (n : Nat) : Option Arity :=
  match n with
  | 1 => some .single
  | 2 => some .pair
  | _ => none

def arityCount (a : Arity) : Nat :=
  match a with
  | .single => 1
  | .pair => 2

def pairBijective (sameKey sameId : Bool) : Bool :=
  sameKey == sameId

def callerSlotOk (idx : Nat) (a : Arity) (keysMatch : Bool) : Bool :=
  (idx < arityCount a) && keysMatch

theorem classifyArity_some_iff (n : Nat) :
    (classifyArity n).isSome = true ↔ n = 1 ∨ n = 2 := by
  unfold classifyArity
  split <;> simp_all

theorem classifyArity_zero_and_ge3_none (n : Nat) (h : n = 0 ∨ n ≥ 3) :
    classifyArity n = none := by
  unfold classifyArity
  split
  · omega
  · omega
  · rfl

theorem arityCount_classify_roundtrip (a : Arity) :
    classifyArity (arityCount a) = some a := by
  cases a <;> rfl

theorem pairBijective_iff_eq (sameKey sameId : Bool) :
    pairBijective sameKey sameId = true ↔ sameKey = sameId := by
  cases sameKey <;> cases sameId <;> decide

theorem pairBijective_refl (b : Bool) :
    pairBijective b b = true := by
  cases b <;> decide

theorem callerSlot_bounds_exact (idx : Nat) (a : Arity) (keysMatch : Bool) :
    callerSlotOk idx a keysMatch = true ↔ idx < arityCount a ∧ keysMatch = true := by
  simp [callerSlotOk, Bool.and_eq_true]

end F6CodegenE2Occurrences
