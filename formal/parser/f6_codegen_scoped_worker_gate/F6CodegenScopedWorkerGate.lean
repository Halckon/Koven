namespace F6CodegenScopedWorkerGate

def scopedPackValid (pe re nr cn ca rc : Bool) : Bool :=
  pe && re && !nr && cn && ca && rc

def scopedWorkerHeaderValid
    (ownerCount : Nat) (distinctIfTwo allCarriers hasRecv hasRet hasBr hasCr nr : Bool) : Bool :=
  allCarriers && (ownerCount != 2 || distinctIfTwo) &&
    !hasRecv && !hasRet && !hasBr && !hasCr && !nr

theorem scopedPackValid_iff (pe re nr cn ca rc : Bool) :
    scopedPackValid pe re nr cn ca rc = true ↔
      pe = true ∧ re = true ∧ nr = false ∧ cn = true ∧ ca = true ∧ rc = true := by
  cases pe <;> cases re <;> cases nr <;> cases cn <;> cases ca <;> cases rc <;>
    simp [scopedPackValid]

theorem scopedPackValid_neverReturns_false (pe re cn ca rc : Bool) :
    scopedPackValid pe re true cn ca rc = false := by
  cases pe <;> cases re <;> cases cn <;> cases ca <;> cases rc <;> simp [scopedPackValid]

theorem scopedPackValid_emptyCaptures_false (pe re nr ca rc : Bool) :
    scopedPackValid pe re nr false ca rc = false := by
  cases pe <;> cases re <;> cases nr <;> cases ca <;> cases rc <;> simp [scopedPackValid]

theorem scopedWorker_twoOwners_requires_distinct (allC recv ret br cr nr : Bool) :
    scopedWorkerHeaderValid 2 false allC recv ret br cr nr = false := by
  cases allC <;> cases recv <;> cases ret <;> cases br <;> cases cr <;> cases nr <;>
    simp [scopedWorkerHeaderValid]

theorem scopedWorker_oneOwner_ignores_distinct (d1 d2 allC recv ret br cr nr : Bool) :
    scopedWorkerHeaderValid 1 d1 allC recv ret br cr nr =
      scopedWorkerHeaderValid 1 d2 allC recv ret br cr nr := by
  simp [scopedWorkerHeaderValid]

theorem scopedWorker_receiver_rejected (n : Nat) (d allC ret br cr nr : Bool) :
    scopedWorkerHeaderValid n d allC true ret br cr nr = false := by
  simp [scopedWorkerHeaderValid]

end F6CodegenScopedWorkerGate
