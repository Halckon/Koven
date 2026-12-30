//! SPEC-0349 Guide 02 内建环境：宿主授权来源提供 `Result`/`Ok`/`Err`，以及无实参
//! `is Ok`/`is Err` 从 subject 推断 root 实参。

use lang_frontend::{
    diagnostic::Diagnostic,
    lexer::lex,
    name_resolution::{
        CompilationUnitNames, NameEnvironment, Namespace, SourceUnitInput, UnitReferenceTarget,
        index_compilation_unit, resolve_compilation_unit_names,
    },
    parser::{ParsedFile, parse_file},
    source::{SourceId, SourceMap},
    type_checking::{
        TypeEnvironment, UnitTypeKind, UnitTypeRefId, check_compilation_unit_types,
        standard_environments,
    },
};

/// 与 `crates/lang-std/koven/core/result.ko` 相同的声明形状；frontend 不依赖 lang-std 路径。
const RESULT_SOURCE: &str =
    "package koven.core\nenum class Result<T, E> {\n    Ok(success: T),\n    Err(error: E)\n}\n";

struct Fixture {
    sources: SourceMap,
    files: Vec<(String, SourceId, ParsedFile)>,
    names: NameEnvironment,
    types: TypeEnvironment,
    builtin: SourceId,
}

impl Fixture {
    /// 用户源按给定逻辑路径登记，随后追加并（可选）授权内建来源。
    fn with_authority(users: &[(&str, &str)], authorize: bool) -> Self {
        let mut sources = SourceMap::new();
        let mut files = Vec::new();
        for (path, text) in users {
            let id = sources
                .add_source(*path, *text)
                .expect("unique user source");
            files.push(((*path).to_owned(), id, parse(&sources, id)));
        }
        let builtin = sources
            .add_source("koven-std/koven/core/result.ko", RESULT_SOURCE)
            .expect("unique builtin source");
        files.push((
            "koven/core/result.ko".to_owned(),
            builtin,
            parse(&sources, builtin),
        ));
        let (mut names, types) = standard_environments();
        if authorize {
            names
                .authorize_builtin_source(&sources, builtin)
                .expect("builtin source belongs to the map");
        }
        Self {
            sources,
            files,
            names,
            types,
            builtin,
        }
    }

    fn new(users: &[(&str, &str)]) -> Self {
        Self::with_authority(users, true)
    }

    fn inputs(&self) -> Vec<SourceUnitInput<'_>> {
        self.files
            .iter()
            .map(|(path, id, parsed)| {
                let root = if *id == self.builtin {
                    "koven-std"
                } else {
                    "user"
                };
                SourceUnitInput::new(root, path, *id, parsed)
            })
            .collect()
    }

    fn resolve(&self) -> CompilationUnitNames {
        let inputs = self.inputs();
        let index = index_compilation_unit(&self.sources, &inputs).expect("valid unit input");
        resolve_compilation_unit_names(&self.sources, &inputs, &index, &self.names)
            .expect("unit names resolve internally")
    }

    fn type_diagnostics(&self) -> Vec<String> {
        let names = self.resolve();
        assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
        let names = names.validate().expect("validated names");
        let inputs = self.inputs();
        let typed = check_compilation_unit_types(&self.sources, &inputs, &names, &self.types)
            .expect("unit types check internally");
        codes(typed.diagnostics())
    }

    fn ownership(&self) -> lang_frontend::ownership_checking::CompilationUnitOwnership {
        use lang_frontend::ownership_checking::check_compilation_unit_ownership;

        let names = self.resolve().validate().unwrap();
        let inputs = self.inputs();
        let typed = check_compilation_unit_types(&self.sources, &inputs, &names, &self.types)
            .unwrap()
            .validate()
            .unwrap();
        let owned =
            check_compilation_unit_ownership(&self.sources, &inputs, &names, &self.types, &typed)
                .unwrap();
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        owned
    }

    fn reference(
        &self,
        names: &CompilationUnitNames,
        text: &str,
        namespace: Namespace,
    ) -> UnitReferenceTarget {
        names
            .references()
            .iter()
            .find(|reference| {
                reference.namespace() == Some(namespace)
                    && self.sources.slice(reference.span()) == Ok(text)
                    && reference.span().source_id() != self.builtin
            })
            .unwrap_or_else(|| panic!("reference {text} in {namespace:?}"))
            .target()
            .clone()
    }
}

