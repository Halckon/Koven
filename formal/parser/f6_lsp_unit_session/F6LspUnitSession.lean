/-!
F6 (`SPEC-0581`): `lang-lsp/unit_session` overlay open/change protocol gates
and closed-document disk freshness routing.

Evidence level: `proved (model, unbounded)` for Theorems 2–4;
`proved (model, complete finite domain)` for Theorems 1, 5–6 (zero Mathlib, zero `sorry`).
-/

namespace F6LspUnitSession

inductive OverlayOpenError where
  | unknownUri
  | duplicateOpen
  deriving DecidableEq, Repr

def checkOverlayOpen (knownUri alreadyOpen : Bool) : Except OverlayOpenError Unit :=
  if !knownUri then
    .error .unknownUri
  else if alreadyOpen then
    .error .duplicateOpen
  else
    .ok ()

inductive OverlayChangeError where
  | unopened
  | nonIncreasingVersion
  deriving DecidableEq, Repr

def checkOverlayChange (currentVersion : Option Int) (nextVersion : Int) :
    Except OverlayChangeError Unit :=
  match currentVersion with
  | none => .error .unopened
  | some cur =>
      if nextVersion ≤ cur then
        .error .nonIncreasingVersion
      else
        .ok ()

inductive ClosedDocFreshness where
  | openOverlayFresh
  | readAndCompareDisk
  | virtualFresh
  | missingDiskPathStale
  deriving DecidableEq, Repr

def classifyFreshness (hasOverlay isDiskBacked hasFilePath pathExists : Bool) :
    ClosedDocFreshness :=
  if hasOverlay then
    .openOverlayFresh
  else if hasFilePath then
    if isDiskBacked || pathExists then .readAndCompareDisk else .virtualFresh
  else if isDiskBacked then
    .missingDiskPathStale
  else
    .virtualFresh

/-- Theorem 1 (complete finite domain): unknown URI strictly takes precedence over duplicate open. -/
theorem checkOverlayOpen_unknown_precedence (alreadyOpen : Bool) :
    checkOverlayOpen false alreadyOpen = .error .unknownUri := by
  cases alreadyOpen <;> rfl

/-- Theorem 2 (unbounded): `checkOverlayChange` on an unopened URI always returns `.unopened`. -/
theorem checkOverlayChange_unopened (next : Int) :
    checkOverlayChange none next = .error .unopened := by
  rfl

/-- Theorem 3 (unbounded): `checkOverlayChange (some cur) next` succeeds iff `cur < next`. -/
theorem checkOverlayChange_ok_iff (cur next : Int) :
    checkOverlayChange (some cur) next = .ok () ↔ cur < next := by
  unfold checkOverlayChange
  by_cases h : next ≤ cur
  · have hlt : ¬ (cur < next) := by omega
    simp [h, hlt]
  · have hlt : cur < next := by omega
    simp [h, hlt]

/-- Theorem 4 (unbounded): equal version (`next = cur`) is always rejected as `.nonIncreasingVersion`. -/
theorem checkOverlayChange_same_version_rejected (v : Int) :
    checkOverlayChange (some v) v = .error .nonIncreasingVersion := by
  simp [checkOverlayChange]

/-- Theorem 5 (complete finite domain): an open overlay always short-circuits to `.openOverlayFresh`. -/
theorem classifyFreshness_overlay_precedence (d p e : Bool) :
    classifyFreshness true d p e = .openOverlayFresh := by
  cases d <;> cases p <;> cases e <;> rfl

/-- Theorem 6 (complete finite domain): a closed disk-backed URI without a file path is always stale. -/
theorem classifyFreshness_diskBacked_noPath_stale (e : Bool) :
    classifyFreshness false true false e = .missingDiskPathStale := by
  cases e <;> rfl

end F6LspUnitSession
