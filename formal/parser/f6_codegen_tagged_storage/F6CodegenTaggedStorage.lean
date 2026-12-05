namespace F6CodegenTaggedStorage

def u32Max : Nat := 4294967295

def effectiveUnitSize (unitSize : Nat) : Nat :=
  max unitSize 1

def divCeil (a b : Nat) : Nat :=
  (a + b - 1) / b

def storageUnits (maxSize unitSize : Nat) : Option Nat :=
  if divCeil maxSize (effectiveUnitSize unitSize) ≤ u32Max then
    some (divCeil maxSize (effectiveUnitSize unitSize))
  else none

theorem effectiveUnitSize_pos (unitSize : Nat) :
    0 < effectiveUnitSize unitSize := by
  unfold effectiveUnitSize
  omega

theorem storageUnits_zero_max_is_zero (unitSize : Nat) :
    storageUnits 0 unitSize = some 0 := by
  unfold storageUnits divCeil effectiveUnitSize u32Max
  have h : (max unitSize 1 - 1) / max unitSize 1 = 0 := by
    apply Nat.div_eq_of_lt
    omega
  simp [h]

theorem storageUnits_covers_max_size (maxSize unitSize units : Nat)
    (h : storageUnits maxSize unitSize = some units) :
    maxSize ≤ units * effectiveUnitSize unitSize := by
  unfold storageUnits at h
  split at h
  · cases h
    unfold divCeil
    have hb : 0 < effectiveUnitSize unitSize := effectiveUnitSize_pos unitSize
    have hdiv := Nat.div_add_mod (maxSize + effectiveUnitSize unitSize - 1) (effectiveUnitSize unitSize)
    have hmod : (maxSize + effectiveUnitSize unitSize - 1) % (effectiveUnitSize unitSize) < effectiveUnitSize unitSize :=
      Nat.mod_lt _ hb
    have hcomm :
        effectiveUnitSize unitSize * ((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) =
          ((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) * effectiveUnitSize unitSize :=
      Nat.mul_comm _ _
    omega
  · contradiction

theorem storageUnits_minimal (maxSize unitSize units : Nat)
    (h : storageUnits maxSize unitSize = some units) (hpos : 0 < units) :
    (units - 1) * effectiveUnitSize unitSize < maxSize := by
  unfold storageUnits at h
  split at h
  · cases h
    unfold divCeil at hpos ⊢
    have hb : 0 < effectiveUnitSize unitSize := effectiveUnitSize_pos unitSize
    have hdiv := Nat.div_add_mod (maxSize + effectiveUnitSize unitSize - 1) (effectiveUnitSize unitSize)
    have hcomm :
        effectiveUnitSize unitSize * ((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) =
          ((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) * effectiveUnitSize unitSize :=
      Nat.mul_comm _ _
    have hsub :
        (((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) - 1) * effectiveUnitSize unitSize + effectiveUnitSize unitSize =
          ((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) * effectiveUnitSize unitSize := by
      have h1 :
          ((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) - 1 + 1 =
            (maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize :=
        Nat.sub_add_cancel hpos
      calc
        (((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) - 1) * effectiveUnitSize unitSize + effectiveUnitSize unitSize
            = ((((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) - 1) + 1) * effectiveUnitSize unitSize := by
              rw [Nat.add_mul, Nat.one_mul]
        _ = ((maxSize + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) * effectiveUnitSize unitSize := by
              rw [h1]
    omega
  · contradiction

theorem storageUnits_unit1_iff_le_u32max (maxSize : Nat) :
    storageUnits maxSize 1 = some maxSize ↔ maxSize ≤ u32Max := by
  unfold storageUnits divCeil effectiveUnitSize
  have hmax : max 1 1 = 1 := rfl
  rw [hmax]
  simp

theorem storageUnits_monotone_in_max (m1 m2 unitSize u1 u2 : Nat)
    (hle : m1 ≤ m2)
    (h1 : storageUnits m1 unitSize = some u1)
    (h2 : storageUnits m2 unitSize = some u2) :
    u1 ≤ u2 := by
  unfold storageUnits at h1 h2
  split at h1 <;> try contradiction
  split at h2 <;> try contradiction
  cases h1; cases h2
  unfold divCeil
  have hb : 0 < effectiveUnitSize unitSize := effectiveUnitSize_pos unitSize
  apply Nat.le_of_not_lt
  intro hlt
  have hstep :
      (m2 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize + 1 ≤
        (m1 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize :=
    hlt
  have hmul :
      ((m2 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize + 1) * effectiveUnitSize unitSize ≤
        ((m1 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) * effectiveUnitSize unitSize :=
    Nat.mul_le_mul_right (effectiveUnitSize unitSize) hstep
  have hd1 := Nat.div_add_mod (m1 + effectiveUnitSize unitSize - 1) (effectiveUnitSize unitSize)
  have hd2 := Nat.div_add_mod (m2 + effectiveUnitSize unitSize - 1) (effectiveUnitSize unitSize)
  have hm2 :
      (m2 + effectiveUnitSize unitSize - 1) % effectiveUnitSize unitSize < effectiveUnitSize unitSize :=
    Nat.mod_lt _ hb
  have hc1 :
      effectiveUnitSize unitSize * ((m1 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) =
        ((m1 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) * effectiveUnitSize unitSize :=
    Nat.mul_comm _ _
  have hc2 :
      effectiveUnitSize unitSize * ((m2 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) =
        ((m2 + effectiveUnitSize unitSize - 1) / effectiveUnitSize unitSize) * effectiveUnitSize unitSize :=
    Nat.mul_comm _ _
  rw [Nat.add_mul, Nat.one_mul] at hmul
  omega

end F6CodegenTaggedStorage