fn parse(sources: &SourceMap, id: SourceId) -> ParsedFile {
    let lexed = lex(sources, id).expect("lexing succeeds internally");
    let parsed = parse_file(sources, &lexed).expect("parsing succeeds internally");
    assert!(
        parsed.diagnostics().is_empty(),
        "{:?}",
        parsed.diagnostics()
    );
    parsed
}

fn codes(diagnostics: &[Diagnostic]) -> Vec<String> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code().to_string())
        .collect()
}

#[test]
fn authorized_source_binds_result_ok_and_err_without_import() {
    let fixture = Fixture::new(&[(
        "app/Main.ko",
        "package app\nfun f(): Result<Int, String> = Ok(1)\nfun g(): Result<Int, String> = Err(\"bad\")\n",
    )]);
    let names = fixture.resolve();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    let declaration = names
        .builtin_result_declaration()
        .expect("published builtin Result");
    let builtin = &names.index().declarations()[declaration.index()];
    assert_eq!(builtin.name(), "Result");
    assert_eq!(builtin.name_span().source_id(), fixture.builtin);
    assert_eq!(
        fixture.reference(&names, "Result", Namespace::Type),
        UnitReferenceTarget::Declaration(declaration)
    );
    for case in ["Ok", "Err"] {
        let UnitReferenceTarget::Symbol(symbol) = fixture.reference(&names, case, Namespace::Value)
        else {
            panic!("{case} value is a builtin case symbol");
        };
        assert_eq!(symbol.source_unit(), builtin.source_unit());
    }
    let validated = names.validate().expect("validated names");
    assert_eq!(validated.builtin_result_declaration(), Some(declaration));
    assert!(fixture.type_diagnostics().is_empty());
}

#[test]
fn qualified_result_case_path_uses_the_builtin_root() {
    let fixture = Fixture::new(&[(
        "Main.ko",
        "fun f(): Result<Int, Int> = Result.Ok(1)\nfun g(): Result<Int, Int> = Result.Err(2)\n",
    )]);
    let names = fixture.resolve();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    assert!(matches!(
        fixture.reference(&names, "Result", Namespace::Type),
        UnitReferenceTarget::Declaration(_)
    ));
    assert!(fixture.type_diagnostics().is_empty());
}

#[test]
fn locals_and_type_parameters_shadow_builtin_names_silently() {
    let fixture = Fixture::new(&[(
        "Main.ko",
        "fun local(): Int { val Ok = 5\nreturn Ok }\nfun <Result> keep(own value: Result): Result = value\n",
    )]);
    let names = fixture.resolve();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
    assert!(matches!(
        fixture.reference(&names, "Ok", Namespace::Value),
        UnitReferenceTarget::Symbol(symbol) if symbol.source_unit() != names
            .index()
            .declarations()[names.builtin_result_declaration().unwrap().index()]
            .source_unit()
    ));
    assert!(fixture.type_diagnostics().is_empty());
}

#[test]
fn user_top_level_builtin_names_conflict_in_any_package() {
    for (path, text, name) in [
        (
            "app/File.ko",
            "package app\nenum class Result<T, E> { A(t: T), B(e: E) }\n",
            "Result",
        ),
        (
            "other/deep/File.ko",
            "package other.deep\nfun Ok(): Unit {}\n",
            "Ok",
        ),
        ("File.ko", "val Err = 1\n", "Err"),
        ("app/File.ko", "package app\nclass Ok\n", "Ok"),
    ] {
        let fixture = Fixture::new(&[(path, text)]);
        let names = fixture.resolve();
        assert_eq!(codes(names.diagnostics()), ["L0150"], "{text}");
        let diagnostic = &names.diagnostics()[0];
        assert_eq!(fixture.sources.slice(diagnostic.primary_span()), Ok(name));
        assert_eq!(
            diagnostic.message(),
            format!("top-level declaration `{name}` conflicts with the built-in environment name")
        );
        assert_eq!(diagnostic.details().len(), 1, "{text}");
    }
    // 值命名空间的 `Result` 不占用内建类型名，enum case 也不是顶层声明。
    let fixture = Fixture::new(&[(
        "Main.ko",
        "fun Result(): Int = 1\nenum class Res { Ok(v: Int), Err(code: Int) }\n",
    )]);
    let names = fixture.resolve();
    assert!(names.diagnostics().is_empty(), "{:?}", names.diagnostics());
}

