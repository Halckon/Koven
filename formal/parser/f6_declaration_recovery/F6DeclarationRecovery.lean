/-!
  F6 Slice 28 (`SPEC-0528`): `recovery.rs` main declaration recovery loop +
  `trial/recovery.rs` machine-checked model proofs.

  Covers:
  1. Well-founded cursor progress & termination of `recover_declaration_tokens` (unbounded).
  2. Strict nesting & upper-bound invariant of `paired_groups` under
     `can_push_paired_group_closer` (unbounded).
  3. Coupled `(owners, delimiters)` stack baseline monotonicity & non-crossing pop invariant
     (unbounded).
  4. `recovery_type_list_action` dispatch over `Option CallTrial × Bool` (unbounded).
  5. `classify_recovery_token_effect` 7-way partition & opener-to-closer mapping
     (complete finite domain).
  6. `supertype_header_owner`, `may_pair_recovery_group`, `recovery_delimiter_shield_flags`,
     and `recovery_should_accept_soft_comma` (complete finite domain).

  Evidence classification:
  - 4 theorems: `proved (model, unbounded)`
  - 2 theorems: `proved (model, complete finite domain)`
  - Does NOT claim full-input production G4.
-/

namespace F6DeclarationRecovery

/-! ### 1. Well-founded cursor progress & termination -/

inductive RecoveryStepOutcome where
  | stop
  | advance (nextIndex : Nat)
  deriving DecidableEq, Repr

def runRecoverySteps (len : Nat) : Nat → List RecoveryStepOutcome → Nat
  | idx, [] => idx
  | idx, .stop :: _ => idx
  | idx, .advance nextIdx :: rest =>
      if idx < nextIdx ∧ nextIdx ≤ len then
        runRecoverySteps len nextIdx rest
      else
        idx

/-- Theorem 1 (unbounded): Every valid advancing step strictly shrinks `len - idx`,
    so `runRecoverySteps` preserves `start ≤ final ≤ len` and strictly progresses on each
    advancing transition. -/
theorem recoveryLoop_well_founded_progress (len start : Nat) (hstart : start ≤ len)
    (steps : List RecoveryStepOutcome) :
    let final := runRecoverySteps len start steps
    start ≤ final ∧ final ≤ len ∧
    ∀ nextIdx, start < nextIdx → nextIdx ≤ len → len - nextIdx < len - start := by
  have hbounds : ∀ (idx : Nat) (hidx : idx ≤ len) (ss : List RecoveryStepOutcome),
      idx ≤ runRecoverySteps len idx ss ∧ runRecoverySteps len idx ss ≤ len := by
    intro idx hidx ss
    induction ss generalizing idx with
    | nil => exact ⟨Nat.le_refl _, hidx⟩
    | cons s rest ih =>
        cases s with
        | stop => exact ⟨Nat.le_refl _, hidx⟩
        | advance nextIdx =>
            simp only [runRecoverySteps]
            split
            · rename_i hcond
              have hrest := ih nextIdx hcond.2
              exact ⟨Nat.le_trans (Nat.le_of_lt hcond.1) hrest.1, hrest.2⟩
            · exact ⟨Nat.le_refl _, hidx⟩
  have hb := hbounds start hstart steps
  refine ⟨hb.1, hb.2, ?_⟩
  intro nextIdx hlt hle
  omega

/-! ### 2. `paired_groups` strict nesting & proven closer upper bound -/

def canPushPairedGroupCloser (closer : Nat) (provenLimit outerCloser : Option Nat) : Bool :=
  let withinLimit := match provenLimit with
    | some limit => closer < limit
    | none => true
  let insideOuter := match outerCloser with
    | some outer => closer < outer
    | none => true
  withinLimit && insideOuter

inductive PairedOp where
  | push (closer : Nat)
  | pop
  deriving DecidableEq, Repr

def stepPairedGroups (limit : Option Nat) (stack : List Nat) : PairedOp → List Nat
  | .push closer =>
      if canPushPairedGroupCloser closer limit stack.head? then
        closer :: stack
      else
        stack
  | .pop =>
      stack.tail

def runPairedGroups (limit : Option Nat) (stack : List Nat) (ops : List PairedOp) : List Nat :=
  ops.foldl (stepPairedGroups limit) stack

