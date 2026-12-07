/-!
# F6 Codegen Provider Lease & Fixed-Point Budget Gate — Machine-Checked Proofs (SPEC-0669)
-/

namespace F6CodegenProviderLeaseGate

inductive MapLeaseStatus where
  | ok
  | sourceLoanInactive
  | missingCursor
  | cursorLeaseMismatch
  deriving DecidableEq

def checkMapLeaseAccess (sourceLive hasCursor cursorPresent cursorLive lineageMatches : Bool) : MapLeaseStatus :=
  if !sourceLive then
    .sourceLoanInactive
  else if hasCursor then
    if !cursorPresent then
      .missingCursor
    else if !cursorLive || !lineageMatches then
      .cursorLeaseMismatch
    else
      .ok
  else
    .ok

def entryDefinitionAvailable (isBlockParam sameBlock domContains : Bool) : Bool :=
  if !isBlockParam && sameBlock then
    false
  else
    domContains

def providerFixedPointBudget (blockCount : Nat) : Nat :=
  let scaled := blockCount * 256
  if scaled < 256 then 256 else scaled

theorem mapLease_inactive_source_first (hc cp cl lm : Bool) :
    checkMapLeaseAccess false hc cp cl lm = .sourceLoanInactive := rfl

theorem mapLease_no_cursor_ok_iff (sl cp cl lm : Bool) :
    checkMapLeaseAccess sl false cp cl lm = .ok ↔ sl = true := by
  cases sl <;> simp [checkMapLeaseAccess]

theorem mapLease_with_cursor_missing (cl lm : Bool) :
    checkMapLeaseAccess true true false cl lm = .missingCursor := rfl

theorem mapLease_with_cursor_ok_iff (sl cp cl lm : Bool) :
    checkMapLeaseAccess sl true cp cl lm = .ok ↔
      sl = true ∧ cp = true ∧ cl = true ∧ lm = true := by
  cases sl <;> cases cp <;> cases cl <;> cases lm <;> simp [checkMapLeaseAccess]

theorem entryDefAvailable_same_block_inst_false (dom : Bool) :
    entryDefinitionAvailable false true dom = false := rfl

theorem providerBudget_at_least_256 (n : Nat) :
    256 ≤ providerFixedPointBudget n := by
  unfold providerFixedPointBudget
  dsimp only
  split
  · exact Nat.le_refl 256
  · next h => exact Nat.not_lt.mp h

end F6CodegenProviderLeaseGate