#[test]
fn without_host_authority_builtin_names_stay_unresolved() {
    let fixture = Fixture::with_authority(&[("Main.ko", "fun f(): Unit { Ok(1) }\n")], false);
    let names = fixture.resolve();
    assert_eq!(codes(names.diagnostics()), ["L0080"]);
    assert_eq!(names.builtin_result_declaration(), None);
    // 用户声明 `package koven.core` 不取得内建身份：只有宿主授权的 SourceId 生效。
    let fixture = Fixture::with_authority(
        &[(
            "koven/core/Forged.ko",
            "package koven.core\nfun forged(): Unit { Err(1) }\n",
        )],
        false,
    );
    assert_eq!(codes(fixture.resolve().diagnostics()), ["L0080"]);
}

#[test]
fn bare_case_type_tests_infer_root_arguments_from_the_subject() {
    let fixture = Fixture::new(&[(
        "Main.ko",
        "fun score(result: Result<Int, String>): Int = when (result) {\n    is Ok -> result.success\n    is Err -> 0\n}\n\
         fun failed(result: Result<Int, String>?): Boolean = result is Err\n\
         fun flag(result: Result<Int, String>): Int { if (result is Ok) { return result.success }\nreturn 0 }\n\
         fun explicit(result: Result<Int, String>): Int = when (result) {\n    is Ok<Int, String> -> 1\n    is Err<Int, String> -> 0\n}\n",
    )]);
    assert!(fixture.type_diagnostics().is_empty());

    let names = fixture.resolve().validate().expect("validated names");
    let inputs = fixture.inputs();
    let typed = check_compilation_unit_types(&fixture.sources, &inputs, &names, &fixture.types)
        .expect("unit types check internally");
    let user = names
        .names()
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() != fixture.builtin)
        .expect("user unit")
        .id();
    let parsed = &fixture.files[0].2;
    let mut inferred = 0;
    for (id, node) in parsed.ast().type_refs().iter() {
        let text = fixture.sources.slice(node.span()).expect("type ref text");
        if text != "Ok" && text != "Err" {
            continue;
        }
        let ty = typed
            .type_ref_type(UnitTypeRefId::new(user, id))
            .expect("type-test target is typed");
        let Some(UnitTypeKind::EnumCase { root, .. }) = typed.types().get(ty) else {
            panic!("{text} is a case type");
        };
        let Some(UnitTypeKind::Nominal { arguments, .. }) = typed.types().get(*root) else {
            panic!("{text} root is nominal");
        };
        assert!(
            arguments.iter().all(|argument| !matches!(
                typed.types().get(*argument),
                Some(UnitTypeKind::TypeParameter(_))
            )),
            "{text} uses the subject's arguments, not the enum's own parameters"
        );
        inferred += 1;
    }
    assert_eq!(inferred, 4);
}

#[test]
fn bare_case_type_test_without_an_enum_subject_is_an_arity_error() {
    let fixture = Fixture::new(&[("Main.ko", "fun probe(value: Int): Boolean = value is Ok\n")]);
    let diagnostics = fixture.type_diagnostics();
    assert!(!diagnostics.is_empty());
    assert!(
        diagnostics.iter().all(|code| code != "L0080"),
        "{diagnostics:?}"
    );
}

