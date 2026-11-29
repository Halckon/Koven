/-
  F6 Slice 40: Ownership Place Overlap & Logical Element Index Aliasing
  (mirrors `crates/lang-frontend/src/ownership_checking/place_overlap_kernel.rs`).
-/

namespace F6PlaceOverlap

inductive ElementIndex where
  | known (v : Int)
  | unknown
  deriving DecidableEq, Repr

def elementMayAlias : ElementIndex → ElementIndex → Bool
  | .known l, .known r => l == r
  | _, _ => true

def zipAll {α : Type} (p : α → α → Bool) : List α → List α → Bool
  | [], _ => true
  | _, [] => true
  | x :: xs, y :: ys => p x y && zipAll p xs ys

structure Place (α : Type) where
  root : α
  fields : List α
  elements : List ElementIndex

def placesOverlap {α : Type} [BEq α] (a b : Place α) : Bool :=
  if !(a.root == b.root) || !zipAll (· == ·) a.fields b.fields then
    false
  else if a.fields.length != b.fields.length then
    true
  else
    zipAll elementMayAlias a.elements b.elements

private theorem zipAll_refl {α : Type} (p : α → α → Bool)
    (hrefl : ∀ x, p x x = true) : ∀ xs, zipAll p xs xs = true
  | [] => rfl
  | x :: xs => by
      simp [zipAll, hrefl x, zipAll_refl p hrefl xs]

private theorem zipAll_symm {α : Type} (p : α → α → Bool)
    (hsymm : ∀ x y, p x y = p y x) :
    ∀ xs ys, zipAll p xs ys = zipAll p ys xs
  | [], [] => rfl
  | [], _ :: _ => rfl
  | _ :: _, [] => rfl
  | x :: xs, y :: ys => by
      simp [zipAll, hsymm x y, zipAll_symm p hsymm xs ys]

private theorem beq_symm {α : Type} [DecidableEq α] (x y : α) : (x == y) = (y == x) := by
  by_cases h : x = y
  · subst h; simp
  · have h' : y ≠ x := fun hyx => h hyx.symm
    simp [beq_false_of_ne h, beq_false_of_ne h']

private theorem zipAll_append_left {α : Type} (p : α → α → Bool)
    (hrefl : ∀ x, p x x = true) :
    ∀ xs ys, zipAll p xs (xs ++ ys) = true
  | [], _ => by simp [zipAll]
  | x :: xs, ys => by
      simp [zipAll, hrefl x, zipAll_append_left p hrefl xs ys]

/-- Theorem 1 (`unbounded`): `elementMayAlias` is reflexive, symmetric, `unknown` aliases all,
    and two `known` indices alias iff equal. -/
theorem elementMayAlias_refl_symm_unknown (a b : ElementIndex) :
    elementMayAlias a a = true ∧
    elementMayAlias a b = elementMayAlias b a ∧
    elementMayAlias .unknown a = true ∧
    elementMayAlias a .unknown = true ∧
    (∀ x y : Int, elementMayAlias (.known x) (.known y) = true ↔ x = y) := by
  refine ⟨?_, ?_, ?_, ?_, ?_⟩
  · cases a <;> simp [elementMayAlias]
  · cases a <;> cases b <;> simp [elementMayAlias, beq_symm]
  · cases a <;> rfl
  · cases a <;> rfl
  · intro x y; simp [elementMayAlias]

/-- Theorem 2 (`unbounded`): Every place overlaps itself. -/
theorem placesOverlap_refl {α : Type} [DecidableEq α] (p : Place α) :
    placesOverlap p p = true := by
  unfold placesOverlap
  have hf : zipAll (· == ·) p.fields p.fields = true :=
    zipAll_refl (· == ·) (fun x => by simp) p.fields
  have he : zipAll elementMayAlias p.elements p.elements = true :=
    zipAll_refl elementMayAlias (fun x => (elementMayAlias_refl_symm_unknown x x).1) p.elements
  simp [hf, he]

/-- Theorem 3 (`unbounded`): Place overlap is symmetric for arbitrary roots, fields, and elements. -/
theorem placesOverlap_symm {α : Type} [DecidableEq α] (a b : Place α) :
    placesOverlap a b = placesOverlap b a := by
  unfold placesOverlap
  have hr : (a.root == b.root) = (b.root == a.root) := beq_symm _ _
  have hf : zipAll (· == ·) a.fields b.fields = zipAll (· == ·) b.fields a.fields :=
    zipAll_symm (· == ·) (fun x y => beq_symm x y) a.fields b.fields
  have hl : (a.fields.length != b.fields.length) = (b.fields.length != a.fields.length) := by
    simp [bne, beq_symm]
  have he : zipAll elementMayAlias a.elements b.elements =
      zipAll elementMayAlias b.elements a.elements :=
    zipAll_symm elementMayAlias (fun x y => (elementMayAlias_refl_symm_unknown x y).2.1)
      a.elements b.elements
  rw [hr, hf, hl, he]

/-- Theorem 4 (`unbounded`): Places with distinct roots never overlap. -/
theorem placesOverlap_distinct_root_false {α : Type} [DecidableEq α]
    (a b : Place α) (h : a.root ≠ b.root) :
    placesOverlap a b = false := by
  unfold placesOverlap
  have hb : (a.root == b.root) = false := beq_false_of_ne h
  simp [hb]

/-- Theorem 5 (`unbounded`): With equal roots, a strict field prefix always overlaps
    regardless of element paths. -/
theorem placesOverlap_strict_field_prefix {α : Type} [DecidableEq α]
    (r : α) (fs : List α) (f : α) (rest : List α) (e1 e2 : List ElementIndex) :
    placesOverlap ⟨r, fs, e1⟩ ⟨r, fs ++ f :: rest, e2⟩ = true := by
  unfold placesOverlap
  have hf : zipAll (· == ·) fs (fs ++ f :: rest) = true :=
    zipAll_append_left (· == ·) (fun x => by simp) fs (f :: rest)
  have hlen : (fs.length != (fs ++ f :: rest).length) = true := by
    simp only [List.length_append, List.length_cons, bne_iff_ne, ne_eq]
    omega
  simp [hf, hlen]

/-- Theorem 6 (`unbounded`): With equal roots and identical field paths, overlap holds iff
    all zipped element indices satisfy `elementMayAlias`. -/
theorem placesOverlap_equal_fields_iff_elements_zip {α : Type} [DecidableEq α]
    (r : α) (fs : List α) (e1 e2 : List ElementIndex) :
    placesOverlap ⟨r, fs, e1⟩ ⟨r, fs, e2⟩ = zipAll elementMayAlias e1 e2 := by
  unfold placesOverlap
  have hf : zipAll (· == ·) fs fs = true :=
    zipAll_refl (· == ·) (fun x => by simp) fs
  simp [hf]

end F6PlaceOverlap
