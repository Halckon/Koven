//! Current Unit receiver admission on the original standalone regression sources.

use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{UnitDropTarget, check_compilation_unit_ownership},
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

#[derive(Clone, Copy)]
enum ReceiverOutcome {
    DropThis,
    DropMoved,
    Reject(&'static str, &'static str, &'static str),
}

fn inspect(text: &str, expected: ReceiverOutcome) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", text).unwrap();
    let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
    assert!(
        parsed.diagnostics().is_empty(),
        "{text}: {:?}",
        parsed.diagnostics()
    );
    let (name_env, type_env) = standard_environments();
    for input in [
        SourceUnitInput::new("root", "main.ko", source, &parsed),
        SourceUnitInput::memory_document(source, &parsed),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
            .unwrap()
            .validate()
            .unwrap();
        let raw = check_compilation_unit_types(&sources, &inputs, &names, &type_env).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &type_env, &raw).unwrap();
        let typed = raw.validate().unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &type_env, &typed).unwrap();
        assert!(
            owned.deferred().is_empty(),
            "{text}: {:?}",
            owned.deferred()
        );
        match expected {
            ReceiverOutcome::DropThis | ReceiverOutcome::DropMoved => {
                assert!(
                    owned.diagnostics().is_empty(),
                    "{text}: {:?}",
                    owned.diagnostics()
                );
                let [drop] = owned.drops() else {
                    panic!("one actual receiver or moved binding drop: {text}");
                };
                match (expected, drop.target()) {
                    (ReceiverOutcome::DropThis, UnitDropTarget::This(receiver)) => {
                        let declaration = index
                            .declarations()
                            .iter()
                            .find(|d| d.id() == receiver)
                            .expect("real receiver");
                        assert_eq!(declaration.name(), "R");
                    }
                    (ReceiverOutcome::DropMoved, UnitDropTarget::Named(binding)) => {
                        let resolution = names.names().source_units()
                            [binding.source_unit().index()]
                        .resolution();
                        let symbol = &resolution.symbols()[binding.symbol().index()];
                        assert_eq!(symbol.name(), "moved");
                        assert_eq!(sources.slice(symbol.span()), Ok("moved"));
                    }
                    _ => panic!("unexpected cleanup target for {text}: {:?}", drop.target()),
                }
                assert!(owned.validate().is_ok(), "{text}");
            }
            ReceiverOutcome::Reject(code, message, primary) => {
                let [diagnostic] = owned.diagnostics() else {
                    panic!(
                        "one ownership diagnostic for {text}: {:?}",
                        owned.diagnostics()
                    );
                };
                assert_eq!(diagnostic.code().to_string(), code);
                assert_eq!(diagnostic.message(), message);
                assert_eq!(diagnostic.primary_span().source_id(), source);
                assert_eq!(sources.slice(diagnostic.primary_span()), Ok(primary));
                assert!(owned.drops().is_empty());
                assert!(owned.loans().is_empty());
                assert!(owned.captures().is_empty());
                assert!(owned.validate().is_err());
            }
        }
    }
}

#[test]
fn owning_move_only_receivers_preserve_unit_moves_and_rejections() {
    use ReceiverOutcome::{DropMoved, DropThis, Reject};

    for (body, expected) in [
        ("", DropThis),
        ("val moved = this", DropMoved),
        (
            "val moved = this; val again = this",
            Reject("L0131", "use of moved this receiver", "this"),
        ),
        (
            "while (flag) { val moved = this }",
            Reject(
                "L0131",
                "moved value may be used again on the next loop iteration",
                "this",
            ),
        ),
        (
            "val moved = this; val n = count",
            Reject("L0131", "use of moved this receiver", "count"),
        ),
        (
            "val moved = this; val f: () -> Int = { count }",
            Reject("L0131", "use of moved this receiver", "count"),
        ),
    ] {
        inspect(
            &format!("class R(val count: Int) {{ own fun run(flag: Boolean): Unit {{ {body} }} }}"),
            expected,
        );
    }
    for source in [
        "class R { own fun noop(): Unit {} }",
        "class R<T>(val item: T) { own fun noop(): Unit {} }",
        "value class R<T>(val item: T) { own fun noop(): Unit {} }",
    ] {
        inspect(source, DropThis);
    }
}

#[test]
fn borrowed_receiver_cannot_be_moved_in_unit() {
    inspect(
        "class R {\n own fun noop(): Unit {}\n fun bad(): Unit { val moved = this }\n }",
        ReceiverOutcome::Reject(
            "L0133",
            "cannot move a non-Copyable this receiver from a non-owning method",
            "this",
        ),
    );
}