#[test]
fn discarding_result_is_diagnosed_at_the_discarded_value() {
    for (body, discarded) in [
        ("make(); 1", vec!["make()"]),
        ("make()", vec!["make()"]),
        ("(make())", vec!["make()"]),
        ("if (flag) { make() }", vec!["make()"]),
        (
            "if (flag) { make() } else { make() }",
            vec!["make()", "make()"],
        ),
        ("when (flag) { true -> make() }", vec!["make()"]),
        (
            "val callback: () -> Unit = { make(); 1; return }",
            vec!["make()"],
        ),
        ("val callback: () -> Unit = { make() }", vec!["make()"]),
        (
            "val callback: () -> Unit = { Ok<Int, String>(1) }",
            vec!["Ok<Int, String>(1)"],
        ),
        (
            "val absent: Nothing? = null; val callback: () -> Unit = { absent ?: make() }",
            vec!["make()"],
        ),
        (
            "val callback: () -> Unit = { if (flag) make() else make() }",
            vec!["make()", "make()"],
        ),
        (
            "val callback: () -> Unit = { when (flag) { true -> make(); false -> make() } }",
            vec!["make()", "make()"],
        ),
    ] {
        let text = format!(
            "package app\nfun make(): Result<Int, String> = Ok(1)\nfun test(flag: Boolean) {{ {body} }}\n"
        );
        let fixture = Fixture::new(&[("app/Main.ko", &text)]);
        let names = fixture.resolve().validate().unwrap();
        let types = check_compilation_unit_types(
            &fixture.sources,
            &fixture.inputs(),
            &names,
            &fixture.types,
        )
        .unwrap();
        assert_eq!(
            codes(types.diagnostics()),
            vec!["L0171"; discarded.len()],
            "{body}: {:?}",
            types.diagnostics(),
        );
        for (diagnostic, value) in types.diagnostics().iter().zip(&discarded) {
            assert_eq!(fixture.sources.slice(diagnostic.primary_span()), Ok(*value));
            let [lang_frontend::diagnostic::DiagnosticDetail::Help(help)] = diagnostic.details()
            else {
                panic!("expected a recovery hint for {body}");
            };
            for option in ["?", "when", "val"] {
                assert!(help.as_str().contains(option), "{help:?}");
            }
        }
    }
}

#[test]
fn result_consumers_and_unrelated_expression_statements_keep_their_types() {
    let fixture = Fixture::new(&[(
        "app/Main.ko",
        r#"package app
fun make(): Result<Int, String> = Ok(1)
fun pass(): Result<Int, String> { return make() }
fun accept(value: Result<Int, String>) {}
fun test() {
    val intentionallyIgnored = make()
    accept(make())
    accept(if (true) make() else make())
    when (make()) {
        is Ok -> 1
        is Err -> 2
    }
    val inferred = { make() }
    val explicit: () -> Result<Int, String> = { make() }
    42
}
"#,
    )]);
    assert_eq!(fixture.type_diagnostics(), Vec::<String>::new());
}

#[test]
fn overload_trials_keep_only_result_discards_shared_by_every_failure() {
    for (first_parameter, return_type, expected_codes) in [
        ("Int", "Unit", vec!["L0171"]),
        ("Result<Int, String>", "Unit", vec!["L0171"]),
        ("Int", "Result<Int, String>", vec![]),
    ] {
        let text = format!(
            r#"package app
fun make(): Result<Int, String> = Ok(1)
fun accept(callback: ({first_parameter}) -> Unit) {{}}
fun accept(callback: (String) -> {return_type}) {{}}
fun use() {{ accept {{ input -> input; make() }} }}
"#
        );
        let fixture = Fixture::new(&[("app/Main.ko", &text)]);
        assert_eq!(fixture.type_diagnostics(), expected_codes, "{text}");
    }
}

