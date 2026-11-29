/-!
  F6 Slice 33 (`SPEC-0533`): Phase 1 `diagnostic` code parsing (`Ldddd` bijection & range),
  single-line text validation, sorted-catalog duplicate detection, and deterministic
  severity / detail ordering ranks.

  Covers:
  1. `parseCodeBytes_roundtrip_and_bound` (unbounded over `Nat`)
  2. `parseCodeBytes_rejects_wrong_length_or_prefix` (unbounded over `List Nat`)
  3. `validateTextBytes_exact` (unbounded over `List Nat`)
  4. `firstDuplicateInSorted_none_iff_strictlyIncreasing` (unbounded over `List Nat`)
  5. `severityRank_strict_order_spec` (complete finite domain)
  6. `detailKindRank_strict_total_order_spec` (complete finite domain)

  Evidence classification:
  - 4 theorems: `proved (model, unbounded)`
  - 2 theorems: `proved (model, complete finite domain)`
  - Does NOT claim full-input production G4.
-/

namespace F6Diagnostic

/-! ### 1–2. Diagnostic code `Ldddd` parsing (unbounded) -/

def isAsciiDigit (b : Nat) : Bool :=
  decide (48 ≤ b ∧ b ≤ 57)

def parseCodeBytes : List Nat → Option Nat
  | [b0, d0, d1, d2, d3] =>
      if b0 = 76 ∧ isAsciiDigit d0 = true ∧ isAsciiDigit d1 = true ∧
         isAsciiDigit d2 = true ∧ isAsciiDigit d3 = true then
        some ((d0 - 48) * 1000 + (d1 - 48) * 100 + (d2 - 48) * 10 + (d3 - 48))
      else
        none
  | _ => none

def encodeCodeBytes (n : Nat) : List Nat :=
  [76, 48 + (n / 1000) % 10, 48 + (n / 100) % 10, 48 + (n / 10) % 10, 48 + n % 10]

/-- Theorem 1 (unbounded): Every `n < 10000` round-trips through `encodeCodeBytes` and
    `parseCodeBytes`, and every accepted 5-byte code decodes to `< 10000`. -/
theorem parseCodeBytes_roundtrip_and_bound (n : Nat) (hn : n < 10000)
    (xs : List Nat) (m : Nat) (hparse : parseCodeBytes xs = some m) :
    parseCodeBytes (encodeCodeBytes n) = some n ∧ m < 10000 := by
  constructor
  · unfold encodeCodeBytes parseCodeBytes isAsciiDigit
    have h1 : 48 ≤ 48 + n / 1000 % 10 ∧ 48 + n / 1000 % 10 ≤ 57 := by omega
    have h2 : 48 ≤ 48 + n / 100 % 10 ∧ 48 + n / 100 % 10 ≤ 57 := by omega
    have h3 : 48 ≤ 48 + n / 10 % 10 ∧ 48 + n / 10 % 10 ≤ 57 := by omega
    have h4 : 48 ≤ 48 + n % 10 ∧ 48 + n % 10 ≤ 57 := by omega
    have heq :
        (48 + n / 1000 % 10 - 48) * 1000 + (48 + n / 100 % 10 - 48) * 100 +
        (48 + n / 10 % 10 - 48) * 10 + (48 + n % 10 - 48) = n := by omega
    simp [h1, h2, h3, h4, heq]
  · cases xs with
    | nil => simp [parseCodeBytes] at hparse
    | cons b0 r1 =>
      cases r1 with
      | nil => simp [parseCodeBytes] at hparse
      | cons d0 r2 =>
        cases r2 with
        | nil => simp [parseCodeBytes] at hparse
        | cons d1 r3 =>
          cases r3 with
          | nil => simp [parseCodeBytes] at hparse
          | cons d2 r4 =>
            cases r4 with
            | nil => simp [parseCodeBytes] at hparse
            | cons d3 r5 =>
              cases r5 with
              | cons _ _ => simp [parseCodeBytes] at hparse
              | nil =>
                simp only [parseCodeBytes, isAsciiDigit] at hparse
                split at hparse
                · rename_i hcond
                  injection hparse with hm
                  have hd0 : 48 ≤ d0 ∧ d0 ≤ 57 := of_decide_eq_true hcond.2.1
                  have hd1 : 48 ≤ d1 ∧ d1 ≤ 57 := of_decide_eq_true hcond.2.2.1
                  have hd2 : 48 ≤ d2 ∧ d2 ≤ 57 := of_decide_eq_true hcond.2.2.2.1
                  have hd3 : 48 ≤ d3 ∧ d3 ≤ 57 := of_decide_eq_true hcond.2.2.2.2
                  omega
                · cases hparse

