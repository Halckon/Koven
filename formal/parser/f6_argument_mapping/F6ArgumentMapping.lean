/-!
# F6 Slice 35: Type-Checking Argument Mapping & Parameter Mode Compatibility Kernel

Zero-Mathlib Lean 4 (`v4.14.0`) model mirroring
`crates/lang-frontend/src/type_checking/argument_mapping_kernel.rs`.
-/

namespace F6ArgumentMapping

inductive ArgModeTag where
  | own
  | borrow
  | inout
  deriving DecidableEq, Repr

inductive ParameterMode where
  | value
  | borrow
  | inout
  deriving DecidableEq, Repr

def requiresInoutPlaceCheck (argMode : Option ArgModeTag) (paramMode : ParameterMode) : Bool :=
  match argMode, paramMode with
  | some .inout, .inout => true
  | _, _ => false

def argumentModeMatches
    (argMode : Option ArgModeTag) (paramMode : ParameterMode) (isInoutPlace : Bool) : Bool :=
  match argMode, paramMode with
  | none, .value => true
  | none, .borrow => true
  | some .borrow, .borrow => true
  | some .inout, .inout => isInoutPlace
  | _, _ => false

structure StepState where
  nextPos : Nat
  sawNamed : Bool
  used : List Nat
  deriving DecidableEq, Repr

def skipUsed (paramCount : Nat) (used : List Nat) : Nat → Nat → Nat
  | 0, pos => pos
  | fuel + 1, pos =>
      if pos < paramCount && pos ∈ used then
        skipUsed paramCount used fuel (pos + 1)
      else
        pos

def stepArgument
    (paramCount : Nat) (st : StepState) (namedTarget : Option (Option Nat)) :
    Option (Nat × StepState) :=
  match namedTarget with
  | some none => none
  | some (some idx) =>
      if idx < paramCount && !(idx ∈ st.used) then
        some (idx, { st with sawNamed := true, used := idx :: st.used })
      else
        none
  | none =>
      if st.sawNamed then
        none
      else
        let pos := skipUsed paramCount st.used (paramCount - st.nextPos) st.nextPos
        if pos < paramCount then
          some (pos, { st with nextPos := pos + 1, used := pos :: st.used })
        else
          none