def pairedStackValid (limit : Option Nat) : List Nat → Prop
  | [] => True
  | c :: rest =>
      (match limit with | some l => c < l | none => True) ∧
      (match rest with | [] => True | outer :: _ => c < outer) ∧
      pairedStackValid limit rest

/-- Theorem 2 (unbounded): Starting from `[]`, any sequence of guarded pushes and pops
    maintains strictly increasing closers from top to bottom (`inner < outer`) and `< limit`. -/
theorem pairedGroupPush_strictly_decreasing_and_bounded
    (limit : Option Nat) (ops : List PairedOp) :
    pairedStackValid limit (runPairedGroups limit [] ops) := by
  suffices h : ∀ (stack : List Nat) (ops : List PairedOp),
      pairedStackValid limit stack →
      pairedStackValid limit (runPairedGroups limit stack ops) by
    exact h [] ops trivial
  intro stack ops
  induction ops generalizing stack with
  | nil => intro hv; exact hv
  | cons op rest ih =>
      intro hv
      apply ih
      cases op with
      | pop =>
          cases stack with
          | nil => exact trivial
          | cons _ tl => exact hv.2.2
      | push closer =>
          simp only [stepPairedGroups]
          by_cases hcan : canPushPairedGroupCloser closer limit stack.head? = true
          · simp only [hcan, ↓reduceIte]
            simp only [canPushPairedGroupCloser, Bool.and_eq_true] at hcan
            refine ⟨?_, ?_, hv⟩
            · cases limit with
              | none => exact trivial
              | some l => simpa using hcan.1
            · cases stack with
              | nil => exact trivial
              | cons outer _ => simpa using hcan.2
          · simp only [hcan, ↓reduceIte]
            exact hv

/-! ### 3. Coupled `(owners, delimiters)` stack baseline invariant -/

def ownerBaseline (owners : List Nat) : Nat :=
  match owners with
  | depth :: _ => depth
  | [] => 0

inductive StackOp where
  | pushOwner
  | popOwner
  | pushDelim
  | popDelim
  deriving DecidableEq, Repr

structure OwnerDelimState where
  owners : List Nat   -- saved delimiter depths, top-first
  delimLen : Nat
  deriving DecidableEq, Repr

def stepOwnerDelim (s : OwnerDelimState) : StackOp → OwnerDelimState
  | .pushOwner => { owners := s.delimLen :: s.owners, delimLen := s.delimLen }
  | .popOwner =>
      match s.owners with
      | baseline :: rest => { owners := rest, delimLen := baseline }
      | [] => s
  | .pushDelim => { s with delimLen := s.delimLen + 1 }
  | .popDelim =>
      if s.delimLen > ownerBaseline s.owners then
        { s with delimLen := s.delimLen - 1 }
      else
        s

def runOwnerDelim (s : OwnerDelimState) (ops : List StackOp) : OwnerDelimState :=
  ops.foldl stepOwnerDelim s

def ownersBoundedBy (bound : Nat) : List Nat → Prop
  | [] => True
  | d :: rest => d ≤ bound ∧ ownersBoundedBy d rest

private theorem ownersBoundedBy_mono {a b : Nat} (hab : a ≤ b) :
    ∀ {xs : List Nat}, ownersBoundedBy a xs → ownersBoundedBy b xs
  | [], _ => trivial
  | _ :: _, ⟨h1, h2⟩ => ⟨Nat.le_trans h1 hab, h2⟩

/-- Theorem 3 (unbounded): Across any sequence of owner/delimiter stack operations from empty,
    saved owner baselines stay monotonically non-decreasing (top ≥ outer) and `≤ delimLen`,
    and `popDelim` never crosses `ownerBaseline`. -/