#[test]
fn copyable_own_and_borrow_receivers_keep_their_existing_contracts() {
    use lang_frontend::type_checking::ParameterMode;

    for (text, mode) in [
        (
            "value class R(val count: Int) { own fun read(): Int = count }",
            ParameterMode::Value,
        ),
        (
            "class R(val count: Int) { fun read(): Int = count }",
            ParameterMode::Borrow,
        ),
    ] {
        let mut sources = SourceMap::new();
        let source = sources.add_source("main.ko", text).unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(parsed.diagnostics().is_empty());
        assert_eq!(sources.source_text(source), Ok(text));
        let (ne, te) = standard_environments();
        for input in [
            SourceUnitInput::new("root", "main.ko", source, &parsed),
            SourceUnitInput::memory_document(source, &parsed),
        ] {
            let inputs = [input];
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &ne)
                .unwrap()
                .validate()
                .unwrap();
            let typed = check_compilation_unit_types(&sources, &inputs, &names, &te).unwrap();
            assert!(
                typed.diagnostics().is_empty(),
                "{text}: {:?}",
                typed.diagnostics()
            );
            complete_compilation_unit_types(&sources, &inputs, &names, &te, &typed).unwrap();
            let nominal = typed
                .signatures()
                .declarations()
                .iter()
                .find_map(|declaration| declaration.nominal())
                .expect("original receiver declaration");
            let [read] = nominal.members() else {
                panic!("one original instance member");
            };
            assert_eq!(read.name(), "read");
            let receiver = read.receiver().expect("instance receiver");
            assert_eq!(receiver.mode(), mode);
            assert_eq!(
                receiver
                    .marker_span()
                    .map(|span| sources.slice(span).unwrap()),
                (mode == ParameterMode::Value).then_some("own"),
            );
            let typed = typed.validate().unwrap();
            let owned =
                check_compilation_unit_ownership(&sources, &inputs, &names, &te, &typed).unwrap();
            assert!(
                owned.diagnostics().is_empty(),
                "{text}: {:?}",
                owned.diagnostics()
            );
            assert!(
                owned.deferred().is_empty(),
                "{text}: {:?}",
                owned.deferred()
            );
            assert!(owned.validate().is_ok(), "{text}");
        }
    }
}

#[test]
fn original_own_receiver_keeps_unit_receiver_cleanup() {
    use lang_frontend::type_checking::ParameterMode;

    let text = include_str!("fixtures/legacy-receiver-entry.ko");
    let mut sources = SourceMap::new();
    let source = sources.add_source("pair/entry.ko", text).unwrap();
    let lexed = lex(&sources, source).unwrap();
    assert!(lexed.diagnostics().is_empty());
    let file = parse_file(&sources, &lexed).unwrap();
    assert!(file.diagnostics().is_empty());
    assert_eq!(sources.source_text(source), Ok(text));
    let (ne, te) = standard_environments();
    let start = text.find("own fun noop").unwrap();
    let marker = sources.span(source, start, start + "own".len()).unwrap();

    for input in [
        SourceUnitInput::new("root", "pair/entry.ko", source, &file),
        SourceUnitInput::memory_document(source, &file),
    ] {
        let inputs = [input];
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &ne)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &te).unwrap();
        assert!(typed.diagnostics().is_empty());
        complete_compilation_unit_types(&sources, &inputs, &names, &te, &typed).unwrap();
        let resource = typed
            .signatures()
            .declarations()
            .iter()
            .find_map(|declaration| declaration.nominal())
            .expect("original Resource class");
        let [noop] = resource.members() else {
            panic!("one original instance member")
        };
        assert_eq!(noop.name(), "noop");
        let receiver = noop.receiver().expect("own receiver signature");
        assert_eq!(receiver.mode(), ParameterMode::Value);
        assert_eq!(receiver.marker_span(), Some(marker));
        let typed = typed.validate().unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &te, &typed).unwrap();
        assert!(owned.diagnostics().is_empty());
        assert!(owned.deferred().is_empty());
        let [drop] = owned.drops() else {
            panic!(
                "the empty own method has one receiver cleanup: {:?}",
                owned.drops()
            )
        };
        let UnitDropTarget::This(owner) = drop.target() else {
            panic!("cleanup is for the actual own receiver")
        };
        let declaration = names
            .names()
            .index()
            .declarations()
            .iter()
            .find(|declaration| declaration.id() == owner)
            .unwrap();
        assert_eq!(declaration.name(), "Resource");
        assert!(owned.validate().is_ok());
    }
}
