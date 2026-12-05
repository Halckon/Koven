namespace F6CliD10OutputLocator

inductive InitialCheck where
  | alreadyExists
  | inspectError
  | missingNormalFilename
  | proceedToParent
  deriving DecidableEq, Repr

inductive ResolvedCheck where
  | parentNotDir
  | overlapsSource
  | alreadyExists
  | inspectError
  | ok
  deriving DecidableEq, Repr

def classifyInitial (existsOnDisk notFound hasName : Bool) : InitialCheck :=
  if existsOnDisk then .alreadyExists
  else if !notFound then .inspectError
  else if !hasName then .missingNormalFilename
  else .proceedToParent

def classifyResolved (parentIsDir overlaps finalExists finalNotFound : Bool) : ResolvedCheck :=
  if !parentIsDir then .parentNotDir
  else if overlaps then .overlapsSource
  else if finalExists then .alreadyExists
  else if !finalNotFound then .inspectError
  else .ok

theorem initial_exists_precedence (notFound hasName : Bool) :
    classifyInitial true notFound hasName = .alreadyExists := by
  rfl

theorem initial_proceed_iff (existsOnDisk notFound hasName : Bool) :
    classifyInitial existsOnDisk notFound hasName = .proceedToParent ↔
      existsOnDisk = false ∧ notFound = true ∧ hasName = true := by
  cases existsOnDisk <;> cases notFound <;> cases hasName <;> simp [classifyInitial]

theorem resolved_parent_not_dir_precedence (overlaps finalExists finalNotFound : Bool) :
    classifyResolved false overlaps finalExists finalNotFound = .parentNotDir := by
  rfl

theorem resolved_overlap_precedence (finalExists finalNotFound : Bool) :
    classifyResolved true true finalExists finalNotFound = .overlapsSource := by
  rfl

theorem resolved_ok_iff (parentIsDir overlaps finalExists finalNotFound : Bool) :
    classifyResolved parentIsDir overlaps finalExists finalNotFound = .ok ↔
      parentIsDir = true ∧ overlaps = false ∧ finalExists = false ∧ finalNotFound = true := by
  cases parentIsDir <;> cases overlaps <;> cases finalExists <;> cases finalNotFound <;>
    simp [classifyResolved]

theorem resolved_exists_never_ok (parentIsDir overlaps finalNotFound : Bool) :
    classifyResolved parentIsDir overlaps true finalNotFound ≠ .ok := by
  cases parentIsDir <;> cases overlaps <;> cases finalNotFound <;> decide

end F6CliD10OutputLocator
