/-!
F6 Slice 66 (`SPEC-0568`): `lang-lsp/semantic_tokens` delta encoding,
diff token window scaling, and nominal/local symbol classification.

Evidence level: 5 `proved (model, unbounded)` + 1 `proved (model, complete finite domain)`
(zero Mathlib, zero `sorry`).
-/

namespace F6LspSemanticTokens

def deltaEncodeStep (prev : Option (Nat × Nat × Nat)) (line col length : Nat) :
    Option (Nat × Nat × (Nat × Nat × Nat)) :=
  if length = 0 then
    none
  else
    match prev with
    | some (pl, pc, pe) =>
      if line < pl then
        none
      else if line = pl then
        if col < pe ∨ col < pc then
          none
        else
          some (0, col - pc, (line, col, col + length))
      else
        some (line - pl, col, (line, col, col + length))
    | none => some (line, col, (line, col, col + length))

def diffTokenWindow (prevLen nextLen prefixLen suffixLen : Nat) :
    Option (Nat × Nat × Nat × Nat) :=
  if prefixLen ≤ prevLen ∧ prefixLen ≤ nextLen ∧
     suffixLen ≤ prevLen - prefixLen ∧ suffixLen ≤ nextLen - prefixLen then
    some (prefixLen * 5, (prevLen - prefixLen - suffixLen) * 5, prefixLen, nextLen - suffixLen)
  else
    none

inductive NominalKind where
  | classKind
  | valueClass
  | interfaceKind
  | enumClass
  | objectKind
  deriving DecidableEq, Repr

def nominalKindTokenType : NominalKind → Nat
  | .interfaceKind => 2
  | .enumClass => 3
  | .classKind | .valueClass | .objectKind => 1

/-- Theorem 1 (unbounded): zero-length spans are always skipped. -/
theorem deltaEncodeStep_zero_length_none (prev : Option (Nat × Nat × Nat)) (line col : Nat) :
    deltaEncodeStep prev line col 0 = none := by
  simp [deltaEncodeStep]

/-- Theorem 2 (unbounded): overlapping same-line spans (`col < prevEnd`) are always skipped. -/
theorem deltaEncodeStep_same_line_overlap_none (pl pc pe col length : Nat) (h : col < pe) :
    deltaEncodeStep (some (pl, pc, pe)) pl col length = none := by
  unfold deltaEncodeStep
  by_cases hl : length = 0
  · simp [hl]
  · simp [hl, h]

/-- Theorem 3 (unbounded): non-overlapping same-line tokens emit `deltaLine = 0` and
`deltaStart = col - prevCol`. -/
theorem deltaEncodeStep_same_line_exact (pl pc pe col length : Nat)
    (hlen : length ≠ 0) (hpe : pe ≤ col) (hpc : pc ≤ col) :
    deltaEncodeStep (some (pl, pc, pe)) pl col length =
      some (0, col - pc, (pl, col, col + length)) := by
  unfold deltaEncodeStep
  have h1 : ¬ (col < pe ∨ col < pc) := by omega
  simp [hlen, h1]

/-- Theorem 4 (unbounded): advancing to a strictly later line emits `deltaLine = line - prevLine`
and resets `deltaStart = col`. -/
theorem deltaEncodeStep_new_line_exact (pl pc pe line col length : Nat)
    (hlen : length ≠ 0) (hlt : pl < line) :
    deltaEncodeStep (some (pl, pc, pe)) line col length =
      some (line - pl, col, (line, col, col + length)) := by
  unfold deltaEncodeStep
  have hnl : ¬ (line < pl) := by omega
  have hne : line ≠ pl := by omega
  simp [hlen, hnl, hne]

/-- Theorem 5 (unbounded): `diffTokenWindow` produces in-bounds insert slice `[prefix, nextLen - suffix]`
and exact 5-slot u32 scaling. -/
theorem diffTokenWindow_bounds_and_scale (prevLen nextLen prefixLen suffixLen : Nat)
    (hp1 : prefixLen ≤ prevLen) (hp2 : prefixLen ≤ nextLen)
    (hs1 : suffixLen ≤ prevLen - prefixLen) (hs2 : suffixLen ≤ nextLen - prefixLen) :
    ∃ startSlot deleteSlots insStart insEnd,
      diffTokenWindow prevLen nextLen prefixLen suffixLen =
        some (startSlot, deleteSlots, insStart, insEnd) ∧
      startSlot = prefixLen * 5 ∧
      deleteSlots = (prevLen - prefixLen - suffixLen) * 5 ∧
      insStart ≤ insEnd ∧ insEnd ≤ nextLen := by
  refine ⟨prefixLen * 5, (prevLen - prefixLen - suffixLen) * 5, prefixLen, nextLen - suffixLen, ?_⟩
  unfold diffTokenWindow
  simp [hp1, hp2, hs1, hs2]
  omega

/-- Theorem 6 (complete finite domain): exact `NominalKind` token type mapping. -/
theorem nominalKindTokenType_exact (k : NominalKind) :
    (k = .interfaceKind → nominalKindTokenType k = 2) ∧
    (k = .enumClass → nominalKindTokenType k = 3) ∧
    ((k = .classKind ∨ k = .valueClass ∨ k = .objectKind) → nominalKindTokenType k = 1) := by
  cases k <;> decide

end F6LspSemanticTokens
