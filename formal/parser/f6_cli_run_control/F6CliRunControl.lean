/-!
F6 (`SPEC-0585`): `lang-cli-kernel/run_control` signal state machine,
SIGKILL escalation policy, and PGID-preserving child reap gate.

Evidence level: `proved (model, unbounded)` for Theorems 1–3;
`proved (model, complete finite domain)` for Theorems 4–6 (zero Mathlib, zero `sorry`).
-/

namespace F6CliRunControl

/-- Structured model of the `(firstSignal, repeated)` bit-packed signal state. -/
structure SignalState where
  firstSignal : Option Nat
  repeated : Bool
  deriving DecidableEq, Repr

def initSignalState : SignalState := ⟨none, false⟩

def recordSignal (s : SignalState) (sig : Nat) : SignalState :=
  match s.firstSignal with
  | none => ⟨some sig, false⟩
  | some first => ⟨some first, true⟩

def shouldEscalateSigkill (alreadyKilled repeated graceElapsed : Bool) : Bool :=
  !alreadyKilled && (repeated || graceElapsed)

def canReapChild (stdoutDone stderrDone forwarded killed : Bool) : Bool :=
  stdoutDone && stderrDone && (!forwarded || killed)

/-- Theorem 1 (unbounded): recording the first signal stores it with `repeated = false`. -/
theorem recordSignal_first (sig : Nat) :
    recordSignal initSignalState sig = ⟨some sig, false⟩ := by
  rfl

/-- Theorem 2 (unbounded): a subsequent signal never overwrites the first recorded signal
and sets `repeated = true`. -/
theorem recordSignal_preserves_first (s : SignalState) (first second : Nat)
    (h : s.firstSignal = some first) :
    (recordSignal s second).firstSignal = some first ∧
    (recordSignal s second).repeated = true := by
  cases s with
  | mk fs rep =>
      simp only at h
      subst h
      exact ⟨rfl, rfl⟩

/-- Theorem 3 (unbounded): recording two arbitrary signals preserves the first signal verbatim. -/
theorem recordSignal_two_preserves_first (a b : Nat) :
    (recordSignal (recordSignal initSignalState a) b).firstSignal = some a := by
  rfl

/-- Theorem 4 (complete finite domain): once `alreadyKilled = true`, SIGKILL escalation never re-fires. -/
theorem shouldEscalateSigkill_idempotent (repeated grace : Bool) :
    shouldEscalateSigkill true repeated grace = false := by
  cases repeated <;> cases grace <;> rfl

/-- Theorem 5 (complete finite domain): if cancellation was forwarded and SIGKILL has not yet run,
reaping the child leader is always forbidden (preserves PGID reservation). -/
theorem canReapChild_forwarded_requires_kill (out err : Bool) :
    canReapChild out err true false = false := by
  cases out <;> cases err <;> rfl

/-- Theorem 6 (complete finite domain): `canReapChild` requires both output pipes to be drained. -/
theorem canReapChild_requires_both_pipes (forwarded killed : Bool) :
    canReapChild false true forwarded killed = false ∧
    canReapChild true false forwarded killed = false := by
  cases forwarded <;> cases killed <;> exact ⟨rfl, rfl⟩

end F6CliRunControl
