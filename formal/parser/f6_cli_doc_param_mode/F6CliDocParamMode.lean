namespace F6CliDocParamMode

inductive DocParameterMode where
  | default
  | borrow
  | own
  | inout
  deriving DecidableEq, Repr

def docSchemaVersion : Nat := 1

def modeLabel : DocParameterMode -> String
  | .default => "default"
  | .borrow => "borrow"
  | .own => "own"
  | .inout => "inout"

def parseMode (s : String) : Option DocParameterMode :=
  if s == "default" then some .default
  else if s == "borrow" then some .borrow
  else if s == "own" then some .own
  else if s == "inout" then some .inout
  else none

theorem paramModeLabel_injective (a b : DocParameterMode)
    (h : modeLabel a = modeLabel b) : a = b := by
  cases a <;> cases b <;> simp [modeLabel] at h ⊢

theorem paramMode_roundtrip (m : DocParameterMode) :
    parseMode (modeLabel m) = some m := by
  cases m <;> rfl

theorem paramMode_default_ne_borrow :
    modeLabel .default ≠ modeLabel .borrow := by
  decide

theorem paramMode_own_ne_inout :
    modeLabel .own ≠ modeLabel .inout := by
  decide

theorem docSchemaVersion_is_one :
    docSchemaVersion = 1 := by
  rfl

theorem paramList_map_preserves_length (xs : List DocParameterMode) :
    (xs.map modeLabel).length = xs.length := by
  simp

end F6CliDocParamMode
