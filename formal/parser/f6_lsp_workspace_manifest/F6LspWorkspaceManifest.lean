/-!
F6 Slice 70 (`SPEC-0572`): `lang-lsp/workspace_manifest` hex decoding,
TOML comment-stripping state machine, and URI unreserved byte classification.

Evidence level: `proved (model, unbounded)` for all 7 theorems (zero Mathlib, zero `sorry`).
-/

namespace F6LspWorkspaceManifest

/-- Pure model of `hex_val(b)` on ASCII code points. -/
def hexVal (b : Nat) : Option Nat :=
  if 48 ≤ b ∧ b ≤ 57 then
    some (b - 48)
  else if 97 ≤ b ∧ b ≤ 102 then
    some (b - 97 + 10)
  else if 65 ≤ b ∧ b ≤ 70 then
    some (b - 65 + 10)
  else
    none

/-- Byte categories relevant to TOML comment stripping. -/
inductive TomlByte where
  | backslash
  | doubleQuote
  | singleQuote
  | hash
  | other
  deriving DecidableEq, Repr

/-- Active string quote mode during TOML comment stripping. -/
inductive QuoteMode where
  | none
  | double
  | single
  deriving DecidableEq, Repr

/-- Pure structural-recursion model of `strip_toml_comment_len`. -/
def stripTomlCommentLen : List TomlByte → QuoteMode → Bool → Nat
  | [], _, _ => 0
  | b :: rest, mode, escape =>
      if escape then
        1 + stripTomlCommentLen rest mode false
      else
        match mode with
        | .double =>
            match b with
            | .backslash => 1 + stripTomlCommentLen rest .double true
            | .doubleQuote => 1 + stripTomlCommentLen rest .none false
            | _ => 1 + stripTomlCommentLen rest .double false
        | .single =>
            match b with
            | .singleQuote => 1 + stripTomlCommentLen rest .none false
            | _ => 1 + stripTomlCommentLen rest .single false
        | .none =>
            match b with
            | .doubleQuote => 1 + stripTomlCommentLen rest .double false
            | .singleQuote => 1 + stripTomlCommentLen rest .single false
            | .hash => 0
            | _ => 1 + stripTomlCommentLen rest .none false

/-- Pure model of `is_uri_unreserved_byte(b)` on ASCII code points. -/
def isUriUnreservedByte (b : Nat) : Bool :=
  decide (
    (48 ≤ b ∧ b ≤ 57) ∨
    (65 ≤ b ∧ b ≤ 90) ∨
    (97 ≤ b ∧ b ≤ 122) ∨
    b = 47 ∨ b = 45 ∨ b = 95 ∨ b = 46 ∨ b = 126
  )

/-- Theorem 1 (unbounded): any decoded hex nibble is strictly less than 16. -/
theorem hexVal_lt_sixteen (b v : Nat) (h : hexVal b = some v) : v < 16 := by
  unfold hexVal at h
  split at h
  · cases h; omega
  · split at h
    · cases h; omega
    · split at h
      · cases h; omega
      · cases h

/-- Theorem 2 (unbounded): lowercase ASCII hex digits (`a`..`f`) decode identically to uppercase (`A`..`F`). -/
theorem hexVal_case_insensitive_ascii (b : Nat) (hlo : 97 ≤ b) (hhi : b ≤ 102) :
    hexVal b = hexVal (b - 32) := by
  have h1 : ¬ (48 ≤ b ∧ b ≤ 57) := by omega
  have h2 : 97 ≤ b ∧ b ≤ 102 := ⟨hlo, hhi⟩
  have h3 : ¬ (48 ≤ b - 32 ∧ b - 32 ≤ 57) := by omega
  have h4 : ¬ (97 ≤ b - 32 ∧ b - 32 ≤ 102) := by omega
  have h5 : 65 ≤ b - 32 ∧ b - 32 ≤ 70 := by omega
  have heq : b - 97 + 10 = b - 32 - 65 + 10 := by omega
  unfold hexVal
  simp [h1, h2, h3, h4, h5, heq]

/-- Theorem 3 (unbounded): `stripTomlCommentLen` never exceeds the input slice length. -/
theorem stripTomlCommentLen_le_length :
    ∀ (bytes : List TomlByte) (mode : QuoteMode) (escape : Bool),
      stripTomlCommentLen bytes mode escape ≤ bytes.length
  | [], _, _ => Nat.le_refl 0
  | b :: rest, mode, escape => by
      simp only [stripTomlCommentLen, List.length_cons]
      cases escape
      · cases mode <;> cases b <;> simp only [Bool.false_eq_true, ↓reduceIte]
        all_goals
          first
          | exact Nat.zero_le _
          | (rw [Nat.add_comm 1]; exact Nat.add_le_add_right (stripTomlCommentLen_le_length rest _ _) 1)
      · simp only [↓reduceIte]
        have ih := stripTomlCommentLen_le_length rest mode false
        omega

/-- Theorem 4 (unbounded): an unquoted, unescaped leading `#` cuts immediately at offset 0. -/
theorem stripTomlCommentLen_hash_unquoted_stops_zero (rest : List TomlByte) :
    stripTomlCommentLen (.hash :: rest) .none false = 0 := by
  rfl

/-- Theorem 5a (unbounded): a `#` inside double quotes (unescaped) is never treated as a comment start. -/
theorem stripTomlCommentLen_hash_in_double_quotes_continues (rest : List TomlByte) :
    stripTomlCommentLen (.hash :: rest) .double false = 1 + stripTomlCommentLen rest .double false := by
  rfl

/-- Theorem 5b (unbounded): a `#` inside single quotes (unescaped) is never treated as a comment start. -/
theorem stripTomlCommentLen_hash_in_single_quotes_continues (rest : List TomlByte) :
    stripTomlCommentLen (.hash :: rest) .single false = 1 + stripTomlCommentLen rest .single false := by
  rfl

/-- Theorem 6 (unbounded): every unreserved URI byte is strict 7-bit ASCII (`< 128`) and excludes `%` (37) and space (32). -/
theorem uriUnreserved_ascii_safe (b : Nat) (h : isUriUnreservedByte b = true) :
    b < 128 ∧ b ≠ 37 ∧ b ≠ 32 := by
  unfold isUriUnreservedByte at h
  simp only [decide_eq_true_eq] at h
  omega

end F6LspWorkspaceManifest