#[test]
fn result_propagation_preserves_pending_writes_on_the_err_exit() {
    let dirty = r#"items = listOf("${listOf<Unbound>()}")"#;
    let cases = [
        format!(
            "fun update(inout items: List<String>, incoming: Result<Int, Int>): Result<Int, Int> {{
                {dirty}
                val n = incoming?
                items = listOf<String>()
                return Ok(n)
            }}
            fun caller(): Int {{
                var items = listOf<String>()
                val result = update(&items, Err(19))
                return items.size
            }}"
        ),
        format!(
            "fun caller(incoming: Result<Int, Int>): Int {{
                var items = listOf<String>()
                val update: () -> Result<Int, Int> = {{
                    {dirty}
                    val n = incoming?
                    items = listOf<String>()
                    Ok(n)
                }}
                val result = update()
                return items.size
            }}"
        ),
    ];
    for text in &cases {
        let mut fixture = Fixture::new(&[("Main.ko", text)]);
        fixture
            .names
            .declare_type("Unbound")
            .expect("external type");
        let names = fixture.resolve().validate().expect("valid names");
        let inputs = fixture.inputs();
        let typed = check_compilation_unit_types(&fixture.sources, &inputs, &names, &fixture.types)
            .expect("unit types check internally");
        let Err(lang_frontend::type_checking::FinalTypeAdmissionError::Diagnostics(diagnostics)) =
            lang_frontend::type_checking::complete_compilation_unit_types(
                &fixture.sources,
                &inputs,
                &names,
                &fixture.types,
                &typed,
            )
        else {
            panic!("pending write must reach the caller: {text}");
        };
        let diagnostics = diagnostics
            .iter()
            .map(|diagnostic| {
                (
                    diagnostic.code().to_string(),
                    fixture.sources.slice(diagnostic.primary_span()).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            diagnostics,
            [
                ("L0165".to_owned(), "Unbound"),
                ("L0165".to_owned(), "items"),
            ],
            "only the Ok path overwrites the pending write: {text}"
        );
    }
}

#[test]
fn propagated_string_loan_ends_before_its_drop_on_later_argument_failure() {
    use lang_frontend::ownership_checking::{
        LoanKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
    };

    let text = r#"fun join(a: String, b: String): String = a + b
fun pair(own x: Result<String, String>, own y: Result<String, String>): Result<String, String> {
    return Ok(join(x?, y?))
}"#;
    let fixture = Fixture::new(&[("pair.ko", text)]);
    let owned = fixture.ownership();
    let argument = |text| {
        owned
            .loans()
            .iter()
            .find(|loan| fixture.sources.slice(loan.begin_span()) == Ok(text))
            .unwrap()
    };
    let first = argument("x?");
    let second = argument("y?");
    assert_eq!(first.kind(), LoanKind::Shared);
    assert_eq!(first.target(), &UnitLoanTarget::Temporary(first.argument()));
    let failure = UnitDropPoint::ControlTransfer(second.argument());
    let ends = owned
        .direct_call_loan_ends()
        .iter()
        .filter(|end| end.point() == failure)
        .collect::<Vec<_>>();
    let [end] = ends.as_slice() else {
        panic!("expected one completed argument loan: {ends:?}")
    };
    assert_eq!(end.loan(), first);
    assert_eq!(end.preceding_drops(), 0);
    for point in [failure, UnitDropPoint::CallReturn(first.call())] {
        assert_eq!(
            owned
                .drops()
                .iter()
                .filter(|drop| {
                    drop.point() == point
                        && drop.target() == UnitDropTarget::Temporary(first.argument())
                })
                .count(),
            1,
            "{point:?}"
        );
    }
}

#[test]
fn later_propagation_ends_the_grouped_constant_loan_before_its_inner_owner() {
    use lang_frontend::ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitLoanTarget, check_compilation_unit_constant_ownership,
    };

    let text = r#"const val LEFT: String = "("
fun join(a: String, b: String): String = a + b
fun wrap(own next: Result<String, String>): Result<String, String> {
    return Ok(join(((LEFT)), next?))
}"#;
    let fixture = Fixture::new(&[("wrap.ko", text)]);
    let names = fixture.resolve().validate().unwrap();
    let inputs = fixture.inputs();
    let types = &fixture.types;
    let typed = check_compilation_unit_types(&fixture.sources, &inputs, &names, types)
        .unwrap()
        .validate_constants()
        .unwrap();
    let checked =
        check_compilation_unit_constant_ownership(&fixture.sources, &inputs, &names, types, &typed)
            .unwrap()
            .validate()
            .unwrap();
    let [constant] = checked.materializations() else {
        panic!("the grouped constant must materialize exactly once");
    };
    let owner = constant.descriptor().expression();
    let owned = checked.ownership();
    let mut ends = owned.direct_call_loan_ends().iter().filter(|end| {
        matches!(end.point(), UnitDropPoint::ControlTransfer(_))
            && end.loan().target() == &UnitLoanTarget::Temporary(owner)
    });
    let end = ends.next().expect("end the constant loan on the Err edge");
    assert!(ends.next().is_none());
    assert_eq!(
        fixture.sources.slice(end.loan().begin_span()),
        Ok("((LEFT))")
    );
    assert_ne!(end.loan().argument(), owner);
    assert_eq!(end.preceding_drops(), 0);
    assert!(owned.drops().iter().any(|drop| {
        drop.point() == end.point() && drop.target() == UnitDropTarget::Temporary(owner)
    }));
}

