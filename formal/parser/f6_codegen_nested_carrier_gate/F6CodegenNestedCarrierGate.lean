/-!
# F6 Codegen Nested Carrier Gate — Machine-Checked Proofs (SPEC-0671)
-/

namespace F6CodegenNestedCarrierGate

inductive NestedSelection where
  | thin
  | incoming
  | local_
  deriving DecidableEq

def isNestedCarrierSignature (paramCount : Nat) (ownerIsCarrier flagsIsBoolList : Bool) (blockCount : Nat) : Bool :=
  decide (paramCount = 2) && ownerIsCarrier && flagsIsBoolList && decide (blockCount > 4)

def isNestedInvokeClean (hp he hi hl hli hpa : Bool) (sel : NestedSelection) (ht : Bool) : Bool :=
  !hp && !he && !hi && !hl && !hli && !hpa &&
    (match sel with | .thin => true | _ => !ht)

def isNestedEarlyDropAllowed (nf hl ti ho tt clf tl : Bool) : Bool :=
  ((nf || hl) && ti) || (ho && tt) || (clf && tl)

def isNestedVerifyComplete (vb tb sc : Nat) (ot oi ol : Bool) : Bool :=
  decide (vb = tb) && decide (sc = 2) && ot && oi && ol

theorem nestedSig_requires_two_params_and_gt4_blocks (pc : Nat) (oc fl : Bool) (bc : Nat) :
    isNestedCarrierSignature pc oc fl bc = true → pc = 2 ∧ bc > 4 := by
  simp [isNestedCarrierSignature]
  intro hpc _ _ hbc
  exact ⟨hpc, hbc⟩

theorem nestedInvokeClean_requires_no_live_aux (hp he hi hl hli hpa : Bool) (sel : NestedSelection) (ht : Bool) :
    isNestedInvokeClean hp he hi hl hli hpa sel ht = true →
      hp = false ∧ he = false ∧ hi = false ∧ hl = false ∧ hli = false ∧ hpa = false := by
  cases hp <;> cases he <;> cases hi <;> cases hl <;> cases hli <;> cases hpa <;>
    simp [isNestedInvokeClean]

theorem nestedInvokeClean_nonthin_requires_no_thin (hp he hi hl hli hpa : Bool) (sel : NestedSelection)
    (h : sel ≠ .thin) :
    isNestedInvokeClean hp he hi hl hli hpa sel true = false := by
  cases sel with
  | thin => exact absurd rfl h
  | incoming => cases hp <;> cases he <;> cases hi <;> cases hl <;> cases hli <;> cases hpa <;> rfl
  | local_ => cases hp <;> cases he <;> cases hi <;> cases hl <;> cases hli <;> cases hpa <;> rfl

theorem nestedInvokeClean_thin_allows_thin :
    isNestedInvokeClean false false false false false false .thin true = true := rfl

theorem nestedEarlyDrop_none_taken_false (nf hl ho clf : Bool) :
    isNestedEarlyDropAllowed nf hl false ho false clf false = false := by
  cases nf <;> cases hl <;> cases ho <;> cases clf <;> rfl

theorem nestedVerifyComplete_requires_all_three_outcomes (vb tb sc : Nat) (ot oi ol : Bool) :
    isNestedVerifyComplete vb tb sc ot oi ol = true →
      vb = tb ∧ sc = 2 ∧ ot = true ∧ oi = true ∧ ol = true := by
  simp [isNestedVerifyComplete]
  intro h1 h2 h3 h4 h5
  exact ⟨h1, h2, h3, h4, h5⟩

end F6CodegenNestedCarrierGate
