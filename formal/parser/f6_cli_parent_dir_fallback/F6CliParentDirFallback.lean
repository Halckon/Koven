namespace F6CliParentDirFallback

def shouldFallback (rawLen : Nat) : Bool :=
  rawLen == 0

def effectiveLen (rawLen : Nat) : Nat :=
  if shouldFallback rawLen then 1 else rawLen

def effectiveDir (raw : String) : String :=
  if raw.isEmpty then "." else raw

theorem fallback_empty_is_dot :
    effectiveDir "" = "." := by
  rfl

theorem fallback_nonempty_preserved :
    effectiveDir "src" = "src" := by
  rfl

theorem fallback_len_ge_one (rawLen : Nat) :
    1 <= effectiveLen rawLen := by
  unfold effectiveLen shouldFallback
  cases rawLen <;> simp

theorem fallback_dot_unchanged :
    effectiveDir "." = "." := by
  rfl

theorem shouldFallback_iff_empty (rawLen : Nat) :
    shouldFallback rawLen = true ↔ rawLen = 0 := by
  simp [shouldFallback]

theorem fallback_idempotent_len (rawLen : Nat) :
    effectiveLen (effectiveLen rawLen) = effectiveLen rawLen := by
  unfold effectiveLen shouldFallback
  cases rawLen <;> simp

end F6CliParentDirFallback
