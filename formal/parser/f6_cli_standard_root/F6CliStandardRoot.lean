namespace F6CliStandardRoot

def candidateCount (occupied : Nat) : Nat :=
  occupied + 1

def firstFreeFrom (occupied : Nat -> Bool) : Nat -> Nat -> Option Nat
  | _, 0 => none
  | idx, fuel + 1 =>
      if occupied idx then
        firstFreeFrom occupied (idx + 1) fuel
      else
        some idx

def firstFree (occupied : Nat -> Bool) (n : Nat) : Option Nat :=
  firstFreeFrom occupied 0 n

theorem candidateCount_gt_occupied (occupied : Nat) :
    occupied < candidateCount occupied := by
  exact Nat.lt_succ_self occupied

theorem candidateCount_ge_one (occupied : Nat) :
    1 <= candidateCount occupied := by
  exact Nat.succ_le_succ (Nat.zero_le occupied)

theorem firstFree_zero_is_none (occupied : Nat -> Bool) :
    firstFree occupied 0 = none := by
  rfl

theorem firstFreeFrom_some_unoccupied (occupied : Nat -> Bool) :
    ∀ (idx fuel k : Nat), firstFreeFrom occupied idx fuel = some k -> occupied k = false
  | _, 0, _, h => by simp [firstFreeFrom] at h
  | idx, fuel + 1, k, h => by
      cases ho : occupied idx with
      | true =>
          simp [firstFreeFrom, ho] at h
          exact firstFreeFrom_some_unoccupied occupied (idx + 1) fuel k h
      | false =>
          simp [firstFreeFrom, ho] at h
          subst h
          exact ho

theorem firstFree_some_unoccupied (occupied : Nat -> Bool) (n k : Nat)
    (h : firstFree occupied n = some k) :
    occupied k = false :=
  firstFreeFrom_some_unoccupied occupied 0 n k h

theorem firstFreeFrom_some_lt_bound (occupied : Nat -> Bool) :
    ∀ (idx fuel k : Nat), firstFreeFrom occupied idx fuel = some k -> k < idx + fuel
  | _, 0, _, h => by simp [firstFreeFrom] at h
  | idx, fuel + 1, k, h => by
      cases ho : occupied idx with
      | true =>
          simp [firstFreeFrom, ho] at h
          have ih := firstFreeFrom_some_lt_bound occupied (idx + 1) fuel k h
          rw [Nat.add_assoc, Nat.add_comm 1 fuel] at ih
          exact ih
      | false =>
          simp [firstFreeFrom, ho] at h
          subst h
          exact Nat.lt_add_of_pos_right (Nat.succ_pos fuel)

end F6CliStandardRoot
