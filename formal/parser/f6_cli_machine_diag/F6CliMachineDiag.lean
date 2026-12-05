namespace F6CliMachineDiag

inductive MachineDetailKind where
  | label
  | note
  | help
  deriving DecidableEq, Repr

def schemaVersion : Nat := 1

def severityLabel (isError : Bool) : String :=
  if isError then "error" else "warning"

def detailKindLabel : MachineDetailKind -> String
  | .label => "label"
  | .note => "note"
  | .help => "help"

def parseDetailKind (s : String) : Option MachineDetailKind :=
  if s == "label" then some .label
  else if s == "note" then some .note
  else if s == "help" then some .help
  else none

theorem severityLabel_injective (a b : Bool)
    (h : severityLabel a = severityLabel b) : a = b := by
  cases a <;> cases b <;> simp [severityLabel] at h ⊢

theorem detailKindLabel_injective (a b : MachineDetailKind)
    (h : detailKindLabel a = detailKindLabel b) : a = b := by
  cases a <;> cases b <;> simp [detailKindLabel] at h ⊢

theorem detailKind_roundtrip (k : MachineDetailKind) :
    parseDetailKind (detailKindLabel k) = some k := by
  cases k <;> rfl

theorem severity_error_ne_warning :
    severityLabel true ≠ severityLabel false := by
  decide

theorem schemaVersion_is_one :
    schemaVersion = 1 := by
  rfl

theorem recordCount_preserves_input_len {α : Type} (xs : List α) :
    (xs.map (fun _ => schemaVersion)).length = xs.length := by
  simp

end F6CliMachineDiag
