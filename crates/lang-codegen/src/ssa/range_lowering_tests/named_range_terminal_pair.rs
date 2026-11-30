//! Ordinary checked identities and precise endpoints for the exact named pair.
use crate::ssa::unit_lower_test_support::parsed;
use lang_frontend::{
    name_resolution::{
        SourceUnitId, SourceUnitInput, ValidatedCompilationUnitNames, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    ownership_checking::{
        CompilationUnitOwnership, UnitDropPoint, UnitDropTarget, UnitLoanTarget,
        UnitPreflightFacts, UnitValueDeliveryKind, check_compilation_unit_ownership,
    },
    parser::ParsedFile,
    source::SourceMap,
    type_checking::{
        ValidatedCompilationUnitTypes, check_compilation_unit_types, standard_environments,
    },
};

const SOURCE: &str = r#"package app
    import koven.algorithms.take
    fun mark(n: Int): Unit { if (n == 2) { println("continues") } }
    fun observe(view: View<Int>): Unit { for (value in view) {
        if (value == 7) { println("seven") } else if (value == 17) { println("seventeen") }
    } }
    fun consume(own xs: List<Int>): Unit {
        if (xs.size == 2) { println("owner consumed") }
    }
    fun run(stop: Boolean): Unit {
        val xs = listOf(7, 9)
        val ys = listOf(17, 19)
        borrow val left = take(xs, 1)
        borrow val right = take(ys, 1)
        if (stop) { return } else { mark(2) }
        observe(left)
        observe(right)
        consume(xs)
        consume(ys)
    }
    fun main(): Unit { run(true); run(false) }"#;

fn probe(
    text: &str,
    reverse: bool,
) -> (
    SourceMap,
    ParsedFile,
    SourceUnitId,
    CompilationUnitOwnership,
) {
    let (sources, app, unit, owned, _, _) = probe_products(text, reverse);
    (sources, app, unit, owned)
}

fn probe_products(
    text: &str,
    reverse: bool,
) -> (
    SourceMap,
    ParsedFile,
    SourceUnitId,
    CompilationUnitOwnership,
    ValidatedCompilationUnitNames,
    ValidatedCompilationUnitTypes,
) {
    let mut sources = SourceMap::new();
    let (std_id, std) = parsed(
        &mut sources,
        "ranges.ko",
        include_str!("../../../../lang-std/koven/algorithms/ranges.ko"),
    );
    let (app_id, app) = parsed(&mut sources, "main.ko", text);
    let mut inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", std_id, &std),
        SourceUnitInput::new("app", "app/main.ko", app_id, &app),
    ];
    if reverse {
        inputs.reverse();
    }
    let (name_env, mut type_env) = standard_environments();
    type_env.authorize_range_source(&sources, std_id).unwrap();
    type_env
        .authorize_range_extension_source(&sources, std_id)
        .unwrap();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_env)
        .unwrap()
        .validate()
        .unwrap();
    let app_unit = names
        .names()
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == app_id)
        .unwrap()
        .id();
    let types = check_compilation_unit_types(&sources, &inputs, &names, &type_env)
        .unwrap()
        .validate()
        .unwrap();
    let owned =
        check_compilation_unit_ownership(&sources, &inputs, &names, &type_env, &types).unwrap();
    (sources, app, app_unit, owned, names, types)
}