#[test]
fn method_propagation_retires_only_completed_loans_before_their_owners() {
    let text = r#"class Joiner { fun join(a: String, b: String): String = a + b }
fun pair(own x: Result<String, String>, own y: Result<String, String>): Result<String, String> {
    val j = Joiner()
    return Ok(j.join(b = x?, a = y?))
}"#;
    assert_method_propagation_cleanup(text, false);
    let temporary = text
        .replace("val j = Joiner()", "")
        .replace("j.join", "Joiner().join");
    assert_method_propagation_cleanup(&temporary, true);
}

fn assert_method_propagation_cleanup(text: &str, temporary: bool) {
    use lang_frontend::ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitReceiverOwnershipTarget,
    };

    let fixture = Fixture::new(&[("pair.ko", text)]);
    let owned = fixture.ownership();
    let [receiver] = owned.receiver_facts() else {
        panic!("one instance call")
    };
    let owner = match receiver.target() {
        UnitReceiverOwnershipTarget::Place(place) if !temporary => {
            UnitDropTarget::Named(place.root())
        }
        UnitReceiverOwnershipTarget::Temporary(origin) if temporary => {
            UnitDropTarget::Temporary(*origin)
        }
        other => panic!("unexpected receiver target: {other:?}"),
    };
    let args: Vec<_> = owned
        .loans()
        .iter()
        .filter(|l| l.call() == receiver.call())
        .collect();
    let [first, second] = args.as_slice() else {
        panic!("two argument loans: {args:?}")
    };
    assert_eq!(fixture.sources.slice(first.begin_span()), Ok("x?"));
    assert_eq!(fixture.sources.slice(second.begin_span()), Ok("y?"));
    assert!(
        owned.direct_call_loan_ends().is_empty(),
        "method exits are separate"
    );
    let exits = owned.receiver_call_prefix_ends();
    assert_eq!(exits.len(), 2, "{exits:?}");
    for (position, (exit, current)) in exits.iter().zip(&args).enumerate() {
        assert_eq!(
            exit.point(),
            UnitDropPoint::ControlTransfer(current.argument())
        );
        assert_eq!(exit.receiver(), receiver);
        assert_eq!(exit.preceding_drops(), 0);
        assert_eq!(exit.preceding_call_loan_ends(), position);
        let drops: Vec<_> = owned
            .drops()
            .iter()
            .filter(|d| d.point() == exit.point())
            .map(|d| d.target())
            .collect();
        if position == 0 {
            assert!(exit.propagation_arguments().is_empty());
            assert!(
                matches!(drops.as_slice(), [first, UnitDropTarget::Named(_)] if *first == owner)
            );
        } else {
            assert_eq!(exit.propagation_arguments(), std::slice::from_ref(*first));
            assert_eq!(drops, [UnitDropTarget::Temporary(first.argument()), owner]);
        }
    }
    let [normal] = owned.receiver_call_return_ends() else {
        panic!("one receiver end after dispatch")
    };
    assert_eq!(normal.receiver(), receiver);
    let drops: Vec<_> = owned
        .drops()
        .iter()
        .filter(|d| d.point() == normal.point())
        .map(|d| d.target())
        .collect();
    assert_eq!(
        drops,
        [
            UnitDropTarget::Temporary(second.argument()),
            UnitDropTarget::Temporary(first.argument()),
            owner,
        ]
    );
}

