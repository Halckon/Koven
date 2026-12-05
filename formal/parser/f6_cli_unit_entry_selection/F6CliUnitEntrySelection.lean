namespace F6CliUnitEntrySelection

inductive SingleEntryDecision where
  | selectSingle
  | missing
  | invalidConventionalShape
  | ambiguous (count : Nat)
  deriving DecidableEq, Repr

inductive ProjectEntryDecision where
  | selectSingle
  | missing
  | inaccessible
  | invalidShape
  | ambiguous (count : Nat)
  deriving DecidableEq, Repr

def decideSingle (isExplicit : Bool) (total valid : Nat) : SingleEntryDecision :=
  if total == 0 then
    .missing
  else if isExplicit then
    if total == 1 then .selectSingle else .ambiguous total
  else if valid == 0 then
    .invalidConventionalShape
  else if valid == 1 then
    .selectSingle
  else
    .ambiguous valid

def decideProject (pkgFound : Bool) (total vis valid : Nat) : ProjectEntryDecision :=
  if !pkgFound || total == 0 then
    .missing
  else if vis == 0 then
    .inaccessible
  else if valid == 0 then
    .invalidShape
  else if valid == 1 then
    .selectSingle
  else
    .ambiguous valid

theorem singleEntry_zero_missing (isExplicit : Bool) (valid : Nat) :
    decideSingle isExplicit 0 valid = .missing := by
  rfl

theorem singleEntry_explicit_one_selects (valid : Nat) :
    decideSingle true 1 valid = .selectSingle := by
  rfl

theorem singleEntry_explicit_ge_two_ambiguous (k valid : Nat) :
    decideSingle true (k + 2) valid = .ambiguous (k + 2) := by
  have h0 : (k + 2 == 0) = false := by simp
  have h1 : (k + 2 == 1) = false := by simp
  simp [decideSingle, h0, h1]

theorem projectEntry_no_package_missing (total vis valid : Nat) :
    decideProject false total vis valid = .missing := by
  rfl

theorem projectEntry_zero_visible_inaccessible (k valid : Nat) :
    decideProject true (k + 1) 0 valid = .inaccessible := by
  have h0 : (k + 1 == 0) = false := by simp
  simp [decideProject, h0]

theorem projectEntry_select_one (k m : Nat) :
    decideProject true (k + 1) (m + 1) 1 = .selectSingle := by
  have hk : (k + 1 == 0) = false := by simp
  have hm : (m + 1 == 0) = false := by simp
  simp [decideProject, hk, hm]

end F6CliUnitEntrySelection