/-- Theorem 2 (unbounded): Any byte list whose length is not 5 or whose first byte is not `'L'`
    (ASCII 76) is rejected by `parseCodeBytes`. -/
theorem parseCodeBytes_rejects_wrong_length_or_prefix (xs : List Nat)
    (hbad : xs.length ≠ 5 ∨ xs.head? ≠ some 76) :
    parseCodeBytes xs = none := by
  cases xs with
  | nil => rfl
  | cons b0 r1 =>
    cases r1 with
    | nil => rfl
    | cons d0 r2 =>
      cases r2 with
      | nil => rfl
      | cons d1 r3 =>
        cases r3 with
        | nil => rfl
        | cons d2 r4 =>
          cases r4 with
          | nil => rfl
          | cons d3 r5 =>
            cases r5 with
            | cons _ _ => rfl
            | nil =>
              rcases hbad with hlen | hhead
              · simp at hlen
              · have hne : b0 ≠ 76 := by
                  intro heq; subst heq; exact hhead rfl
                simp [parseCodeBytes, hne]

/-! ### 3. Single-line diagnostic text validation (unbounded) -/

inductive TextValidation where
  | valid
  | empty
  | multiline
  deriving DecidableEq, Repr

def hasLineBreak (xs : List Nat) : Bool :=
  xs.any (fun b => b == 10 || b == 13)

def validateTextBytes (xs : List Nat) : TextValidation :=
  if xs.isEmpty then
    .empty
  else if hasLineBreak xs then
    .multiline
  else
    .valid

/-- Theorem 3 (unbounded): `validateTextBytes` partitions all byte lists into `.empty` (`xs = []`),
    `.multiline` (non-empty with LF 10 or CR 13), and `.valid` (non-empty without LF/CR). -/
theorem validateTextBytes_exact (xs : List Nat) :
    (validateTextBytes xs = .empty ↔ xs = []) ∧
    (validateTextBytes xs = .multiline ↔ xs ≠ [] ∧ (10 ∈ xs ∨ 13 ∈ xs)) ∧
    (validateTextBytes xs = .valid ↔ xs ≠ [] ∧ 10 ∉ xs ∧ 13 ∉ xs) := by
  have hlb : hasLineBreak xs = true ↔ (10 ∈ xs ∨ 13 ∈ xs) := by
    unfold hasLineBreak
    rw [List.any_eq_true]
    constructor
    · rintro ⟨b, hmem, hb⟩
      simp only [Bool.or_eq_true, beq_iff_eq] at hb
      rcases hb with rfl | rfl
      · exact Or.inl hmem
      · exact Or.inr hmem
    · rintro (h10 | h13)
      · exact ⟨10, h10, by decide⟩
      · exact ⟨13, h13, by decide⟩
  cases xs with
  | nil =>
      simp [validateTextBytes]
  | cons a rest =>
      have hne : a :: rest ≠ [] := List.cons_ne_nil a rest
      unfold validateTextBytes
      simp only [List.isEmpty_cons, Bool.false_eq_true, ↓reduceIte]
      by_cases h : hasLineBreak (a :: rest) = true
      · have hmem := hlb.mp h
        simp only [h, ↓reduceIte]
        refine ⟨?_, ?_, ?_⟩
        · simp
        · exact ⟨fun _ => ⟨hne, hmem⟩, fun _ => trivial⟩
        · constructor
          · intro hc; cases hc
          · rintro ⟨_, h10, h13⟩
            rcases hmem with hm | hm
            · exact absurd hm h10
            · exact absurd hm h13
      · have hnot : ¬ (10 ∈ a :: rest ∨ 13 ∈ a :: rest) := fun hm => h (hlb.mpr hm)
        have hnot10 : 10 ∉ a :: rest := fun h10 => hnot (Or.inl h10)
        have hnot13 : 13 ∉ a :: rest := fun h13 => hnot (Or.inr h13)
        simp [h, hne, hnot10, hnot13]