#[test]
fn method_propagation_separates_nested_calls_borrowing_the_same_receiver() {
    let text = r#"class Joiner { fun join(a: String, b: String): String = a + b }
fun pair(own y: Result<String, String>): Result<String, String> {
    val j = Joiner()
    return Ok(j.join("outer", j.join("inner", y?)))
}"#;
    let fixture = Fixture::new(&[("pair.ko", text)]);
    let owned = fixture.ownership();
    let [inner, outer] = owned.receiver_call_prefix_ends() else {
        panic!("both calls are abandoned by the same exit")
    };
    assert_eq!(inner.point(), outer.point());
    assert_eq!(inner.receiver().target(), outer.receiver().target());
    assert_ne!(inner.receiver().call(), outer.receiver().call());
    for (exit, text) in [(inner, r#""inner""#), (outer, r#""outer""#)] {
        let [loan] = exit.propagation_arguments() else {
            panic!("only the completed argument of this call may retire")
        };
        assert_eq!(loan.call(), exit.receiver().call());
        assert_eq!(fixture.sources.slice(loan.begin_span()), Ok(text));
    }
}

#[test]
fn method_propagation_observes_only_the_pending_temporary_receivers() {
    let text = r#"class Joiner { fun join(a: String, b: String): String = a + b }
fun pair(own y: Result<String, String>): Result<String, String> {
    val prior = Joiner().join("done", "before")
    return Ok(Joiner().join("outer", Joiner().join("inner", y?)))
}"#;
    let fixture = Fixture::new(&[("pair.ko", text)]);
    let owned = fixture.ownership();
    assert_eq!(owned.receiver_facts().len(), 3);
    let [inner, outer] = owned.receiver_call_prefix_ends() else {
        panic!("only two receivers are pending on the error edge")
    };
    assert_ne!(inner.receiver().target(), outer.receiver().target());
    assert_eq!(inner.point(), outer.point());
    assert_eq!(inner.preceding_receiver_loan_ends(), 0);
    assert_eq!(outer.preceding_receiver_loan_ends(), 1);
    let [first, last] = owned.receiver_call_return_ends() else {
        panic!("a completed sibling without propagation must stay outside this projection")
    };
    assert_eq!(first.receiver(), inner.receiver());
    assert_eq!(last.receiver(), outer.receiver());
}

#[test]
fn invalid_propagation_reports_the_operator_and_keeps_its_primary_cause() {
    let cases = [
        (
            "fun f(value: Int?): Result<Int, String> { val n = value?; return Ok(1) }",
            "L0085",
            "error propagation requires a Result operand",
        ),
        (
            "enum class Other<T, E> { Ok(success: T), Err(error: E) }\n\
             fun f(value: Other<Int, String>): Result<Int, String> { val n = value?; return Ok(1) }",
            "L0085",
            "error propagation requires a Result operand",
        ),
        (
            "fun f(value: Result<Int, String>): Unit { val n = value? }",
            "L0084",
            "error propagation requires a Result return type for the enclosing callable",
        ),
        (
            "fun f(value: Result<Int, String>): Result<Int, String?> { val n = value?; return Ok(1) }",
            "L0084",
            "error propagation requires the same Result error type as the enclosing callable",
        ),
        (
            "fun f(value: Result<Int?, String>): Result<Long, Int> { val n = value?; return Ok(42L) }",
            "L0084",
            "error propagation requires the same Result error type as the enclosing callable",
        ),
        (
            "fun <E, F> f(value: Result<Int, E>, fallback: Result<Int, F>): Result<Int, F> { val n = value?; return fallback }",
            "L0084",
            "error propagation requires the same Result error type as the enclosing callable",
        ),
        (
            "fun f(value: Result<Int, String>): Result<Int, String> {\n    \
                 val inside: () -> Unit = { val n = value? }\n    return Ok(1)\n}",
            "L0084",
            "error propagation requires a Result return type for the enclosing callable",
        ),
    ];
    for (text, code, message) in cases {
        let fixture = Fixture::new(&[("Main.ko", text)]);
        let names = fixture.resolve().validate().expect("valid names");
        let inputs = fixture.inputs();
        let typed = check_compilation_unit_types(&fixture.sources, &inputs, &names, &fixture.types)
            .expect("unit types check internally");
        let [diagnostic] = typed.diagnostics() else {
            panic!(
                "one primary diagnostic for {text}: {:?}",
                typed.diagnostics()
            );
        };
        assert_eq!(diagnostic.code().to_string(), code, "{text}");
        assert_eq!(diagnostic.message(), message, "{text}");
        assert_eq!(fixture.sources.slice(diagnostic.primary_span()), Ok("?"));
    }
}

#[test]
fn authenticated_result_short_circuit_rhs_has_the_unique_remaining_payload() {
    use lang_frontend::type_checking::UnitAggregateProjectionReceiver;

    for text in [
        "fun missing(probe: Result<Int, Int>): Boolean {
            if (probe is Ok || probe.error != 1) return false
            return true
        }",
        "fun missing(input: Result<Int, Int>): Boolean {
            val probe = input
            if (probe is Ok || probe.error != 1) return false
            return true
        }",
    ] {
        for (path, prefix) in [("Main.ko", ""), ("app/Main.ko", "package app\n")] {
            let text = format!("{prefix}{text}");
            let fixture = Fixture::new(&[(path, &text)]);
            let names = fixture.resolve().validate().expect("authorized names");
            let inputs = fixture.inputs();
            let typed =
                check_compilation_unit_types(&fixture.sources, &inputs, &names, &fixture.types)
                    .expect("unit types");
            assert!(
                typed.diagnostics().is_empty(),
                "{text}: {:?}",
                typed.diagnostics()
            );
            let [projection] = typed.aggregate_projections() else {
                panic!("one payload projection");
            };
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                panic!("stable explicit receiver");
            };
            let Some(UnitTypeKind::EnumCase { root, case }) = typed
                .expression_type(receiver)
                .and_then(|ty| typed.types().get(ty))
            else {
                panic!("right operand must have remaining case type");
            };
            let Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) = typed.types().get(*root)
            else {
                panic!("concrete Result root");
            };
            assert_eq!(Some(*declaration), names.builtin_result_declaration());
            assert_eq!(arguments.len(), 2);
            assert!(arguments.iter().all(|&arg| typed.types().get(arg)
                == Some(&UnitTypeKind::Builtin(
                    lang_frontend::type_checking::BuiltinType::Int
                ))));
            let parsed = &fixture.files[0].2;
            let node = parsed
                .ast()
                .expressions()
                .get(projection.expression().expression())
                .unwrap();
            assert_eq!(fixture.sources.slice(node.span()), Ok("probe.error"));
            let nominal = typed
                .signatures()
                .declaration(*declaration)
                .unwrap()
                .nominal()
                .unwrap();
            let err = nominal
                .enum_cases()
                .iter()
                .find(|item| item.name() == "Err")
                .unwrap();
            assert_eq!(*case, err.type_symbol());
            assert!(typed.validate().is_ok());
        }
    }
}

