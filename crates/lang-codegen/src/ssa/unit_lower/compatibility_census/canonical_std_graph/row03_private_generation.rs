//! Real canonical graph, exact archived sources. Private generation and
//! raw pending-loan retirement observation only; ordinary failure stays a
//! failure. This does not construct SSA, run poll, or certify a drop.
use super::*;
use lang_frontend::{
    name_resolution::{UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        OwnershipDeferredReason, Row03Site, UnitValueDeliveryKind, UnitValueDeliverySource,
        observe_row03_private,
    },
    parser::{Expression, Statement},
    type_checking::{UnitExpressionId, UnitStatementId},
};

const DIRECT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/direct/reduced.ko"
));
const ALTERNATIVE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../bench/v1-repairs/book-probes/alternative/reduced.ko"
));

fn fingerprint(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

#[test]
#[ignore = "Row03 private actual generation/normal-call removal; ordinary support not enabled"]
fn row03_private_generation_observes_actual_terminal_edges() {
    assert_eq!(DIRECT.len(), 638);
    assert_eq!(ALTERNATIVE.len(), 674);
    assert_eq!(fingerprint(DIRECT), 0x2ed3fc5a43bdaf85);
    assert_eq!(fingerprint(ALTERNATIVE), 0x13a47c797ea35995);
    for (raw, eligible) in [(DIRECT, true), (ALTERNATIVE, false)] {
        let project = format!("package app\n{raw}");
        assert_eq!(
            fingerprint(&project),
            if eligible {
                0x02447266de016336
            } else {
                0xdca92e5b227e4d02
            }
        );
        for (root, path, text) in [
            ("single", "main.ko", raw),
            ("src", "app/Main.ko", project.as_str()),
        ] {
            inspect(root, path, text, eligible);
        }
    }
}

fn inspect(root: &str, path: &str, text: &str, eligible: bool) {
    let mut sources = SourceMap::new();
    let source = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
    let (mut names, mut env) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    let snapshot = analyze_unit_names(sources, descriptors, names).expect("actual name analysis");
    assert!(snapshot.names().diagnostics().is_empty());
    let validated_names = snapshot.validated_names().expect("actual validated names");
    let sources = snapshot.sources();
    assert_eq!(sources.source_text(source), Ok(text));
    let inputs = snapshot.inputs();
    let [input] = inputs
        .iter()
        .filter(|input| input.source_id() == source)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact source");
    };
    assert_eq!(input.root_identity(), Some(root));
    assert_eq!(input.logical_path(), Some(path));
    let parsed = input.parsed();
    let ast = parsed.ast();
    let raw = check_compilation_unit_types(sources, &inputs, validated_names, &env)
        .expect("actual types");
    assert!(raw.diagnostics().is_empty());
    complete_compilation_unit_types(sources, &inputs, validated_names, &env, &raw)
        .expect("actual completed types");
    let (types, ordinary) =
        analyze_basic_unit_ownership(sources, &inputs, validated_names, &env, raw)
            .expect("actual FE invocation")
            .into_result()
            .expect("actual basic FE product");
    let names = validated_names.names();
    let [poll] = names
        .index()
        .declarations()
        .iter()
        .filter(|row| {
            row.name() == "poll"
                && row.kind() == SymbolKind::Function
                && row.name_span().source_id() == source
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual poll declaration");
    };
    let unit = poll.source_unit();
    let (_, _, poll_span) = crate::ssa::unit_lower::unwrap_modified(parsed, poll.root()).unwrap();
    let inside = |span: lang_frontend::source::Span| {
        span.source_id() == source
            && span.start() >= poll_span.start()
            && span.end() <= poll_span.end()
    };
    let [(loop_id, _)] = ast
        .statements()
        .iter()
        .filter_map(|(id, node)| {
            (inside(node.span()) && matches!(node.payload(), Statement::While { .. }))
                .then_some((id, node))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual loop");
    };
    let [(control, subject)] = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            let Expression::When {
                subject: Some(subject),
                ..
            } = node.payload()
            else {
                return None;
            };
            inside(node.span()).then_some((id, *subject))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual terminal when");
    };
    let [reference] = names.references_at(unit, ast.expressions().get(subject).unwrap().span())
    else {
        panic!("one lexical subject")
    };
    let UnitReferenceTarget::Symbol(symbol) = reference.target() else {
        panic!("actual symbol")
    };
    let root: UnitSymbolId = *symbol;
    let site = Row03Site {
        source,
        root,
        loop_statement: UnitStatementId::new(unit, loop_id),
        control: UnitExpressionId::new(unit, control),
    };
    let (observed_product, trace) =
        observe_row03_private(sources, &inputs, validated_names, &env, &types, site)
            .expect("private actual reanalysis");
    println!("row03 {path} eligible={eligible} private observations: {trace:#?}");
    assert!(ordinary.diagnostics().is_empty());
    assert_eq!(observed_product.diagnostics(), ordinary.diagnostics());
    assert_eq!(observed_product.loans(), ordinary.loans());
    assert_eq!(
        observed_product.value_deliveries(),
        ordinary.value_deliveries()
    );
    assert_eq!(observed_product.receiver_facts(), ordinary.receiver_facts());
    assert_eq!(observed_product.deferred(), ordinary.deferred());
    assert_eq!(observed_product.drops(), ordinary.drops());
    assert_eq!(
        observed_product.direct_call_loan_ends(),
        ordinary.direct_call_loan_ends()
    );
    // Foreign or wrongly nominated control must never form a token.
    let wrong = Row03Site {
        control: UnitExpressionId::new(unit, subject),
        ..site
    };
    let (_, wrong_trace) =
        observe_row03_private(sources, &inputs, validated_names, &env, &types, wrong)
            .expect("wrong identity negative observation");
    assert_eq!(wrong_trace.formed, 0);
    assert!(wrong_trace.terminal.is_empty());
    if !eligible {
        assert!(ordinary.deferred().is_empty());
        assert_eq!(
            trace.formed, 0,
            "named Err case is not the direct narrow contract"
        );
        assert!(trace.root_takes.is_empty() && trace.terminal.is_empty());
        return;
    }
    let [marker] = ordinary.deferred() else {
        panic!("ordinary direct still has exact blocker")
    };
    assert_eq!(marker.expression(), site.control);
    assert_eq!(marker.reason(), OwnershipDeferredReason::ResourceLifetime);
    assert_eq!(trace.formed, 1);
    let [(_, take)] = trace.root_takes.as_slice() else {
        panic!("one actual direct payload take")
    };
    assert!(*take);
    assert_eq!(trace.child_bound, 1);
    let [(delivery_argument, delivered)] = trace.child_takes.as_slice() else {
        panic!("one actual child take")
    };
    assert!(*delivered);
    let (append, child) = trace
        .append
        .expect("actual typed append of the extracted child");
    let [delivery] = ordinary
        .value_deliveries()
        .iter()
        .filter(|row| row.call() == append && row.argument() == *delivery_argument)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual named child delivery");
    };
    assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
    assert!(
        matches!(delivery.source(),UnitValueDeliverySource::Place(place) if place.root()==child && place.is_root())
    );
    assert_eq!(
        trace.removed_call_loans.len(),
        1,
        "actual normal-removal evidence; not a generated loan"
    );
    assert_eq!(
        ordinary
            .loans()
            .iter()
            .filter(|loan| *loan == &trace.removed_call_loans[0])
            .count(),
        1,
        "the removed raw pending action must be the exact registered ordinary loan"
    );
    assert_eq!(
        trace.published_call_ends, 0,
        "private removal cannot publish a direct-call End"
    );
    let [or] = trace.short_circuit.as_slice() else {
        panic!("one actual OR merge")
    };
    let [a, b] = or.as_slice() else {
        panic!("actual evaluated and bypass edges")
    };
    assert_eq!((a.branch, b.branch), (0, 1));
    assert!(or.iter().all(|edge| edge.root_present
        && edge.same_generation
        && edge.settled
        && edge.owners == [root]));
    assert_eq!([a.removed_end, b.removed_end], [Some(true), Some(false)]);
    let [terminal] = trace.terminal.as_slice() else {
        panic!("one actual terminal when merge")
    };
    let [ok, err] = terminal.as_slice() else {
        panic!("two actual continuing arms")
    };
    assert_eq!((ok.branch, err.branch), (0, 1));
    assert!(!ok.root_present && !ok.same_generation && ok.owners.is_empty() && ok.settled);
    assert!(err.root_present && err.same_generation && err.settled && err.owners == [root]);
    // Actual rejected ordinary intersection loses the owner; this is NOT a
    // proof that it was destroyed. No private branch retirement was performed.
    let [body] = trace.natural_body.as_slice() else {
        panic!("actual natural lexical body closure")
    };
    assert!(!body.root_present && !body.same_generation && body.owners.is_empty());
    assert_eq!(trace.natural_root_drops, [0]);
}
