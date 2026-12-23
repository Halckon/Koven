//! Original N02 Unit verification regression; no new observer, route or feature.
use super::{Capture, lower_observed};
use lang_frontend::{
    analysis::analyze_basic_unit_ownership,
    lexer::lex,
    name_resolution::{
        SourceUnitInput, SymbolKind, index_compilation_unit, resolve_compilation_unit_names,
    },
    ownership_checking::{UnitDropPoint, UnitDropTarget, owned_compilation_unit_view},
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

const CLI_CASE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/project_cli/enum_case_borrow.rs"
));

fn original() -> String {
    let fixture = CLI_CASE
        .split_once("fn borrowed_active_enum_payload_survives_while_jumps_and_post_loop_read() {")
        .expect("the original public fixture")
        .1;
    let authored = |declaration: &str| {
        fixture
            .split_once(declaration)
            .expect("the original fixture fragment")
            .1
            .split_once("\"#;")
            .expect("the complete original fragment")
            .0
    };
    let types = authored("const TYPES: &str = r#\"");
    let visitor = authored("const VISITOR: &str = r#\"");
    let main = authored("const MAIN: &str = r#\"");
    let text = format!("{types}\n{visitor}\n{main}");
    assert_eq!(text.len(), 1141, "same original single-entry text");
    text
}

/// Keep caller ownership through one subsequent Borrow call instead of one
/// directly matched final owner. Both controls intend the original stdout;
/// the three 0/4/2 inspect calls and the other rematch remain unchanged.
fn delegated(text: &str, owner: &str) -> String {
    let original_when = r#"    when (OWNER) {
        is Message.Text -> println("owner ${OWNER.text}")
        is Message.Number -> println("owner ${OWNER.n}")
    }"#
    .replace("OWNER", owner);
    assert_eq!(text.matches(&original_when).count(), 1);
    let changed = text.replacen(&original_when, &format!("    reportOwner({owner})"), 1);
    format!(
        "{changed}\n{}",
        r#"fun reportOwner(owner: Message): Unit = when (owner) {
    is Message.Text -> println("owner ${owner.text}")
    is Message.Number -> println("owner ${owner.n}")
}
"#
    )
}

#[test]
fn original_n02_main_caller_owned_when_reports_final_verifier_and_controls() {
    let original = original();
    let first = delegated(&original, "first");
    let second = delegated(&original, "second");
    for (label, text) in [
        ("original", original.as_str()),
        ("delegate-first", first.as_str()),
        ("delegate-second", second.as_str()),
    ] {
        for rooted in [false, true] {
            let mut sources = SourceMap::new();
            let source = sources.add_source("borrowed-enum-loop.ko", text).unwrap();
            let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
            assert!(parsed.diagnostics().is_empty());
            assert_eq!(sources.source_text(source), Ok(text));
            let inputs = [if rooted {
                SourceUnitInput::new(
                    "codegen-guarded-root",
                    "borrowed-enum-loop.ko",
                    source,
                    &parsed,
                )
            } else {
                SourceUnitInput::memory_document(source, &parsed)
            }];
            let (name_environment, environment) = standard_environments();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let names =
                resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
                    .unwrap()
                    .validate()
                    .unwrap();
            let raw =
                check_compilation_unit_types(&sources, &inputs, &names, &environment).unwrap();
            assert!(raw.diagnostics().is_empty());
            let complete =
                complete_compilation_unit_types(&sources, &inputs, &names, &environment, &raw)
                    .expect("strict original type admission");
            assert!(complete.is_same_analysis(&raw));
            assert!(std::ptr::eq(complete.types(), &raw));
            let (typed, owned) =
                analyze_basic_unit_ownership(&sources, &inputs, &names, &environment, raw)
                    .unwrap()
                    .into_result()
                    .expect("original basic ownership route");
            let owned = owned
                .validate()
                .expect("strict original ownership admission");
            let view = owned_compilation_unit_view(
                &sources,
                &inputs,
                &names,
                &environment,
                &typed,
                &owned,
            )
            .unwrap();
            assert!(view.indexed_local_lowering().unwrap().is_none());
            let [source_unit] = view.names().names().index().source_units() else {
                panic!("exactly one authored source");
            };
            assert_eq!(source_unit.source_id(), source);
            eprintln!("case={label} rooted={rooted}: strict frontend clean");
            for row in view.ownership().drops() {
                let UnitDropPoint::AfterExpression(id) = row.point() else {
                    continue;
                };
                if !matches!(row.target(), UnitDropTarget::Named(_)) {
                    continue;
                }
                assert_eq!(id.source_unit(), source_unit.id());
                let span = parsed
                    .ast()
                    .expressions()
                    .get(id.expression())
                    .unwrap()
                    .span();
                assert_eq!(span.source_id(), source);
                eprintln!(
                    "named_drop={row:?}; point_span={span:?}; point_text={:?}",
                    sources.slice(span).unwrap()
                );
            }
            for evaluation in view.ownership().interpolation_evaluations() {
                let operand = evaluation.operand();
                assert_eq!(operand.source_unit(), source_unit.id());
                let span = parsed
                    .ast()
                    .expressions()
                    .get(operand.expression())
                    .unwrap()
                    .span();
                eprintln!(
                    "interpolation={evaluation:?}; operand_span={span:?}; operand_text={:?}",
                    sources.slice(span).unwrap()
                );
            }
            // The pre-existing private Capture is passed to the same ordinary
            // lower_unit_impl; observe its original verifier call, never replay it.
            // Both original roots remain valid independent Unit entries. The
            // delegated controls change main only and retain their own full proof.
            let entries: &[&str] = if label == "original" {
                &["main", "inspect"]
            } else {
                &["main"]
            };
            for &name in entries {
                let entry = view
                    .names()
                    .names()
                    .index()
                    .declarations()
                    .iter()
                    .find(|d| {
                        d.name() == name
                            && d.kind() == SymbolKind::Function
                            && d.source_unit() == source_unit.id()
                    })
                    .expect("original authored entry")
                    .id();
                let mut capture = Capture::default();
                let lowered = lower_observed(&view, entry, &mut capture);
                eprintln!(
                    "case={label} rooted={rooted} entry={name}: lowered={:?}; verify_calls={}; verifier_ok={:?}\n{}",
                    lowered.as_ref().map(|(_, entry)| *entry),
                    capture.verify_calls,
                    capture.verifier_ok,
                    capture.compact
                );
                assert!(
                    lowered.is_ok(),
                    "case={label} rooted={rooted} entry={name}: {:?}",
                    lowered.as_ref().err()
                );
                assert_eq!(
                    capture.verify_calls, 1,
                    "case={label} rooted={rooted} entry={name}: final verifier must run exactly once"
                );
                assert_eq!(
                    capture.verifier_ok,
                    Some(true),
                    "case={label} rooted={rooted} entry={name}: actual final verifier must succeed"
                );
            }
        }
    }
}