#[test]
fn result_rhs_complement_keeps_adjacent_rejections() {
    // Keep the unimplemented neighbors as boundary witnesses, not new Guide rules.
    // Collect failures so every authored boundary runs independently.
    let mut failures = Vec::new();
    for text in [
        "fun rejected(probe: Result<Int, Int>?): Boolean =
            probe is Ok || probe.error != 1",
        "fun rejected(input: Result<Int, Int>): Boolean {
            var probe = input
            return probe is Ok || probe.error != 1
        }",
        "fun rejected(inout probe: Result<Int, Int>): Boolean =
            probe is Ok || probe.error != 1",
        "fun rejected(probe: Result<Int, Int>): Boolean =
            probe is Err || probe.error != 1",
        "fun rejected(probe: Result<Int, Int>): Boolean =
            probe is Ok && probe.error != 1",
        "fun rejected(probe: Result<Int, Int>): Int {
            val b = probe is Ok || probe.error != 1
            return probe.error
        }",
        "enum class Choice { First, Second(error: Int), Third }
         fun rejected(probe: Choice): Boolean =
            probe is Choice.First || probe.error != 1",
        "enum class Choice { First, Second(error: Int) }
         fun rejected(probe: Choice): Boolean =
            probe is Choice.First || probe.error != 1",
    ] {
        for (path, prefix) in [("Main.ko", ""), ("app/Main.ko", "package app\n")] {
            let text = format!("{prefix}{text}");
            let fixture = Fixture::new(&[(path, &text)]);
            let actual = fixture.type_diagnostics();
            if actual != ["L0113"] {
                failures.push(format!("{path}: {text}: {actual:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[path = "builtin_result/wrong_narrowed_payload.rs"]
mod wrong_narrowed_payload;
