/-!
F6 Slice 74 (`SPEC-0576`): `lang-lsp/code_actions` range overlap algebra,
header-insertion byte scanner, and unused-import trailing-newline scanner.

Evidence level: `proved (model, unbounded)` for all 6 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspCodeActions

def posLt (a b : Nat × Nat) : Bool :=
  decide (a.1 < b.1 ∨ (a.1 = b.1 ∧ a.2 < b.2))

def posLe (a b : Nat × Nat) : Bool :=
  decide (a.1 < b.1 ∨ (a.1 = b.1 ∧ a.2 ≤ b.2))

def rangesOverlap (a0 a1 b0 b1 : Nat × Nat) : Bool :=
  !(posLt a1 b0 || posLt b1 a0)

inductive LineByte where
  | hws
  | semi
  | cr
  | lf
  | other
  deriving DecidableEq, Repr

/-- Skip horizontal whitespace (` ` / `\t`) and return consumed byte count. -/
def skipHws : List LineByte → Nat × List LineByte
  | .hws :: rest =>
      let r := skipHws rest
      (1 + r.1, r.2)
  | xs => (0, xs)

/-- Consume one optional line break (CRLF=+2, CR/LF=+1, else 0). -/
def consumeLineBreak : List LineByte → Nat
  | .cr :: .lf :: _ => 2
  | .cr :: _ => 1
  | .lf :: _ => 1
  | _ => 0

/-- Pure model of `unused_import_delete_end` relative offset consumed after `import_end`. -/
def unusedImportConsume (tail : List LineByte) : Nat :=
  (skipHws tail).1 + consumeLineBreak (skipHws tail).2

private theorem skipHws_sum_le :
    ∀ (xs : List LineByte), (skipHws xs).1 + (skipHws xs).2.length = xs.length
  | [] => rfl
  | .hws :: rest => by
      simp only [skipHws, List.length_cons]
      have ih := skipHws_sum_le rest
      omega
  | .semi :: _ => by simp [skipHws]
  | .cr :: _ => by simp [skipHws]
  | .lf :: _ => by simp [skipHws]
  | .other :: _ => by simp [skipHws]

private theorem consumeLineBreak_le_len :
    ∀ (xs : List LineByte), consumeLineBreak xs ≤ xs.length
  | [] => Nat.le_refl 0
  | .cr :: .lf :: _ => by simp [consumeLineBreak]
  | .cr :: [] => by simp [consumeLineBreak]
  | .cr :: .hws :: _ => by simp [consumeLineBreak]
  | .cr :: .semi :: _ => by simp [consumeLineBreak]
  | .cr :: .cr :: _ => by simp [consumeLineBreak]
  | .cr :: .other :: _ => by simp [consumeLineBreak]
  | .lf :: _ => by simp [consumeLineBreak]
  | .hws :: _ => by simp [consumeLineBreak]
  | .semi :: _ => by simp [consumeLineBreak]
  | .other :: _ => by simp [consumeLineBreak]

/-- Theorem 1 (unbounded): `rangesOverlap` is symmetric for all coordinate pairs. -/
theorem rangesOverlap_symm (a0 a1 b0 b1 : Nat × Nat) :
    rangesOverlap a0 a1 b0 b1 = rangesOverlap b0 b1 a0 a1 := by
  unfold rangesOverlap
  cases posLt a1 b0 <;> cases posLt b1 a0 <;> rfl

/-- Theorem 2 (unbounded): any well-formed range (`a0 ≤ a1`) overlaps itself. -/
theorem rangesOverlap_refl (a0 a1 : Nat × Nat) (hle : posLe a0 a1 = true) :
    rangesOverlap a0 a1 a0 a1 = true := by
  simp only [posLe, decide_eq_true_eq] at hle
  have hnot : posLt a1 a0 = false := by
    simp only [posLt, decide_eq_false_iff_not]
    omega
  simp [rangesOverlap, hnot]

/-- Theorem 3 (unbounded): strictly ordered ranges (`a1 < b0`) never overlap. -/
theorem rangesOverlap_disjoint_lt (a0 a1 b0 b1 : Nat × Nat) (hlt : posLt a1 b0 = true) :
    rangesOverlap a0 a1 b0 b1 = false := by
  simp [rangesOverlap, hlt]

/-- Theorem 4 (unbounded): `consumeLineBreak` advances by at most 2 bytes. -/
theorem consumeLineBreak_le_two (xs : List LineByte) :
    consumeLineBreak xs ≤ 2 := by
  match xs with
  | .cr :: .lf :: _ => simp [consumeLineBreak]
  | .cr :: [] => simp [consumeLineBreak]
  | .cr :: .hws :: _ => simp [consumeLineBreak]
  | .cr :: .semi :: _ => simp [consumeLineBreak]
  | .cr :: .cr :: _ => simp [consumeLineBreak]
  | .cr :: .other :: _ => simp [consumeLineBreak]
  | .lf :: _ => simp [consumeLineBreak]
  | .hws :: _ => simp [consumeLineBreak]
  | .semi :: _ => simp [consumeLineBreak]
  | .other :: _ => simp [consumeLineBreak]
  | [] => simp [consumeLineBreak]

/-- Theorem 5 (unbounded): `unusedImportConsume` never exceeds the remaining tail length. -/
theorem unusedImportConsume_le_length (tail : List LineByte) :
    unusedImportConsume tail ≤ tail.length := by
  unfold unusedImportConsume
  have h1 := skipHws_sum_le tail
  have h2 := consumeLineBreak_le_len (skipHws tail).2
  omega

/-- Theorem 6 (unbounded): a CRLF terminator right after `import` consumes exactly 2 bytes. -/
theorem unusedImportConsume_crlf_exact (rest : List LineByte) :
    unusedImportConsume (.cr :: .lf :: rest) = 2 := by
  rfl

end F6LspCodeActions