#[test]
fn exact_named_range_pair_frontend_owns_both_cuts() {
    for reverse in [false, true] {
        for wrong in [
            SOURCE.replace("right = take(ys, 1)", "right = take(xs, 1)"),
            SOURCE.replace("if (stop) { return }", "if (stop) { consume(ys); return }"),
            SOURCE.replace(
                "observe(left)\n        observe(right)",
                "observe(right)\n        observe(left)",
            ),
            SOURCE.replace(
                "consume(xs)\n        consume(ys)",
                "consume(ys)\n        consume(xs)",
            ),
        ] {
            let (_, _, _, owned) = probe(&wrong, reverse);
            assert!(owned.closed_range_join_authorities().is_empty());
            assert!(
                owned.validate().is_err(),
                "out-of-scope actual source still rejects"
            );
        }
        let (sources, app, qualified, owned) = probe(SOURCE, reverse);
        let span_of = |id: lang_frontend::type_checking::UnitExpressionId| {
            assert_eq!(id.source_unit(), qualified);
            sources
                .slice(app.ast().expressions().get(id.expression()).unwrap().span())
                .unwrap()
        };
        assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
        let authorities = owned.closed_range_join_authorities();
        assert_eq!(
            authorities.len(),
            2,
            "only complete named pair is authorized"
        );
        let pairs = owned.borrow_results().bindings();
        let [left, right] = pairs else {
            panic!("two real bindings: {pairs:?}")
        };
        let extract = |row: &lang_frontend::ownership_checking::BorrowBindingFact<_, _, _>,
                       initializer| {
            assert_eq!(span_of(row.initializer()), initializer);
            let UnitLoanTarget::Place(root) = row.origin() else {
                panic!("independent direct root")
            };
            assert!(root.is_root() && root.root().source_unit() == qualified);
            (row.binding(), root.root())
        };
        let (left, xs) = extract(left, "take(xs, 1)");
        let (right, ys) = extract(right, "take(ys, 1)");
        assert_ne!(left, right);
        assert_ne!(xs, ys);
        for binding in [left, right] {
            let authority = authorities
                .get(&binding)
                .expect("both orientations published jointly");
            assert_eq!(span_of(authority.terminal().unwrap()), "return");
            assert!(authority.terminal_move().is_none());
        }
        let mut early = Vec::new();
        let mut normal = Vec::new();
        for row in owned.borrow_results().ends() {
            match row.point() {
                UnitDropPoint::ControlTransfer(jump) => {
                    assert_eq!(span_of(jump), "return");
                    early.push(row.binding());
                }
                UnitDropPoint::AfterStatement(point) => {
                    assert_eq!(point.source_unit(), qualified);
                    let lang_frontend::parser::Statement::Expression { expression } = app
                        .ast()
                        .statements()
                        .get(point.statement())
                        .unwrap()
                        .payload()
                    else {
                        panic!("actual post-observer point")
                    };
                    normal.push((
                        row.binding(),
                        span_of(lang_frontend::type_checking::UnitExpressionId::new(
                            qualified,
                            *expression,
                        )),
                    ));
                }
                point => panic!("unrelated End point {point:?}"),
            }
        }
        assert_eq!(early, [right, left]);
        assert_eq!(normal, [(left, "observe(left)"), (right, "observe(right)")]);
        let drops: Vec<_> = owned
            .drops()
            .iter()
            .filter_map(|row| match row.target() {
                UnitDropTarget::Named(root) if [xs, ys].contains(&root) => {
                    let UnitDropPoint::ControlTransfer(jump) = row.point() else {
                        panic!("no normal root Drop")
                    };
                    assert_eq!(span_of(jump), "return");
                    Some(root)
                }
                _ => None,
            })
            .collect();
        assert_eq!(drops, [ys, xs]);
        let moves: Vec<_> = owned
            .value_deliveries()
            .iter()
            .filter(|row| {
                row.call().source_unit() == qualified && row.kind() == UnitValueDeliveryKind::Move
            })
            .map(|row| (span_of(row.call()), row.place().unwrap().root()))
            .collect();
        assert_eq!(moves, [("consume(xs)", xs), ("consume(ys)", ys)]);
        assert!(owned.validate().is_ok());
    }
}

#[path = "named_range_pair_native.rs"]
mod named_range_pair_native;

#[path = "named_range_pair_owned_entry.rs"]
mod named_range_pair_owned_entry;

#[path = "named_range_common_backing.rs"]
mod named_range_common_backing;
