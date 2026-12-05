namespace F6CliOutputPreflight

inductive OutputPreflightDecision where
  | manifestOverlap
  | alreadyExists
  | available
  | inspectError
  deriving DecidableEq, Repr

def classifyPreflight (overlap existsOnDisk notFound : Bool) : OutputPreflightDecision :=
  if overlap then .manifestOverlap
  else if existsOnDisk then .alreadyExists
  else if notFound then .available
  else .inspectError

theorem preflight_overlap_precedence (existsOnDisk notFound : Bool) :
    classifyPreflight true existsOnDisk notFound = .manifestOverlap := by
  rfl

theorem preflight_exists_precedence (notFound : Bool) :
    classifyPreflight false true notFound = .alreadyExists := by
  rfl

theorem preflight_available_case :
    classifyPreflight false false true = .available := by
  rfl

theorem preflight_inspect_error_case :
    classifyPreflight false false false = .inspectError := by
  rfl

theorem preflight_available_iff (overlap existsOnDisk notFound : Bool) :
    classifyPreflight overlap existsOnDisk notFound = .available ↔
      overlap = false ∧ existsOnDisk = false ∧ notFound = true := by
  cases overlap <;> cases existsOnDisk <;> cases notFound <;> simp [classifyPreflight]

theorem preflight_exists_never_available (overlap notFound : Bool) :
    classifyPreflight overlap true notFound ≠ .available := by
  cases overlap <;> cases notFound <;> decide

end F6CliOutputPreflight
