namespace F6CliD10AdmissionFailure

inductive AdmissionRoute where
  | diagnostics
  | operationalDeferred
  deriving DecidableEq, Repr

def classifyAdmission (diagEmpty : Bool) : AdmissionRoute :=
  if diagEmpty then .operationalDeferred else .diagnostics

theorem admission_empty_deferred :
    classifyAdmission true = .operationalDeferred := by
  rfl

theorem admission_nonempty_diagnostics :
    classifyAdmission false = .diagnostics := by
  rfl

theorem admission_deferred_iff (diagEmpty : Bool) :
    classifyAdmission diagEmpty = .operationalDeferred ↔ diagEmpty = true := by
  cases diagEmpty <;> simp [classifyAdmission]

theorem admission_diagnostics_iff (diagEmpty : Bool) :
    classifyAdmission diagEmpty = .diagnostics ↔ diagEmpty = false := by
  cases diagEmpty <;> simp [classifyAdmission]

theorem admission_routes_distinct :
    classifyAdmission true ≠ classifyAdmission false := by
  decide

theorem admission_partition (diagEmpty : Bool) :
    classifyAdmission diagEmpty = .operationalDeferred ∨
    classifyAdmission diagEmpty = .diagnostics := by
  cases diagEmpty <;> simp [classifyAdmission]

end F6CliD10AdmissionFailure