theorem ownerDelimiterStack_baseline_invariant (ops : List StackOp) :
    let final := runOwnerDelim { owners := [], delimLen := 0 } ops
    ownersBoundedBy final.delimLen final.owners ∧
    ownerBaseline final.owners ≤ final.delimLen := by
  suffices h : ∀ (s : OwnerDelimState) (ops : List StackOp),
      ownersBoundedBy s.delimLen s.owners →
      let final := runOwnerDelim s ops
      ownersBoundedBy final.delimLen final.owners ∧
      ownerBaseline final.owners ≤ final.delimLen by
    exact h { owners := [], delimLen := 0 } ops trivial
  intro s ops
  induction ops generalizing s with
  | nil =>
      intro hv
      refine ⟨hv, ?_⟩
      cases h : s.owners with
      | nil => simp [runOwnerDelim, ownerBaseline, h]
      | cons d _ =>
          rw [h] at hv
          simpa [runOwnerDelim, ownerBaseline, h] using hv.1
  | cons op rest ih =>
      intro hv
      apply ih
      cases op with
      | pushOwner =>
          exact ⟨Nat.le_refl _, hv⟩
      | popOwner =>
          cases h : s.owners with
          | nil => simpa [stepOwnerDelim, h] using hv
          | cons d tl =>
              rw [h] at hv
              simpa [stepOwnerDelim, h] using hv.2
      | pushDelim =>
          exact ownersBoundedBy_mono (Nat.le_succ s.delimLen) hv
      | popDelim =>
          simp only [stepOwnerDelim]
          split
          · rename_i hgt
            cases h : s.owners with
            | nil => simp [ownersBoundedBy, h]
            | cons d tl =>
                rw [h] at hv hgt
                simp only [ownerBaseline] at hgt
                simp only [h, ownersBoundedBy]
                refine ⟨?_, hv.2⟩
                omega
          · exact hv

/-! ### 4. `trial/recovery.rs` `recoveryTypeListAction` -/

inductive CallTrial where
  | match_ (closingRaw : Nat)
  | noMatch (closedListRaw : Option Nat)
  deriving DecidableEq, Repr

inductive RecoveryTypeListAction where
  | found (closer : Nat)
  | fallbackPoisonScan
  | none_
  deriving DecidableEq, Repr

def recoveryTypeListAction (trial : Option CallTrial) (allowPoison : Bool) :
    RecoveryTypeListAction :=
  match trial with
  | some (.match_ closingRaw) => .found closingRaw
  | some (.noMatch (some closer)) => .found closer
  | some (.noMatch none) => if allowPoison then .fallbackPoisonScan else .none_
  | none => .none_

/-- Theorem 4 (unbounded): Exact dispatch of `recoveryTypeListAction` over arbitrary `Nat` closers
    and `allowPoison`. -/
theorem recoveryTypeListAction_spec (trial : Option CallTrial) (allowPoison : Bool) :
    (∀ c, trial = some (.match_ c) → recoveryTypeListAction trial allowPoison = .found c) ∧
    (∀ c, trial = some (.noMatch (some c)) → recoveryTypeListAction trial allowPoison = .found c) ∧
    (trial = some (.noMatch none) →
      recoveryTypeListAction trial allowPoison =
        if allowPoison then .fallbackPoisonScan else .none_) ∧
    (trial = none → recoveryTypeListAction trial allowPoison = .none_) := by
  refine ⟨?_, ?_, ?_, ?_⟩
  · intro c h; subst h; rfl
  · intro c h; subst h; rfl
  · intro h; subst h; rfl
  · intro h; subst h; rfl

/-! ### 5. `classify_recovery_token_effect` (complete finite domain) -/

inductive RecoveryLexemeKind where
  | stringStart
  | stringEnd
  | interpolationStart
  | interpolationEnd
  | invalidStringEscape
  | leftParen
  | leftBracket
  | leftBrace
  | other
  deriving DecidableEq, Repr

inductive CloseDelimiter where
  | rightParen
  | rightBracket
  | rightBrace
  deriving DecidableEq, Repr

inductive RecoveryTokenEffect where
  | pushStringOwner
  | popStringOwner
  | pushInterpolationOwner
  | popInterpolationOwner
  | markStringPoison
  | pushDelimiter (closer : CloseDelimiter)
  | noOp
  deriving DecidableEq, Repr

def classifyRecoveryTokenEffect : RecoveryLexemeKind → RecoveryTokenEffect
  | .stringStart => .pushStringOwner
  | .stringEnd => .popStringOwner
  | .interpolationStart => .pushInterpolationOwner
  | .interpolationEnd => .popInterpolationOwner
  | .invalidStringEscape => .markStringPoison
  | .leftParen => .pushDelimiter .rightParen
  | .leftBracket => .pushDelimiter .rightBracket
  | .leftBrace => .pushDelimiter .rightBrace
  | .other => .noOp