/-! ### 4. Sorted-catalog duplicate detection (unbounded) -/

def firstDuplicateInSorted : List Nat → Option Nat
  | [] => none
  | [_] => none
  | a :: b :: rest => if a = b then some b else firstDuplicateInSorted (b :: rest)

def IsWeaklySorted : List Nat → Prop
  | [] => True
  | [_] => True
  | a :: b :: rest => a ≤ b ∧ IsWeaklySorted (b :: rest)

def IsStrictlyIncreasing : List Nat → Prop
  | [] => True
  | [_] => True
  | a :: b :: rest => a < b ∧ IsStrictlyIncreasing (b :: rest)

/-- Theorem 4 (unbounded): On any weakly sorted catalog, `firstDuplicateInSorted` returns `none`
    iff the catalog is strictly increasing (no duplicates). -/
theorem firstDuplicateInSorted_none_iff_strictlyIncreasing (xs : List Nat)
    (hs : IsWeaklySorted xs) :
    firstDuplicateInSorted xs = none ↔ IsStrictlyIncreasing xs := by
  induction xs with
  | nil => simp [firstDuplicateInSorted, IsStrictlyIncreasing]
  | cons a rest ih =>
      cases rest with
      | nil => simp [firstDuplicateInSorted, IsStrictlyIncreasing]
      | cons b tl =>
          rcases hs with ⟨hab, htl⟩
          unfold firstDuplicateInSorted IsStrictlyIncreasing
          by_cases heq : a = b
          · subst heq
            simp
          · have hlt : a < b := by omega
            simp only [heq, ↓reduceIte, hlt, true_and]
            exact ih htl

/-! ### 5–6. Severity & detail kind deterministic ordering ranks (complete finite domain) -/

inductive Severity where
  | error
  | warning
  deriving DecidableEq, Repr

def severitySortRank : Severity → Nat
  | .error => 0
  | .warning => 1

/-- Theorem 5 (complete finite domain): `Error` strictly precedes `Warning`, and `severitySortRank`
    is injective. -/
theorem severityRank_strict_order_spec (s1 s2 : Severity) :
    severitySortRank .error < severitySortRank .warning ∧
    (severitySortRank s1 = severitySortRank s2 ↔ s1 = s2) := by
  cases s1 <;> cases s2 <;> decide

inductive DetailKind where
  | label
  | note
  | help
  deriving DecidableEq, Repr

def detailKindRank : DetailKind → Nat
  | .label => 0
  | .note => 1
  | .help => 2

/-- Theorem 6 (complete finite domain): `Label < Note < Help` is a strict total order, and
    `detailKindRank` is injective. -/
theorem detailKindRank_strict_total_order_spec (d1 d2 : DetailKind) :
    detailKindRank .label < detailKindRank .note ∧
    detailKindRank .note < detailKindRank .help ∧
    (detailKindRank d1 = detailKindRank d2 ↔ d1 = d2) := by
  cases d1 <;> cases d2 <;> decide

end F6Diagnostic
