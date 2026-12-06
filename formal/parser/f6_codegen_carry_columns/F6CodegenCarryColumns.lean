namespace F6CodegenCarryColumns

inductive Choice where
  | added (idx : Nat)
  | reused (idx : Nat)
  deriving DecidableEq

def Choice.index : Choice → Nat
  | .added i => i
  | .reused i => i

def resolveChoice (matched : Option Nat) (currentLen : Nat) : Choice :=
  match matched with
  | some idx => .reused idx
  | none => .added currentLen

def nextCount (c : Choice) (currentLen : Nat) : Nat :=
  match c with
  | .reused _ => currentLen
  | .added _ => currentLen + 1

theorem resolve_some_reused (idx len : Nat) :
    resolveChoice (some idx) len = .reused idx := rfl

theorem resolve_none_added (len : Nat) :
    resolveChoice none len = .added len := rfl

theorem reused_preserves_len (idx len : Nat) :
    nextCount (resolveChoice (some idx) len) len = len := rfl

theorem added_increments_len (len : Nat) :
    nextCount (resolveChoice none len) len = len + 1 := rfl

theorem added_index_lt_nextLen (len : Nat) :
    (resolveChoice none len).index < nextCount (resolveChoice none len) len := by
  simp [resolveChoice, nextCount, Choice.index]

theorem reused_index_preserved (idx len : Nat) :
    (resolveChoice (some idx) len).index = idx := rfl

end F6CodegenCarryColumns
