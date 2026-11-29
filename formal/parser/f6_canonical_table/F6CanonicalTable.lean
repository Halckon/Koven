namespace F6CanonicalTable

inductive InternSlot where
  | existing (idx : Nat)
  | append (idx : Nat)
  deriving DecidableEq, Repr

def planInternSlot (existingIdx : Option Nat) (currentLen : Nat) : InternSlot :=
  match existingIdx with
  | some i => .existing i
  | none => .append currentLen

def postInternLen (existingIdx : Option Nat) (currentLen : Nat) : Nat :=
  match planInternSlot existingIdx currentLen with
  | .existing _ => currentLen
  | .append _ => currentLen + 1

def suffixSplitCounts (currentLen checkpoint : Nat) : Option (Nat × Nat) :=
  if checkpoint ≤ currentLen then
    some (checkpoint, currentLen - checkpoint)
  else
    none

def validEntryIndex (idx len : Nat) : Option Nat :=
  if idx < len then some idx else none

/-- 定理 1（unbounded）：命中既有条目时复用原索引且表长不变。 -/
theorem internSlot_existing_preserves_index (i len : Nat) :
    planInternSlot (some i) len = .existing i ∧ postInternLen (some i) len = len := by
  simp [planInternSlot, postInternLen]

/-- 定理 2（unbounded）：未命中时在表尾 `len` 追加，且表长严格加 1。 -/
theorem internSlot_fresh_appends_at_len (len : Nat) :
    planInternSlot none len = .append len ∧ postInternLen none len = len + 1 := by
  simp [planInternSlot, postInternLen]

/-- 定理 3（unbounded）：合法 `checkpoint ≤ len` 时，截断计数精确守恒 `cp + (len - cp) = len`。 -/
theorem suffixSplit_valid_exact (len cp : Nat) (h : cp ≤ len) :
    suffixSplitCounts len cp = some (cp, len - cp) ∧ cp + (len - cp) = len := by
  constructor
  · simp [suffixSplitCounts, h]
  · exact Nat.add_sub_of_le h

/-- 定理 4（unbounded）：越界 `len < cp` 时，`suffixSplitCounts` 恒返回 `none`。 -/
theorem suffixSplit_outOfBounds_none (len cp : Nat) (h : len < cp) :
    suffixSplitCounts len cp = none := by
  have hnot : ¬ (cp ≤ len) := Nat.not_le_of_gt h
  simp [suffixSplitCounts, hnot]

/-- 定理 5（unbounded）：在当前表尾截断时移除数量恒为 0。 -/
theorem suffixSplit_at_len_removes_zero (len : Nat) :
    suffixSplitCounts len len = some (len, 0) := by
  simp [suffixSplitCounts]

/-- 定理 6（unbounded）：索引有效当且仅当严格小于表长，否则返回 `none`。 -/
theorem validEntryIndex_iff_lt (idx len : Nat) :
    (validEntryIndex idx len = some idx ↔ idx < len) ∧
    (validEntryIndex idx len = none ↔ len ≤ idx) := by
  constructor
  · by_cases h : idx < len <;> simp [validEntryIndex, h]
  · by_cases h : idx < len
    · have hnot : ¬ (len ≤ idx) := Nat.not_le_of_gt h
      simp [validEntryIndex, h, hnot]
    · have hle : len ≤ idx := Nat.le_of_not_gt h
      simp [validEntryIndex, h, hle]

end F6CanonicalTable
