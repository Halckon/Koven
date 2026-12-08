/-!
# F6 Codegen Function Header & Non-Null Edge Gate — Machine-Checked Proofs (SPEC-0668)
-/

namespace F6CodegenFunctionHeaderGate

def isValidInstanceReceiver (receiverIsPlace firstParamMatches : Bool) : Bool :=
  !receiverIsPlace && firstParamMatches

def isValidNeverReturnsHeader (neverReturns : Bool) (returnCount : Nat) (hasBorrow hasCarrier : Bool) : Bool :=
  !neverReturns || (decide (returnCount = 0) && !hasBorrow && !hasCarrier)

def isValidNormalReturn (hasBorrow neverReturns : Bool) (actual expected : Nat) : Bool :=
  !hasBorrow && !neverReturns && decide (actual = expected)

def isValidNonNullEdgeArity (targetParams edgeArgs : Nat) : Bool :=
  decide (targetParams = edgeArgs + 1)

def isProofClosedNonNull (hasUniqueSource targetIsEntry viewMatches sourceMatches : Bool) : Bool :=
  if hasUniqueSource && targetIsEntry then
    false
  else
    viewMatches && (!hasUniqueSource || sourceMatches)

theorem instanceReceiver_rejects_place (m : Bool) :
    isValidInstanceReceiver true m = false := rfl

theorem neverReturns_rejects_any_result (rc : Nat) (hb hc : Bool) :
    isValidNeverReturnsHeader true rc hb hc = true →
      rc = 0 ∧ hb = false ∧ hc = false := by
  cases hb <;> cases hc <;> simp [isValidNeverReturnsHeader]

theorem neverReturns_false_always_ok (rc : Nat) (hb hc : Bool) :
    isValidNeverReturnsHeader false rc hb hc = true := rfl

theorem normalReturn_rejects_borrow_or_never (hb nr : Bool) (a e : Nat)
    (h : hb = true ∨ nr = true) :
    isValidNormalReturn hb nr a e = false := by
  rcases h with rfl | rfl
  · rfl
  · cases hb <;> rfl

theorem nonNullEdgeArity_iff (p a : Nat) :
    isValidNonNullEdgeArity p a = true ↔ p = a + 1 := by
  simp [isValidNonNullEdgeArity]

theorem proofClosedNonNull_unique_rejects_entry (vm sm : Bool) :
    isProofClosedNonNull true true vm sm = false := rfl

end F6CodegenFunctionHeaderGate
