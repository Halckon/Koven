namespace F6CodegenTypeOwnership

inductive Ownership where
  | copyable
  | moveOnly
  deriving DecidableEq, Repr

def joinOwn (a b : Ownership) : Ownership :=
  match a, b with
  | .copyable, .copyable => .copyable
  | _, _ => .moveOnly

def foldOwn (xs : List Ownership) : Ownership :=
  xs.foldl joinOwn .copyable

theorem joinOwn_comm (a b : Ownership) :
    joinOwn a b = joinOwn b a := by
  cases a <;> cases b <;> rfl

theorem joinOwn_assoc (a b c : Ownership) :
    joinOwn (joinOwn a b) c = joinOwn a (joinOwn b c) := by
  cases a <;> cases b <;> cases c <;> rfl

theorem joinOwn_idem (a : Ownership) :
    joinOwn a a = a := by
  cases a <;> rfl

theorem joinOwn_moveOnly_absorbing (a : Ownership) :
    joinOwn a .moveOnly = .moveOnly := by
  cases a <;> rfl

theorem foldOwn_nil :
    foldOwn [] = .copyable := by
  rfl

theorem foldOwn_moveOnly_iff (xs : List Ownership) :
    foldOwn xs = .moveOnly ↔ .moveOnly ∈ xs := by
  have hgen : ∀ (init : Ownership) (ys : List Ownership),
      ys.foldl joinOwn init = .moveOnly ↔ init = .moveOnly ∨ .moveOnly ∈ ys := by
    intro init ys
    induction ys generalizing init with
    | nil => simp [List.foldl]
    | cons y rest ih =>
      simp only [List.foldl, List.mem_cons]
      rw [ih (joinOwn init y)]
      cases init <;> cases y <;> simp [joinOwn]
  simpa [foldOwn] using hgen .copyable xs

end F6CodegenTypeOwnership
