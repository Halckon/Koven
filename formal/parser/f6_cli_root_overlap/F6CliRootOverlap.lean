namespace F6CliRootOverlap

def isLogicalAncestor : List Nat -> List Nat -> Bool
  | [], 47 :: _ => true
  | [], _ => false
  | _ :: _, [] => false
  | a :: xs, b :: ys => (a == b) && isLogicalAncestor xs ys

def rootsOverlap (xs ys : List Nat) : Bool :=
  (xs == ys) || isLogicalAncestor xs ys || isLogicalAncestor ys xs

theorem isLogicalAncestor_strict_len :
    ∀ (xs ys : List Nat), isLogicalAncestor xs ys = true -> xs.length < ys.length
  | [], [] => by simp [isLogicalAncestor]
  | [], y :: ys => by
      intro _
      simp
  | _ :: _, [] => by simp [isLogicalAncestor]
  | x :: xs, y :: ys => by
      intro h
      simp [isLogicalAncestor] at h
      have ih := isLogicalAncestor_strict_len xs ys h.2
      exact Nat.succ_lt_succ ih

theorem isLogicalAncestor_irrefl (xs : List Nat) :
    isLogicalAncestor xs xs = false := by
  cases h : isLogicalAncestor xs xs with
  | false => rfl
  | true =>
      have hlt := isLogicalAncestor_strict_len xs xs h
      exact False.elim (Nat.lt_irrefl xs.length hlt)

theorem isLogicalAncestor_asymm (xs ys : List Nat)
    (hxy : isLogicalAncestor xs ys = true) :
    isLogicalAncestor ys xs = false := by
  cases hyx : isLogicalAncestor ys xs with
  | false => rfl
  | true =>
      have h1 := isLogicalAncestor_strict_len xs ys hxy
      have h2 := isLogicalAncestor_strict_len ys xs hyx
      exact False.elim (Nat.lt_irrefl xs.length (Nat.lt_trans h1 h2))

theorem rootsOverlap_refl (xs : List Nat) :
    rootsOverlap xs xs = true := by
  simp [rootsOverlap]

theorem rootsOverlap_symm (xs ys : List Nat) :
    rootsOverlap xs ys = rootsOverlap ys xs := by
  by_cases h : xs = ys
  · subst h
    rfl
  · have h1 : (xs == ys) = false := beq_false_of_ne h
    have h2 : (ys == xs) = false := beq_false_of_ne (Ne.symm h)
    simp [rootsOverlap, h1, h2, Bool.or_comm]

theorem rootsOverlap_of_ancestor (xs ys : List Nat)
    (h : isLogicalAncestor xs ys = true) :
    rootsOverlap xs ys = true := by
  simp [rootsOverlap, h]

end F6CliRootOverlap
