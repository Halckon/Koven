namespace F6CodegenDirectFieldDisjoint

inductive DirectPath where
  | unknown
  | payload (root ty : Nat)
  | field (root ty idx : Nat)
  | element (ty : Nat) (index : Int)
  deriving DecidableEq

def pathsDisjointElements (left right : DirectPath) : Bool :=
  match left, right with
  | .element ta ia, .element tb ib => ta == tb && ia != ib
  | _, _ => false

def pathsDisjoint (left right : DirectPath) : Bool :=
  match left, right with
  | .field a ta fa, .field b tb fb => a == b && ta == tb && fa != fb
  | _, _ => pathsDisjointElements left right

def pathDisjointFromReceiverField (path : DirectPath) (root ty field : Nat) : Bool :=
  match path with
  | .field otherRoot otherTy otherField =>
      otherRoot == root && otherTy == ty && otherField != field
  | _ => false

def i32Min : Int := -2147483648

def foldNegatedI32Index (value : Int) (hasNegation negate : Bool) : Option Int :=
  if (hasNegation || negate) && value == i32Min then none
  else if negate then some (-value)
  else some value

theorem pathsDisjoint_irrefl (p : DirectPath) :
    pathsDisjoint p p = false := by
  cases p <;> simp [pathsDisjoint, pathsDisjointElements]

private theorem beq_comm_lawful {α : Type} [BEq α] [LawfulBEq α] (x y : α) :
    (x == y) = (y == x) := by
  by_cases h : x = y
  · subst h; simp
  · rw [beq_false_of_ne h, beq_false_of_ne (Ne.symm h)]

theorem pathsDisjoint_symm (a b : DirectPath) :
    pathsDisjoint a b = pathsDisjoint b a := by
  cases a with
  | unknown => cases b <;> rfl
  | payload _ _ => cases b <;> rfl
  | field r1 t1 f1 =>
    cases b with
    | field r2 t2 f2 =>
      simp only [pathsDisjoint, bne]
      rw [beq_comm_lawful r1 r2, beq_comm_lawful t1 t2, beq_comm_lawful f1 f2]
    | _ => rfl
  | element t1 i1 =>
    cases b with
    | element t2 i2 =>
      simp only [pathsDisjoint, pathsDisjointElements, bne]
      rw [beq_comm_lawful t1 t2, beq_comm_lawful i1 i2]
    | _ => rfl

theorem pathDisjointFromReceiverField_iff_pathsDisjoint (p : DirectPath) (r t f : Nat) :
    pathDisjointFromReceiverField p r t f = pathsDisjoint p (.field r t f) := by
  cases p <;> simp [pathDisjointFromReceiverField, pathsDisjoint, pathsDisjointElements]

theorem pathsDisjoint_field_element_false (r t f te : Nat) (ie : Int) :
    pathsDisjoint (.field r t f) (.element te ie) = false := rfl

theorem foldNegatedI32Index_min_with_negation_none (neg : Bool) :
    foldNegatedI32Index i32Min true neg = none := by
  simp [foldNegatedI32Index]

theorem foldNegatedI32Index_no_negation_identity (v : Int) :
    foldNegatedI32Index v false false = some v := by
  simp [foldNegatedI32Index]

end F6CodegenDirectFieldDisjoint
