namespace F6CliSubcommandDispatch

inductive CmdTok where
  | help | helpLong | helpShort
  | expObj | expSplit
  | sourceSet | doc | fmt | check | build | run
  | other
  deriving DecidableEq, Repr

inductive SubcommandRoute where
  | help | expObj | expSplit
  | sourceSet | doc | fmt | check | build | run
  | unknown | missing
  deriving DecidableEq, Repr

def dispatch (tok : Option CmdTok) (allowExp : Bool) : SubcommandRoute :=
  match tok with
  | none => .missing
  | some .help | some .helpLong | some .helpShort => .help
  | some .expObj => if allowExp then .expObj else .unknown
  | some .expSplit => if allowExp then .expSplit else .unknown
  | some .sourceSet => .sourceSet
  | some .doc => .doc
  | some .fmt => .fmt
  | some .check => .check
  | some .build => .build
  | some .run => .run
  | some .other => .unknown

theorem dispatch_none_missing (allowExp : Bool) :
    dispatch none allowExp = .missing := by
  rfl

theorem dispatch_help_spellings (allowExp : Bool) :
    dispatch (some .help) allowExp = .help ∧
    dispatch (some .helpLong) allowExp = .help ∧
    dispatch (some .helpShort) allowExp = .help := by
  cases allowExp <;> decide

theorem dispatch_experimental_gated :
    dispatch (some .expObj) false = .unknown ∧
    dispatch (some .expSplit) false = .unknown := by
  decide

theorem dispatch_experimental_enabled :
    dispatch (some .expObj) true = .expObj ∧
    dispatch (some .expSplit) true = .expSplit := by
  decide

theorem dispatch_core_independent_of_feature (allowExp : Bool) :
    dispatch (some .build) allowExp = .build ∧
    dispatch (some .run) allowExp = .run ∧
    dispatch (some .check) allowExp = .check ∧
    dispatch (some .fmt) allowExp = .fmt := by
  cases allowExp <;> decide

theorem dispatch_other_always_unknown (allowExp : Bool) :
    dispatch (some .other) allowExp = .unknown := by
  cases allowExp <;> rfl

end F6CliSubcommandDispatch
