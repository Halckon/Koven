/-!
F6 (`SPEC-0582`): `lang-lsp/server` single full-document change guard,
unit notification fallback routing, and definition response shape partition.

Evidence level: `proved (model, unbounded)` for Theorems 1 and 4–6;
`proved (model, complete finite domain)` for Theorems 2–3 (zero Mathlib, zero `sorry`).
-/

namespace F6LspServer

def isValidSingleFullChange (count : Nat) (hasRange hasRangeLen : Bool) : Bool :=
  decide (count = 1) && !hasRange && !hasRangeLen

inductive UnitNotificationRoute where
  | fallbackSingleDoc
  | sessionUnit
  deriving DecidableEq, Repr

def routeUnitNotification (workspaceManifest hasDocUri inSession : Bool) : UnitNotificationRoute :=
  if workspaceManifest && hasDocUri && !inSession then
    .fallbackSingleDoc
  else
    .sessionUnit

inductive DefResponseShape where
  | empty
  | scalar
  | array
  deriving DecidableEq, Repr

def classifyDefResponse : Nat → DefResponseShape
  | 0 => .empty
  | 1 => .scalar
  | _ + 2 => .array

/-- Theorem 1 (unbounded): `isValidSingleFullChange` holds iff `count = 1 ∧ !hasRange ∧ !hasRangeLen`. -/
theorem isValidSingleFullChange_iff (count : Nat) (hasRange hasRangeLen : Bool) :
    isValidSingleFullChange count hasRange hasRangeLen = true ↔
      count = 1 ∧ hasRange = false ∧ hasRangeLen = false := by
  unfold isValidSingleFullChange
  cases hasRange <;> cases hasRangeLen <;> simp

/-- Theorem 2 (complete finite domain): default mode (`workspaceManifest = false`) always routes
unit notifications to `.sessionUnit` (preserves ADR-0021). -/
theorem routeUnitNotification_default_session (hasDocUri inSession : Bool) :
    routeUnitNotification false hasDocUri inSession = .sessionUnit := by
  cases hasDocUri <;> cases inSession <;> rfl

/-- Theorem 3 (complete finite domain): `fallbackSingleDoc` is selected iff
`workspaceManifest = true ∧ hasDocUri = true ∧ inSession = false`. -/
theorem routeUnitNotification_fallback_iff (m u s : Bool) :
    routeUnitNotification m u s = .fallbackSingleDoc ↔ m = true ∧ u = true ∧ s = false := by
  cases m <;> cases u <;> cases s <;> decide

/-- Theorem 4 (unbounded): `classifyDefResponse n = .empty ↔ n = 0`. -/
theorem classifyDefResponse_empty_iff (n : Nat) :
    classifyDefResponse n = .empty ↔ n = 0 := by
  cases n with
  | zero => simp [classifyDefResponse]
  | succ k => cases k <;> simp [classifyDefResponse]

/-- Theorem 5 (unbounded): `classifyDefResponse n = .scalar ↔ n = 1`. -/
theorem classifyDefResponse_scalar_iff (n : Nat) :
    classifyDefResponse n = .scalar ↔ n = 1 := by
  cases n with
  | zero => simp [classifyDefResponse]
  | succ k => cases k <;> simp [classifyDefResponse]

/-- Theorem 6 (unbounded): `classifyDefResponse n = .array ↔ 2 ≤ n`. -/
theorem classifyDefResponse_array_iff (n : Nat) :
    classifyDefResponse n = .array ↔ 2 ≤ n := by
  cases n with
  | zero => simp [classifyDefResponse]
  | succ k =>
      cases k with
      | zero => simp [classifyDefResponse]
      | succ m =>
          have hge : 2 ≤ m + 2 := by omega
          simp [classifyDefResponse, hge]

end F6LspServer
