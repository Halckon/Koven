namespace F6CliSubcommandDispatch

inductive CmdTok where
  | help | helpLong | helpShort
  | sourceSet | doc | fmt | check | build | run | test
  | other
  deriving DecidableEq, Repr

inductive SubcommandRoute where
  | help
  | sourceSet | doc | fmt | check | build | run | test
  | unknown | missing
  deriving DecidableEq, Repr

def dispatch (tok : Option CmdTok) : SubcommandRoute :=
  match tok with
  | none => .missing
  | some .help | some .helpLong | some .helpShort => .help
  | some .sourceSet => .sourceSet
  | some .doc => .doc
  | some .fmt => .fmt
  | some .check => .check
  | some .build => .build
  | some .test => .test
  | some .run => .run
  | some .other => .unknown

theorem dispatch_none_missing :
    dispatch none = .missing := by
  rfl

theorem dispatch_help_spellings :
    dispatch (some .help) = .help ∧
    dispatch (some .helpLong) = .help ∧
    dispatch (some .helpShort) = .help := by
  decide

theorem dispatch_core_routes :
    dispatch (some .test) = .test ∧
    dispatch (some .build) = .build ∧
    dispatch (some .run) = .run ∧
    dispatch (some .check) = .check ∧
    dispatch (some .fmt) = .fmt := by
  decide

theorem dispatch_other_always_unknown :
    dispatch (some .other) = .unknown := by
  rfl

end F6CliSubcommandDispatch
