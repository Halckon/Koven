use super::*;
use crate::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    ownership_checking::check_compilation_unit_ownership,
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

#[test]
fn exact_conditional_custody_tracker_rolls_back_and_poison_rejects_real_identity() {
    // Use genuine product rows from the already supported trailing-return mixed site.
    // This is a state-model test, not admission or evaluation of the future new syntax.
    let app = r#"package app
import koven.algorithms.take
fun id(xs: List<Int>): borrow List<Int> from xs = xs
fun paired(a: List<Int>, b: View<Int>, own n: Int): Unit {}
fun consume(own xs: List<Int>): Unit {}
fun run(stop: Boolean): Unit {
    val xs = listOf(7, 9)
    val ys = listOf(17, 23)
    val n: Int = 1
    paired(id(xs), take(id(ys), n), if (stop) { return } else 1)
    consume(xs)
    consume(ys)
}
"#;
    let std = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-std/koven/algorithms/ranges.ko"
    ));
    let mut sources = SourceMap::new();
    let sid = sources.add_source("ranges.ko", std).unwrap();
    let aid = sources.add_source("main.ko", app).unwrap();
    let parse = |id| {
        let parsed = parse_file(&sources, &lex(&sources, id).unwrap()).unwrap();
        assert!(parsed.diagnostics().is_empty());
        parsed
    };
    let (std, app) = (parse(sid), parse(aid));
    let inputs = [
        SourceUnitInput::new("std", "koven/algorithms/ranges.ko", sid, &std),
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
    let lookup = |needle| {
        let mut rows = app
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| sources.slice(node.span()).ok() == Some(needle));
        let (id, _) = rows.next().unwrap();
        assert!(rows.next().is_none(), "{needle}");
        Expr::new(source, id)
    };
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
    let typed = raw.validate().unwrap();
    let checked = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
        .unwrap()
        .validate()
        .unwrap();
    let owned = checked.ownership();
    let outer = lookup("paired(id(xs), take(id(ys), n), if (stop) { return } else 1)");
    let left = lookup("id(xs)");
    let control = lookup("if (stop) { return } else 1");
    let exit = lookup("return");
    let carrier = lookup("take(id(ys), n)");
    let proof = owned.paired_range_retirement(outer).unwrap();
    assert_eq!((proof.control(), proof.exit()), (control, exit));
    let [use_] = owned
        .borrow_results()
        .call_uses()
        .iter()
        .filter(|row| row.call() == outer && row.argument() == left)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual left use")
    };
    let [range] = owned
        .borrow_results()
        .range_uses()
        .iter()
        .filter(|row| row.expression() == carrier)
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual real carrier")
    };
    let operand = use_.source_loan().argument();
    let upstream = range.upstream_source_loan().unwrap();
    let site = Site {
        range_first: false,
        outer,
        list: [left, operand],
        control,
        exit,
        carrier,
        upstream: [upstream.call(), upstream.argument()],
        origins: [use_.origin().clone(), range.origin().clone()],
        moves: None,
        arm: None,
    };
    let fresh: Vec<_> = owned
        .loans()
        .iter()
        .filter(|loan| {
            (loan.call(), loan.argument()) == (outer, left)
                || (loan.call(), loan.argument()) == (left, operand)
        })
        .cloned()
        .collect();
    assert_eq!(fresh.len(), 2);

    let mut tracker = Tracker::new(source);
    let empty = tracker.checkpoint();
    assert!(tracker.expect(site.clone()));
    let pending = tracker.checkpoint();
    assert!(!tracker.observe_left(outer, &fresh[..1]));
    assert_eq!(tracker.rows[&outer].phase, Phase::Poisoned);
    tracker.rollback(pending);
    assert_eq!(tracker.rows[&outer].phase, Phase::Pending);
    assert!(tracker.observe_left(outer, &fresh));
    let left_only = tracker.checkpoint();
    assert!(!tracker.observe_else(control, 0, Some(range)));
    assert_eq!(tracker.checkpoint(), left_only);
    assert!(!tracker.observe_else(control, 1, None));
    tracker.rollback(left_only);
    assert!(tracker.observe_else(control, 1, Some(range)));
    let completion = tracker.checkpoint();
    assert!(!tracker.expect(site.clone()));
    assert_eq!(tracker.rows[&outer].phase, Phase::Poisoned);
    tracker.rollback(completion);
    assert!(matches!(
        tracker.rows[&outer].phase,
        Phase::Delivered { .. }
    ));
    let mut duplicate = fresh.clone();
    duplicate.push(fresh[0].clone());
    tracker.rollback(pending);
    assert!(!tracker.observe_left(outer, &duplicate));
    tracker.rollback(empty);
    assert!(tracker.rows.is_empty() && tracker.locators.is_empty());
    assert!(!tracker.observe_else(control, 1, Some(range)));
    assert!(tracker.expect(site));
}
