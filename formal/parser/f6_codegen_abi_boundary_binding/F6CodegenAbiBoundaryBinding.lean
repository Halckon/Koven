/-!
# F6 Codegen ABI Boundary Binding — Machine-Checked Proofs (SPEC-0667)
-/

namespace F6CodegenAbiBoundaryBinding

inductive ReturnAbiKind where
  | void
  | value
  | borrowAddress
  | rangeCarrier
  deriving DecidableEq

inductive TerminatorReturnKind where
  | returnEmpty
  | returnSingle
  | returnMultiple
  | rangeReturn
  | borrowReturn
  | other
  deriving DecidableEq

inductive BoundReturnKind where
  | void
  | value
  | borrowAddress
  deriving DecidableEq

inductive ParamRoleKind where
  | value
  | loanAddress
  | scopedOwner
  deriving DecidableEq

inductive ArgEntityKind where
  | value
  | loan
  | place
  deriving DecidableEq

inductive BoundArgKind where
  | value
  | loanAddress
  | scopedOwner
  deriving DecidableEq

def bindReturnRole (abi : ReturnAbiKind) (term : TerminatorReturnKind) : Option BoundReturnKind :=
  match abi, term with
  | .void, .returnEmpty => some .void
  | .value, .returnSingle => some .value
  | .rangeCarrier, .rangeReturn => some .value
  | .borrowAddress, .borrowReturn => some .borrowAddress
  | _, _ => none

def bindArgumentRole (param : ParamRoleKind) (arg : ArgEntityKind) : Option BoundArgKind :=
  match param, arg with
  | .value, .value => some .value
  | .loanAddress, .loan => some .loanAddress
  | .scopedOwner, .value => some .scopedOwner
  | _, _ => none

theorem bindReturn_void_iff (t : TerminatorReturnKind) :
    bindReturnRole .void t = some .void ↔ t = .returnEmpty := by
  cases t <;> simp [bindReturnRole]

theorem bindReturn_value_iff (t : TerminatorReturnKind) :
    bindReturnRole .value t = some .value ↔ t = .returnSingle := by
  cases t <;> simp [bindReturnRole]

theorem bindReturn_borrow_iff (t : TerminatorReturnKind) :
    bindReturnRole .borrowAddress t = some .borrowAddress ↔ t = .borrowReturn := by
  cases t <;> simp [bindReturnRole]

theorem bindReturn_range_iff (t : TerminatorReturnKind) :
    bindReturnRole .rangeCarrier t = some .value ↔ t = .rangeReturn := by
  cases t <;> simp [bindReturnRole]

theorem bindArgument_place_always_none (p : ParamRoleKind) :
    bindArgumentRole p .place = none := by
  cases p <;> rfl

theorem bindArgument_loan_iff (p : ParamRoleKind) :
    bindArgumentRole p .loan = some .loanAddress ↔ p = .loanAddress := by
  cases p <;> simp [bindArgumentRole]

end F6CodegenAbiBoundaryBinding
