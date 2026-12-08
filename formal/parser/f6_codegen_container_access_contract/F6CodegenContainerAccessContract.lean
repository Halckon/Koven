/-!
# F6 Codegen Container Access Contract — Machine-Checked Proofs (SPEC-0677)
-/

namespace F6CodegenContainerAccessContract

inductive ContainerOwnerRole where
  | value
  | sharedLoan
  | exclusiveLoan
  | place
  deriving DecidableEq

inductive SeqContainerKind where
  | list
  | mutableList
  | fixedArray
  deriving DecidableEq

def containerLengthAllowed (role : ContainerOwnerRole) (isSeq resultIsInt : Bool) : Bool :=
  match role with
  | .value | .sharedLoan => isSeq && resultIsInt
  | .exclusiveLoan | .place => false

def containerElementPlaceAllowed (role : ContainerOwnerRole) (kind : SeqContainerKind) (indexIsInt resultMatches : Bool) : Bool :=
  match role, kind with
  | .place, _ => false
  | .exclusiveLoan, .list => false
  | _, _ => indexIsInt && resultMatches

def containerReplaceAllowed (mutable empty idxInt valMatch : Bool) : Bool :=
  empty && mutable && idxInt && valMatch

theorem containerLength_exclusive_or_place_false (r : ContainerOwnerRole) (s i : Bool)
    (h : r = .exclusiveLoan ∨ r = .place) :
    containerLengthAllowed r s i = false := by
  rcases h with rfl | rfl <;> rfl

theorem containerLength_iff (r : ContainerOwnerRole) (s i : Bool) :
    containerLengthAllowed r s i = true ↔
      (r = .value ∨ r = .sharedLoan) ∧ s = true ∧ i = true := by
  cases r <;> cases s <;> cases i <;> simp [containerLengthAllowed]

theorem containerElementPlace_place_false (k : SeqContainerKind) (i m : Bool) :
    containerElementPlaceAllowed .place k i m = false := by
  cases k <;> rfl

theorem containerElementPlace_exclusive_list_false (i m : Bool) :
    containerElementPlaceAllowed .exclusiveLoan .list i m = false := rfl

theorem containerElementPlace_exclusive_mutableList_ok :
    containerElementPlaceAllowed .exclusiveLoan .mutableList true true = true := rfl

theorem containerReplace_immutable_false (e i v : Bool) :
    containerReplaceAllowed false e i v = false := by
  cases e <;> rfl

end F6CodegenContainerAccessContract
