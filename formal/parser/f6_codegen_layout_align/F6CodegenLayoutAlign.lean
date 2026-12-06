namespace F6CodegenLayoutAlign

def alignUp (v a : Nat) : Option Nat :=
  if a = 0 then none
  else if v % a = 0 then some v
  else some (v + (a - v % a))

def unsignedMax (bits : Nat) : Nat :=
  if bits = 0 then 0
  else if bits < 128 then 2 ^ bits - 1
  else 2 ^ 128 - 1

inductive StepError where
  | zeroAlignment
  | exceedsTarget
  deriving DecidableEq, Repr

def stepField (size maxAlign fieldSize fieldAlign targetMax : Nat) :
    Except StepError (Nat × Nat) :=
  match alignUp size fieldAlign with
  | none => .error .zeroAlignment
  | some aligned =>
      let nextSize := aligned + fieldSize
      if nextSize > targetMax then .error .exceedsTarget
      else .ok (nextSize, max maxAlign fieldAlign)

theorem alignUp_zero_none (v : Nat) :
    alignUp v 0 = none := by
  simp [alignUp]

theorem alignUp_ge_and_mod_zero (v a out : Nat) (h : alignUp v a = some out) :
    v ≤ out ∧ out % a = 0 := by
  unfold alignUp at h
  split at h
  · contradiction
  · rename_i ha
    have ha_pos : 0 < a := Nat.pos_of_ne_zero ha
    split at h
    · rename_i hr
      cases h
      exact ⟨Nat.le_refl v, hr⟩
    · cases h
      constructor
      · exact Nat.le_add_right v (a - v % a)
      · have hmod : v % a < a := Nat.mod_lt v ha_pos
        have hsum : v + (a - v % a) = (v / a + 1) * a := by
          have hdiv := Nat.div_add_mod v a
          rw [Nat.add_mul, Nat.one_mul, Nat.mul_comm (v / a) a]
          omega
        rw [hsum, Nat.mul_mod_left]

theorem alignUp_idempotent (v a out : Nat) (h : alignUp v a = some out) :
    alignUp out a = some out := by
  have ⟨_, hmod⟩ := alignUp_ge_and_mod_zero v a out h
  unfold alignUp at h ⊢
  split at h
  · contradiction
  · rename_i ha
    simp [ha, hmod]

theorem unsignedMax_zero :
    unsignedMax 0 = 0 := by
  simp [unsignedMax]

theorem unsignedMax_lt_pow2 (bits : Nat) (h : bits < 128) :
    unsignedMax bits < 2 ^ 128 := by
  unfold unsignedMax
  split
  · simp
  · simp [h]
    have hpow : 2 ^ bits ≤ 2 ^ 128 := Nat.pow_le_pow_right (by decide) (Nat.le_of_lt h)
    have hpos : 0 < 2 ^ bits := Nat.pow_pos (by decide)
    omega

theorem stepField_zeroAlign_err (size maxAlign fieldSize targetMax : Nat) :
    stepField size maxAlign fieldSize 0 targetMax = .error .zeroAlignment := by
  simp [stepField, alignUp]

end F6CodegenLayoutAlign
