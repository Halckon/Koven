namespace F6LoopNoCarry

inductive NoCarryPhase where
  | unclaimed
  | acquiring
  | live
  | returning
  | released
  | removing
  | ended
  | closed
  deriving DecidableEq, Repr

structure NoCarryState where
  phase : NoCarryPhase
  valid : Bool
  next : Nat
  deriving DecidableEq, Repr

def transitionClaim (s : NoCarryState) (scopeMatches entryMatches : Bool) : NoCarryState :=
  let v := s.valid && (s.phase == .unclaimed) && scopeMatches && entryMatches
  { s with valid := v, phase := if v then .acquiring else s.phase }

def transitionAcquired (s : NoCarryState) (exact bindingMatches : Bool) : NoCarryState :=
  let v := s.valid && exact && (s.phase == .acquiring) && bindingMatches
  { s with valid := v, phase := if v then .live else s.phase }

def transitionPrepareReturn (s : NoCarryState) (exact callMatches liveMatches : Bool) : NoCarryState :=
  let v := s.valid && exact && (s.phase == .live) && callMatches && liveMatches
  { s with valid := v, phase := if v then .returning else s.phase }

def transitionReleased (s : NoCarryState) (ticketMatches indexMatches expectedMatches liveMatches : Bool) : NoCarryState :=
  let v := s.valid && (s.phase == .returning) && ticketMatches && indexMatches && expectedMatches && liveMatches
  { s with valid := v, phase := if v then .released else s.phase }

def transitionComplete (s : NoCarryState) (normal ticketMatches indexMatches actualMatches liveMatches : Bool) : NoCarryState :=
  let v := s.valid && normal && (s.phase == .released) && ticketMatches && indexMatches && actualMatches && liveMatches
  if v then { phase := .live, valid := true, next := s.next + 1 }
  else { s with valid := false }

def transitionRemoving (s : NoCarryState) (consumerCount : Nat) (bindingMatches liveMatches lastStmtMatches : Bool) : NoCarryState :=
  let v := s.valid && (s.phase == .live) && (s.next == consumerCount) && bindingMatches && liveMatches && lastStmtMatches
  { s with valid := v, phase := if v then .removing else s.phase }

def transitionRemoved (s : NoCarryState) (exact ticketMatches entryMatches : Bool) : NoCarryState :=
  let v := s.valid && exact && (s.phase == .removing) && ticketMatches && entryMatches
  { s with valid := v, phase := if v then .ended else s.phase }

def transitionClose (s : NoCarryState) (onlyNormal exactFacts normalMatches scopeMatches : Bool) : NoCarryState :=
  let v := s.valid && (s.phase == .ended) && onlyNormal && exactFacts && normalMatches && scopeMatches
  { s with valid := v, phase := if v then .closed else s.phase }

def canFinish (s : NoCarryState) (onlyNormal exactFacts normalMatches : Bool) : Bool :=
  s.valid && (s.phase == .closed) && onlyNormal && exactFacts && normalMatches

/-- 定理 1（unbounded）：一旦 `valid = false`，全部 8 个状态转移均不可逆地保持 `valid = false`。 -/
theorem invalid_latch_absorbing (p : NoCarryPhase) (n c : Nat) (b1 b2 b3 b4 b5 : Bool) :
    let s : NoCarryState := { phase := p, valid := false, next := n }
    (transitionClaim s b1 b2).valid = false ∧
    (transitionAcquired s b1 b2).valid = false ∧
    (transitionPrepareReturn s b1 b2 b3).valid = false ∧
    (transitionReleased s b1 b2 b3 b4).valid = false ∧
    (transitionComplete s b1 b2 b3 b4 b5).valid = false ∧
    (transitionRemoving s c b1 b2 b3).valid = false ∧
    (transitionRemoved s b1 b2 b3).valid = false ∧
    (transitionClose s b1 b2 b3 b4).valid = false := by
  simp [transitionClaim, transitionAcquired, transitionPrepareReturn, transitionReleased,
        transitionComplete, transitionRemoving, transitionRemoved, transitionClose]

/-- 定理 2（unbounded）：`canFinish` 为真严格要求 `valid = true` 且 `phase = .closed`。 -/
theorem finish_requires_valid_closed (s : NoCarryState) (onlyNormal exactFacts normalMatches : Bool)
    (h : canFinish s onlyNormal exactFacts normalMatches = true) :
    s.valid = true ∧ s.phase = .closed := by
  unfold canFinish at h
  cases hv : s.valid <;> cases hp : s.phase <;> simp [hv, hp] at h ⊢

/-- 定理 3（unbounded）：`transitionClose` 仅可从有效 `ended` 状态进入有效 `closed` 状态。 -/
theorem close_requires_ended_and_valid (s : NoCarryState) (onlyNormal exactFacts normalMatches scopeMatches : Bool)
    (h : (transitionClose s onlyNormal exactFacts normalMatches scopeMatches).valid = true) :
    s.valid = true ∧ s.phase = .ended ∧
    (transitionClose s onlyNormal exactFacts normalMatches scopeMatches).phase = .closed := by
  unfold transitionClose at h ⊢
  cases hv : s.valid <;> cases hp : s.phase <;> simp [hv, hp] at h ⊢
  simp [h]

/-- 定理 4（unbounded）：`transitionRemoving` 成功严格要求处于 `live` 且已完成全部 `consumerCount` 个消费者。 -/
theorem removing_requires_all_consumers_completed (s : NoCarryState) (consumerCount : Nat)
    (bindingMatches liveMatches lastStmtMatches : Bool)
    (h : (transitionRemoving s consumerCount bindingMatches liveMatches lastStmtMatches).valid = true) :
    s.valid = true ∧ s.phase = .live ∧ s.next = consumerCount := by
  unfold transitionRemoving at h
  cases hv : s.valid <;> cases hp : s.phase <;> simp [hv, hp] at h ⊢
  exact h.1.1.1

/-- 定理 5（unbounded）：`transitionComplete` 成功严格要求处于 `released`，并精确递进 `next + 1` 返回 `live`。 -/
theorem complete_increments_next_and_returns_live (s : NoCarryState)
    (normal ticketMatches indexMatches actualMatches liveMatches : Bool)
    (h : (transitionComplete s normal ticketMatches indexMatches actualMatches liveMatches).valid = true) :
    s.valid = true ∧ s.phase = .released ∧
    (transitionComplete s normal ticketMatches indexMatches actualMatches liveMatches).phase = .live ∧
    (transitionComplete s normal ticketMatches indexMatches actualMatches liveMatches).next = s.next + 1 := by
  unfold transitionComplete at h ⊢
  cases hv : s.valid <;> cases hp : s.phase <;> simp [hv, hp] at h ⊢
  split at h
  · rename_i hcond
    simp [hcond]
  · cases h

/-- 定理 6（unbounded）：`Unclaimed → Acquiring → Live` 两步组合有效当且仅当全部前提成立。 -/
theorem claim_to_acquired_exact (n : Nat) (scopeMatches entryMatches exact bindingMatches : Bool) :
    let s0 : NoCarryState := { phase := .unclaimed, valid := true, next := n }
    let s2 := transitionAcquired (transitionClaim s0 scopeMatches entryMatches) exact bindingMatches
    s2.valid = true ↔
      (scopeMatches = true ∧ entryMatches = true ∧ exact = true ∧ bindingMatches = true) := by
  cases scopeMatches <;> cases entryMatches <;> cases exact <;> cases bindingMatches <;>
    simp [transitionClaim, transitionAcquired]

end F6LoopNoCarry
