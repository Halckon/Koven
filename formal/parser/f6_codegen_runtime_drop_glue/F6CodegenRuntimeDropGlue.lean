namespace F6CodegenRuntimeDropGlue

inductive DropGlueTypeKind where
  | aggregate
  | taggedUnion
  | heapOwner
  | sharedOwner
  | nullableHandle
  | inlineNullable
  | sequentialContainer
  | mapContainer
  | stringOwner
  | scopedOwningCallable
  | opaque
  | zeroSized
  | functionPointer
  | callableView
  | concreteClosure
  | rangeView
  | sharedReference
  | primitiveOrUnknown
  deriving DecidableEq

inductive DropGlueAction where
  | recurseNoFree
  | freeAndRecurse
  | freeLeaf
  | noOp
  | unsupported
  | invalidSsa
  deriving DecidableEq

def classifyAction (k : DropGlueTypeKind) : DropGlueAction :=
  match k with
  | .aggregate | .taggedUnion | .nullableHandle | .inlineNullable | .concreteClosure =>
      .recurseNoFree
  | .heapOwner | .sharedOwner | .sequentialContainer | .mapContainer =>
      .freeAndRecurse
  | .stringOwner => .freeLeaf
  | .zeroSized | .functionPointer | .callableView => .noOp
  | .scopedOwningCallable | .opaque => .unsupported
  | .rangeView | .sharedReference | .primitiveOrUnknown => .invalidSsa

def needsFree (k : DropGlueTypeKind) : Bool :=
  match classifyAction k with
  | .freeAndRecurse | .freeLeaf => true
  | _ => false

theorem needsFree_iff (k : DropGlueTypeKind) :
    needsFree k = true ↔
      k = .heapOwner ∨ k = .sharedOwner ∨ k = .sequentialContainer ∨
      k = .mapContainer ∨ k = .stringOwner := by
  cases k <;> simp [needsFree, classifyAction]

theorem invalidSsa_iff (k : DropGlueTypeKind) :
    classifyAction k = .invalidSsa ↔
      k = .rangeView ∨ k = .sharedReference ∨ k = .primitiveOrUnknown := by
  cases k <;> simp [classifyAction]

theorem unsupported_iff (k : DropGlueTypeKind) :
    classifyAction k = .unsupported ↔
      k = .scopedOwningCallable ∨ k = .opaque := by
  cases k <;> simp [classifyAction]

theorem noOp_never_needsFree (k : DropGlueTypeKind) :
    classifyAction k = .noOp → needsFree k = false := by
  cases k <;> simp [classifyAction, needsFree]

theorem stringOwner_freeLeaf :
    classifyAction .stringOwner = .freeLeaf ∧ needsFree .stringOwner = true :=
  ⟨rfl, rfl⟩

theorem recurseNoFree_never_needsFree (k : DropGlueTypeKind) :
    classifyAction k = .recurseNoFree → needsFree k = false := by
  cases k <;> simp [classifyAction, needsFree]

end F6CodegenRuntimeDropGlue