/-- Theorem 5 (complete finite domain): Exact 7-way characterization of
    `classifyRecoveryTokenEffect` and opener-to-closer pairing. -/
theorem recoveryTokenEffect_spec (k : RecoveryLexemeKind) :
    (classifyRecoveryTokenEffect k = .pushStringOwner ↔ k = .stringStart) ∧
    (classifyRecoveryTokenEffect k = .popStringOwner ↔ k = .stringEnd) ∧
    (classifyRecoveryTokenEffect k = .pushInterpolationOwner ↔ k = .interpolationStart) ∧
    (classifyRecoveryTokenEffect k = .popInterpolationOwner ↔ k = .interpolationEnd) ∧
    (classifyRecoveryTokenEffect k = .markStringPoison ↔ k = .invalidStringEscape) ∧
    (classifyRecoveryTokenEffect k = .pushDelimiter .rightParen ↔ k = .leftParen) ∧
    (classifyRecoveryTokenEffect k = .pushDelimiter .rightBracket ↔ k = .leftBracket) ∧
    (classifyRecoveryTokenEffect k = .pushDelimiter .rightBrace ↔ k = .leftBrace) := by
  cases k <;> decide

/-! ### 6. `supertypeHeaderOwner`, `mayPairRecoveryGroup`, shields & soft comma (complete finite domain) -/

inductive HeaderOwner where
  | file
  | member
  | declaration
  deriving DecidableEq, Repr

inductive PairingSymbol where
  | leftParen
  | leftBracket
  | leftBrace
  | greater
  | comma
  | other
  deriving DecidableEq, Repr

def supertypeHeaderOwner (hasFileBoundary stopsAtMember : Bool) : HeaderOwner :=
  if hasFileBoundary then .file
  else if stopsAtMember then .member
  else .declaration

def mayPairRecoveryGroup (supertypeSuffix pairedEmpty hasFileAngle hasGreater : Bool)
    (sym : Option PairingSymbol) : Bool :=
  let suffixGroup := supertypeSuffix && pairedEmpty &&
    match sym with | some .leftParen | some .leftBracket => true | _ => false
  let typeParamGroup := hasFileAngle && hasGreater &&
    match sym with | some .leftParen | some .leftBracket | some .leftBrace => true | _ => false
  suffixGroup || typeParamGroup

def delimiterShieldFlags (supertypeSuffix provenGroups pairedNonEmpty : Bool)
    (sym : Option PairingSymbol) : Bool × Bool :=
  (sym == some .greater && pairedNonEmpty, (supertypeSuffix || provenGroups) && pairedNonEmpty)

def shouldAcceptSoftComma (unclosedAngle : Bool) (sym : Option PairingSymbol) : Bool :=
  !unclosedAngle || sym != some .comma

/-- Theorem 6 (complete finite domain): Exact precedence of `supertypeHeaderOwner`,
    brace-safety of `mayPairRecoveryGroup`, empty-stack clearing of shield flags, and
    `shouldAcceptSoftComma`. -/
theorem supertypeHeaderOwner_and_pairingGuards_spec
    (hasFileBoundary stopsAtMember supertypeSuffix provenGroups pairedEmpty
      hasFileAngle hasGreater unclosedAngle : Bool)
    (sym : Option PairingSymbol) :
    (hasFileBoundary = true → supertypeHeaderOwner hasFileBoundary stopsAtMember = .file) ∧
    (hasFileBoundary = false → stopsAtMember = true →
      supertypeHeaderOwner hasFileBoundary stopsAtMember = .member) ∧
    (sym = some .leftBrace → (hasFileAngle && hasGreater) = false →
      mayPairRecoveryGroup supertypeSuffix pairedEmpty hasFileAngle hasGreater sym = false) ∧
    (pairedEmpty = true →
      delimiterShieldFlags supertypeSuffix provenGroups (!pairedEmpty) sym = (false, false)) ∧
    (shouldAcceptSoftComma unclosedAngle sym = false ↔
      (unclosedAngle = true ∧ sym = some .comma)) := by
  cases hasFileBoundary <;> cases stopsAtMember <;> cases supertypeSuffix <;>
    cases provenGroups <;> cases pairedEmpty <;> cases hasFileAngle <;>
    cases hasGreater <;> cases unclosedAngle <;> cases sym with
  | none => decide
  | some s => cases s <;> decide

end F6DeclarationRecovery
