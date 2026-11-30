//! Completed short Range metadata must not count as live on a later exact call edge.
use super::*;
use crate::ssa::{
    unit_lower::lower_owned_unit_with_entry,
    unit_lower_test_support::{declaration, parsed},
};
use lang_frontend::{
    name_resolution::{index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::{
        RangeUseSite, UnitPreflightFacts, check_compilation_unit_ownership,
        owned_compilation_unit_view,
    },
    type_checking::{
        UnitExpressionId, check_compilation_unit_types, complete_compilation_unit_types,
    },
};

#[test]
fn ordinary_range_first_ignores_an_earlier_finished_short_range() {
    // Keep exactly the already-supported six direct statements; only n's
    // initializer gains an independent, immediately observed temporary Range.
    const SOURCE: &str = r#"package app
import koven.algorithms.take
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: View<Int>, b: List<Int>): Unit {}
fun separateSource(): List<Int> = listOf(31, 41)
fun inspect(view: View<Int>): Int = view.size
fun consume(own xs: List<Int>): Unit {}
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val ys = listOf(17, 23)
    val n: Int = inspect(take(separateSource(), 1))
    paired(take(id(xs), n), if (stop) { return } else id(ys))
    consume(xs)
    consume(ys)
}
fun main(): Unit { run(true); run(false) }
"#;
    let mut sources = SourceMap::new();
    let (sid, provider) = parsed(
        &mut sources,
        "ranges.ko",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../lang-std/koven/algorithms/ranges.ko"
        )),
    );
    let (aid, app) = parsed(&mut sources, "main.ko", SOURCE);
    let inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", sid, &provider),
        SourceUnitInput::new("app", "app/main.ko", aid, &app),
    ];
    let (environment, mut types) = standard_environments();
    types.authorize_range_source(&sources, sid).unwrap();
    types
        .authorize_range_extension_source(&sources, sid)
        .unwrap();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let source = index
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == aid)
        .unwrap()
        .id();
    let lookup = |text: &str| {
        let matches = app
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| sources.slice(node.span()) == Ok(text))
            .collect::<Vec<_>>();
        let [(id, node)] = matches.as_slice() else {
            panic!("one actual source expression {text}");
        };
        (UnitExpressionId::new(source, *id), node.span())
    };

    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
    let typed = raw.validate().unwrap();
    let raw = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed).unwrap();
    let checked = raw
        .validate()
        .expect("frontend accepts both ordinary calls");
    let unit =
        owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &checked).unwrap();

    let (prior, prior_span) = lookup("take(separateSource(), 1)");
    let (first_consumer, _) = lookup("inspect(take(separateSource(), 1))");
    let (carrier, carrier_span) = lookup("take(id(xs), n)");
    let (outer, outer_span) = lookup("paired(take(id(xs), n), if (stop) { return } else id(ys))");
    let (control, _) = lookup("if (stop) { return } else id(ys)");
    let (exit, exit_span) = lookup("return");
    let (right, right_span) = lookup("id(ys)");
    assert!(
        unit.ownership()
            .borrow_results()
            .range_uses()
            .iter()
            .any(|row| {
                row.expression() == prior && row.site() == RangeUseSite::Call(first_consumer)
            }),
        "the earlier real Range is an immediate call operand"
    );
    let seal = unit
        .ownership()
        .conditional_range_custody(outer)
        .expect("the later exact conditional receipt survived");
    assert_eq!(seal.operands(), [carrier, control, right]);
    assert_eq!(seal.early_exit(), exit);
    assert!(seal.range_first().is_some() && seal.early_left().is_none());

    let (program, entry) = lower_owned_unit_with_entry(&unit, declaration(&names, "app", "main"))
        .unwrap_or_else(|error| {
            panic!(
                "ordinary Range history interaction: {error:?}, {:?}",
                error.span.and_then(|span| sources.slice(span).ok())
            )
        });
    reverse_cleanup::inspect(
        &program,
        entry,
        [
            lookup("id(xs)").1,
            carrier_span,
            exit_span,
            right_span,
            outer_span,
        ],
    );
    let module = program.module(entry.module()).unwrap();
    let run = module
        .functions
        .iter()
        .find(|f| f.name.contains(".run.d"))
        .unwrap();
    let prior_view = run
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::RangeCall { .. }, [EntityId::Value(view), EntityId::Loan(_)])
                if inst.origin.span() == prior_span =>
            {
                Some(*view)
            }
            _ => None,
        })
        .expect("earlier actual short Range formation");
    let [end] = run
        .instructions
        .iter()
        .filter(
            |inst| matches!(inst.operation, Operation::RangeEnd { view, .. } if view == prior_view),
        )
        .collect::<Vec<_>>()[..]
    else {
        panic!("the earlier Range is ended exactly once, not on both exits");
    };
    let end_block = run.block(end.block).unwrap();
    assert!(matches!(
        end_block.terminator.as_ref().map(|t| &t.kind),
        Some(TerminatorKind::Conditional { .. })
    ));
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
}