def mapArgsAux (paramCount : Nat) (st : StepState) :
    List (Option (Option Nat)) → Option (List Nat × StepState)
  | [] => some ([], st)
  | a :: rest =>
      match stepArgument paramCount st a with
      | none => none
      | some (idx, st') =>
          match mapArgsAux paramCount st' rest with
          | none => none
          | some (idxs, stEnd) => some (idx :: idxs, stEnd)

def mapArguments (paramCount : Nat) (args : List (Option (Option Nat))) : Option (List Nat) :=
  match mapArgsAux paramCount ⟨0, false, []⟩ args with
  | some (idxs, stEnd) =>
      if stEnd.used.length == paramCount then some idxs else none
  | none => none

theorem skipUsed_not_mem (paramCount : Nat) (used : List Nat) :
    ∀ fuel pos,
      let r := skipUsed paramCount used fuel pos
      r < paramCount → fuel ≥ paramCount - pos → r ∉ used
  | 0, pos => by
      dsimp only [skipUsed]
      intro hlt hfuel
      omega
  | fuel + 1, pos => by
      dsimp only [skipUsed]
      by_cases hcond : pos < paramCount ∧ pos ∈ used
      · simp [hcond]
        intro hlt hfuel
        exact skipUsed_not_mem paramCount used fuel (pos + 1) hlt (by omega)
      · have hbool : (pos < paramCount && decide (pos ∈ used)) = false := by
          cases h1 : decide (pos < paramCount) <;> cases h2 : decide (pos ∈ used) <;> simp_all
        simp [hbool]
        intro hlt _ hmem
        exact hcond ⟨hlt, hmem⟩

theorem stepArgument_invariants
    (paramCount : Nat) (st : StepState) (a : Option (Option Nat))
    (idx : Nat) (st' : StepState)
    (hstep : stepArgument paramCount st a = some (idx, st')) :
    idx < paramCount ∧ idx ∉ st.used ∧ st'.used = idx :: st.used := by
  cases a with
  | none =>
      simp only [stepArgument] at hstep
      by_cases hsn : st.sawNamed
      · simp [hsn] at hstep
      · simp only [hsn, Bool.false_eq_true, ↓reduceIte] at hstep
        by_cases hlt : skipUsed paramCount st.used (paramCount - st.nextPos) st.nextPos < paramCount
        · simp only [hlt, ↓reduceIte, Option.some.injEq, Prod.mk.injEq] at hstep
          rcases hstep with ⟨rfl, rfl⟩
          exact ⟨hlt, skipUsed_not_mem paramCount st.used (paramCount - st.nextPos) st.nextPos hlt (Nat.le_refl _), rfl⟩
        · simp [hlt] at hstep
  | some t =>
      cases t with
      | none => simp [stepArgument] at hstep
      | some k =>
          simp only [stepArgument] at hstep
          by_cases hcond : k < paramCount ∧ k ∉ st.used
          · have hbool : (decide (k < paramCount) && !decide (k ∈ st.used)) = true := by
              simp [hcond.1, hcond.2]
            simp only [hbool, ↓reduceIte, Option.some.injEq, Prod.mk.injEq] at hstep
            rcases hstep with ⟨rfl, rfl⟩
            exact ⟨hcond.1, hcond.2, rfl⟩
          · have hbool : (decide (k < paramCount) && !decide (k ∈ st.used)) = false := by
              cases h1 : decide (k < paramCount) <;> cases h2 : decide (k ∈ st.used) <;> simp_all
            simp [hbool] at hstep

theorem mapArgsAux_invariants
    (paramCount : Nat) :
    ∀ (args : List (Option (Option Nat))) (st : StepState) (idxs : List Nat) (stEnd : StepState),
      mapArgsAux paramCount st args = some (idxs, stEnd) →
      idxs.length = args.length ∧
      stEnd.used.length = st.used.length + args.length ∧
      (∀ x ∈ idxs, x < paramCount ∧ x ∉ st.used) ∧
      idxs.Nodup
  | [], st, idxs, stEnd, h => by
      simp only [mapArgsAux, Option.some.injEq, Prod.mk.injEq] at h
      rcases h with ⟨rfl, rfl⟩
      exact ⟨rfl, by simp, (fun _ hx => by cases hx), List.nodup_nil⟩
  | a :: rest, st, idxs, stEnd, h => by
      simp only [mapArgsAux] at h
      cases hs : stepArgument paramCount st a with
      | none => simp [hs] at h
      | some p =>
          rcases p with ⟨idx, st1⟩
          simp only [hs] at h
          cases hr : mapArgsAux paramCount st1 rest with
          | none => simp [hr] at h
          | some q =>
              rcases q with ⟨restIdxs, st2⟩
              simp only [hr, Option.some.injEq, Prod.mk.injEq] at h
              rcases h with ⟨rfl, rfl⟩
              have ⟨hidxLt, hidxNotMem, hst1Used⟩ :=
                stepArgument_invariants paramCount st a idx st1 hs
              have ⟨hlen, husedLen, hmem, hnodup⟩ :=
                mapArgsAux_invariants paramCount rest st1 restIdxs st2 hr
              refine ⟨by simp [hlen], ?_, ?_, ?_⟩
              · rw [husedLen, hst1Used]
                simp only [List.length_cons]
                omega
              · intro x hx
                simp only [List.mem_cons] at hx
                rcases hx with rfl | hxRest
                · exact ⟨hidxLt, hidxNotMem⟩
                · have ⟨hxLt, hxNotIn1⟩ := hmem x hxRest
                  rw [hst1Used] at hxNotIn1
                  exact ⟨hxLt, fun hIn => hxNotIn1 (List.mem_cons_of_mem idx hIn)⟩
              · refine List.nodup_cons.mpr ⟨?_, hnodup⟩
                intro hInRest
                have ⟨_, hNotIn1⟩ := hmem idx hInRest
                rw [hst1Used] at hNotIn1
                exact hNotIn1 (List.mem_cons_self idx st.used)

/-- Theorem 1 (`unbounded`): Any accepted argument mapping binds exactly `paramCount`
    in-range, pairwise-distinct parameter indices (a permutation of `0..paramCount`). -/
theorem mapArguments_sound_bijection_and_count
    (paramCount : Nat) (args : List (Option (Option Nat))) (idxs : List Nat)
    (h : mapArguments paramCount args = some idxs) :
    idxs.length = paramCount ∧ (∀ x ∈ idxs, x < paramCount) ∧ idxs.Nodup := by
  unfold mapArguments at h
  cases hm : mapArgsAux paramCount ⟨0, false, []⟩ args with
  | none => simp [hm] at h
  | some p =>
      rcases p with ⟨res, stEnd⟩
      simp only [hm] at h
      by_cases hlen : stEnd.used.length = paramCount
      · simp only [hlen, beq_self_eq_true, ↓reduceIte, Option.some.injEq] at h
        subst h
        have ⟨h1, h2, h3, h4⟩ := mapArgsAux_invariants paramCount args ⟨0, false, []⟩ res stEnd hm
        simp only [List.length_nil, Nat.zero_add] at h2
        exact ⟨by omega, fun x hx => (h3 x hx).1, h4⟩
      · have hbf : (stEnd.used.length == paramCount) = false := beq_false_of_ne hlen
        simp [hbf] at h

/-- Theorem 2 (`unbounded`): Whenever `args.length ≠ paramCount`, `mapArguments` returns `none`. -/
theorem mapArguments_rejects_arity_mismatch
    (paramCount : Nat) (args : List (Option (Option Nat)))
    (hne : args.length ≠ paramCount) :
    mapArguments paramCount args = none := by
  unfold mapArguments
  cases hm : mapArgsAux paramCount ⟨0, false, []⟩ args with
  | none => rfl
  | some p =>
      rcases p with ⟨res, stEnd⟩
      have ⟨_, husedLen, _, _⟩ := mapArgsAux_invariants paramCount args ⟨0, false, []⟩ res stEnd hm
      simp only [List.length_nil, Nat.zero_add] at husedLen
      have hbf : (stEnd.used.length == paramCount) = false := by
        apply beq_false_of_ne
        omega
      simp [hbf]

/-- Theorem 3 (`unbounded`): Once a named argument has been seen (`sawNamed = true`),
    any subsequent positional argument (`none`) is rejected. -/
theorem stepArgument_rejects_positional_after_named
    (paramCount : Nat) (st : StepState) (hsaw : st.sawNamed = true) :
    stepArgument paramCount st none = none := by
  simp [stepArgument, hsaw]

theorem skipUsed_eq_pos_of_not_mem (paramCount : Nat) (used : List Nat) (pos : Nat)
    (hnot : pos ∉ used) : ∀ fuel, skipUsed paramCount used fuel pos = pos
  | 0 => rfl
  | fuel + 1 => by
      simp [skipUsed, hnot]

theorem mapArgsAux_positional_range (paramCount : Nat) :
    ∀ (k pos : Nat) (used : List Nat),
      pos + k = paramCount →
      (∀ x ∈ used, x < pos) →
      mapArgsAux paramCount ⟨pos, false, used⟩ (List.replicate k none) =
        some (List.range' pos k, ⟨paramCount, false, (List.range' pos k).reverse ++ used⟩)
  | 0, pos, used, hsum, _ => by
      have : pos = paramCount := by omega
      subst this
      simp [mapArgsAux, List.replicate, List.range']
  | k + 1, pos, used, hsum, hbound => by
      have hlt : pos < paramCount := by omega
      have hnot : pos ∉ used := fun hmem => Nat.lt_irrefl pos (hbound pos hmem)
      have hskip : skipUsed paramCount used (paramCount - pos) pos = pos :=
        skipUsed_eq_pos_of_not_mem paramCount used pos hnot (paramCount - pos)
      have hstep : stepArgument paramCount ⟨pos, false, used⟩ none =
          some (pos, ⟨pos + 1, false, pos :: used⟩) := by
        simp [stepArgument, hskip, hlt]
      have hbound' : ∀ x ∈ pos :: used, x < pos + 1 := by
        intro x hx
        simp only [List.mem_cons] at hx
        rcases hx with rfl | hx'
        · omega
        · have := hbound x hx'; omega
      have hrec := mapArgsAux_positional_range paramCount k (pos + 1) (pos :: used) (by omega) hbound'
      simp only [List.replicate_succ, mapArgsAux, hstep, hrec, List.range'_succ,
        List.reverse_cons, List.append_assoc, List.singleton_append]

/-- Theorem 4 (`unbounded`): A purely positional call with exact arity `n` always succeeds
    and maps argument `i` to parameter `i` (`List.range n`). -/
theorem mapArguments_positional_identity (n : Nat) :
    mapArguments n (List.replicate n none) = some (List.range n) := by
  unfold mapArguments
  have h := mapArgsAux_positional_range n n 0 [] (by omega) (by intro x hx; cases hx)
  rw [h]
  simp [List.range_eq_range']

/-- Theorem 5 (`complete finite domain`): Exact parameter mode compatibility truth table;
    explicit `own` argument markers never match any parameter mode. -/
theorem argumentModeMatches_exact_spec
    (argMode : Option ArgModeTag) (paramMode : ParameterMode) (isInoutPlace : Bool) :
    (argumentModeMatches argMode paramMode isInoutPlace = true ↔
      (argMode = none ∧ (paramMode = .value ∨ paramMode = .borrow)) ∨
      (argMode = some .borrow ∧ paramMode = .borrow) ∨
      (argMode = some .inout ∧ paramMode = .inout ∧ isInoutPlace = true)) ∧
    (argMode = some .own → argumentModeMatches argMode paramMode isInoutPlace = false) := by
  cases argMode with
  | none => cases paramMode <;> cases isInoutPlace <;> decide
  | some m => cases m <;> cases paramMode <;> cases isInoutPlace <;> decide

/-- Theorem 6 (`complete finite domain`): Short-circuit soundness — whenever
    `requiresInoutPlaceCheck` is false, `argumentModeMatches` is independent of `isInoutPlace`. -/
theorem requiresInoutPlaceCheck_sound_shortcircuit
    (argMode : Option ArgModeTag) (paramMode : ParameterMode) :
    requiresInoutPlaceCheck argMode paramMode = false →
    argumentModeMatches argMode paramMode true = argumentModeMatches argMode paramMode false := by
  cases argMode with
  | none => cases paramMode <;> decide
  | some m => cases m <;> cases paramMode <;> decide

end F6ArgumentMapping
