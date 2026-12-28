//! D10-R05-A original full native source with only its historical middle
//! literal insertion; actual Project f route, not inferred from stdout.
use super::{Case, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{IncomingRole, ProjectRoute, ProjectSourceRole};

const ORIGINAL: &str =
    include_str!("../../../lang-codegen/src/ssa/refine_subset_tests/named_class_borrow.rs");

#[test]
#[ignore = "D10 R05-A original Project short Borrow output owned return"]
fn original_borrow_output_own_return_observes_actual_refine() {
    let marker =
        "fn ordinary_named_class_ends_short_borrow_then_returns_the_actual_owning_call_result() {";
    assert_eq!(ORIGINAL.matches(marker).count(), 1);
    let source = ORIGINAL
        .split_once(marker)
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(source.matches("inspect(n); return").count(), 1);
    let source = source.replace(
        "inspect(n); return",
        r#"inspect(n); println("between"); return"#,
    );
    // Original source 299 B bfec10fa9f0b7faf462b32bd0b008c590cd17855ce35f4efc73aa2be2462a5a1
    // Package app 311 B 7dce317a0811d1d86ac4274d70425065dc6ad907f40872b7410c070941ffb7fc
    assert_eq!(source.len(), 299);
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "r05-a-borrow-output-own-return",
            original: source.as_bytes(),
            expected: b"seen\nbetween\nkept\n",
        },
        "r05-a",
    );
    let text = &receipt.entry_source_text;
    let f_text = source
        .split_once("fun f(")
        .unwrap()
        .1
        .split_once("\nfun main")
        .unwrap()
        .0;
    let f_text = format!("fun f({f_text}");
    let start = text.find(&f_text).unwrap();
    let [f] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            row.origin.source_id() == receipt.entry_source
                && row.origin.start() == start
                && row.origin.end() == start + f_text.len()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored function f")
    };
    let fact = f.source.as_ref().expect("actual ordinary source evidence");
    assert!(!f.synthetic_origin);
    assert_eq!(fact.role, ProjectSourceRole::Ordinary);
    assert_eq!(fact.source_unit, receipt.entry_source_unit);
    assert_eq!(fact.source_item, fact.owner_root);
    assert_eq!(fact.owner_span, f.origin);
    assert_eq!(fact.lowering_span, f.origin);
    assert_eq!(f.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(f)], Route::Refine);
    let [incoming] = f.incoming.as_slice() else {
        panic!("one actual source call")
    };
    assert_eq!(incoming.caller, receipt.codegen.entry);
    assert_eq!(incoming.role, IncomingRole::DirectCall);
    assert_eq!(incoming.origin.source_id(), receipt.entry_source);
    assert_eq!(
        &text[incoming.origin.start()..incoming.origin.end()],
        "f(node)"
    );
    // Authenticate the actual main independently of its already migrated
    // callees and otherwise exact native stdout.
    assert_inspect_route(&receipt, &actual, f, 1);
    assert_local_driver_route(&receipt, &actual, &source);
    println!("R05-A actual route inventory {:?}", actual.counts);
}

// Preserve each original native driver and exact named-prefix insertion;
// classify the actual f, not other emitted functions, from the same object.
fn original_owner_prefix(
    selector: &str,
    needle: &str,
    arity: usize,
    expected_source_bytes: usize,
    expected: &[u8],
) {
    let marker = format!("fn {selector}() {{");
    assert_eq!(ORIGINAL.matches(marker.as_str()).count(), 1);
    let raw = ORIGINAL
        .split_once(marker.as_str())
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(raw.matches(needle).count(), 1);
    let raw = raw.replace(needle, &format!("println(\"prefix\"); {needle}"));
    assert_eq!(raw.len(), expected_source_bytes);
    let (receipt, actual) = observe_actual_case(
        Case {
            name: if arity == 2 {
                "r05-b-two-owners-prefix"
            } else {
                "r05-b-three-owners-prefix"
            },
            original: raw.as_bytes(),
            expected,
        },
        "r05-b",
    );
    let text = &receipt.entry_source_text;
    let f_text = format!(
        "fun f({}",
        raw.split_once("fun f(")
            .unwrap()
            .1
            .split_once("\nfun main")
            .unwrap()
            .0
    );
    let at = text.find(&f_text).unwrap();
    let [f] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            row.origin.source_id() == receipt.entry_source
                && row.origin.start() == at
                && row.origin.end() == at + f_text.len()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored f")
    };
    let fact = f.source.as_ref().expect("actual source evidence");
    assert!(!f.synthetic_origin);
    assert_eq!(fact.role, ProjectSourceRole::Ordinary);
    assert_eq!(fact.source_unit, receipt.entry_source_unit);
    assert_eq!(fact.source_item, fact.owner_root);
    assert_eq!(fact.owner_span, f.origin);
    assert_eq!(fact.lowering_span, f.origin);
    assert_eq!(f.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(f)], Route::Refine);
    let [incoming] = f.incoming.as_slice() else {
        panic!("one actual source call")
    };
    assert_eq!(incoming.caller, receipt.codegen.entry);
    assert_eq!(incoming.role, IncomingRole::DirectCall);
    assert_eq!(incoming.origin.source_id(), receipt.entry_source);
    assert_eq!(
        &text[incoming.origin.start()..incoming.origin.end()],
        if arity == 2 { "f(a, b)" } else { "f(a, b, c)" }
    );
    let sink_text = format!(
        "fun sink({}",
        raw.split_once("fun sink(")
            .unwrap()
            .1
            .split_once("\nfun f(")
            .unwrap()
            .0
    );
    let start = text.find(&sink_text).unwrap();
    let [sink] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && row.origin.start() == start
                && row.origin.end() == start + sink_text.len()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored sink");
    };
    let evidence = sink.source.as_ref().expect("actual sink source");
    assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
    assert_eq!(evidence.source_unit, receipt.entry_source_unit);
    assert_eq!(evidence.owner_root, evidence.source_item);
    assert_eq!(evidence.owner_span, sink.origin);
    assert_eq!(evidence.lowering_span, sink.origin);
    assert_eq!(sink.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(sink)], Route::Refine);
    let [edge] = sink.incoming.as_slice() else {
        panic!("one real sink ingress");
    };
    assert_eq!(edge.caller, f.id);
    assert_eq!(edge.role, IncomingRole::DirectCall);
    assert_eq!(edge.origin.source_id(), receipt.entry_source);
    assert_eq!(&text[edge.origin.start()..edge.origin.end()], needle);
    assert!(edge.origin.start() >= f.origin.start() && edge.origin.end() <= f.origin.end());
    assert_local_driver_route(&receipt, &actual, &raw);
    println!("R05-B actual inventory {:?}", actual.counts);
}

#[test]
#[ignore = "D10 R05-B original Project two named owners and literal prefix"]
fn original_two_named_owner_prefix_observes_actual_refine() {
    // Original 325 B 1a79886a4324258de0b82d44ed0f4733c5361a0825031fdfc8fdeeaea3efa8a6
    // Packaged 337 B b347ae2656bbffe79528a3c5c1be9f4ece5ceaa79804c30ccd4d98aa5d285ef2
    original_owner_prefix(
        "ordinary_two_owned_class_arguments_keep_lexical_moves_and_formal_abi_separate",
        "sink(right = b, left = a)",
        2,
        325,
        b"prefix\nleft\nright\nafter\n",
    );
}

#[test]
#[ignore = "D10 R05-B original Project three named owners and literal prefix"]
fn original_three_named_owner_prefix_observes_actual_refine() {
    // Original 444 B 357a2c54c8bbb09973f81ff76a6f101b88775fb053c34e23faba58ce65f54381
    // Packaged 456 B 7d61a730860be7892b4e80d8885ae705a52d046b3a2802d3077cb1af667f8c0d
    original_owner_prefix(
        "ordinary_three_owned_class_arguments_normalize_lexical_moves_and_formal_abi",
        "sink(right = c, left = a, middle = b)",
        3,
        444,
        b"prefix\nleft\nmiddle\nright\nafter\n",
    );
}

// The complete original native driver, with precisely the retained two
// inspect(n) calls, is observed through the actual default Project entry.
#[test]
#[ignore = "D10 R05-C original Project two short borrows and owner move"]
fn original_repeated_short_borrow_observes_actual_refine() {
    let marker =
        "fn ordinary_named_class_short_borrow_then_move_preserves_the_same_actual_owner() {";
    assert_eq!(ORIGINAL.matches(marker).count(), 1);
    let raw = ORIGINAL
        .split_once(marker)
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(raw.matches("inspect(n); sink(n)").count(), 1);
    let raw = raw.replace("inspect(n); sink(n)", "inspect(n); inspect(n); sink(n)");
    // Original 246 B ea484524cc5913790c52f126e3dda4d392b6d7aa004d079d1141fa25205ff34c
    // Packaged 258 B 56016b39d01e76e9ea702db150ebf187fc2b378a0f97b8cd16351ee57c03d869
    assert_eq!(raw.len(), 246);
    let (receipt, actual) = observe_actual_case(
        Case {
            name: "r05-c-repeated-short-borrow",
            original: raw.as_bytes(),
            expected: b"seen\nseen\nafter\n",
        },
        "r05-c",
    );
    let text = &receipt.entry_source_text;
    let f_text = format!(
        "fun f({}",
        raw.split_once("fun f(")
            .unwrap()
            .1
            .split_once("\nfun main")
            .unwrap()
            .0
    );
    let at = text.find(&f_text).unwrap();
    let [f] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            row.origin.source_id() == receipt.entry_source
                && row.origin.start() == at
                && row.origin.end() == at + f_text.len()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored f")
    };
    let fact = f.source.as_ref().expect("actual source evidence");
    assert!(!f.synthetic_origin);
    assert_eq!(fact.role, ProjectSourceRole::Ordinary);
    assert_eq!(fact.source_unit, receipt.entry_source_unit);
    assert_eq!(fact.source_item, fact.owner_root);
    assert_eq!(fact.owner_span, f.origin);
    assert_eq!(fact.lowering_span, f.origin);
    assert_eq!(f.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(f)], Route::Refine);
    let [incoming] = f.incoming.as_slice() else {
        panic!("one actual authored call")
    };
    assert_eq!(incoming.caller, receipt.codegen.entry);
    assert_eq!(incoming.role, IncomingRole::DirectCall);
    assert_eq!(incoming.origin.source_id(), receipt.entry_source);
    assert_eq!(
        &text[incoming.origin.start()..incoming.origin.end()],
        "f(node)"
    );
    assert_inspect_route(&receipt, &actual, f, 2);
    assert_local_driver_route(&receipt, &actual, &raw);
    println!("R05-C actual route inventory {:?}", actual.counts);
}

// Independently authenticate the source-qualified inspect emission and the
// actual one/two call edges from the already proved f. The main's route
// remains independently classified; no blanket Project Refine assertion.
fn assert_inspect_route(
    receipt: &super::ProjectBuildReceipt,
    actual: &super::Inventory,
    f: &lang_codegen::project_route_observation::FunctionReceipt,
    expected_calls: usize,
) {
    const INSPECT: &str = r#"fun inspect(n: Node): Unit { if (n.n == 7) { println("seen") } }"#;
    let text = &receipt.entry_source_text;
    let mut hits = text.match_indices(INSPECT);
    let (start, _) = hits.next().unwrap();
    assert!(hits.next().is_none());
    let [inspect] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && row.origin.start() == start
                && row.origin.end() == start + INSPECT.len()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one authored inspect");
    };
    let evidence = inspect.source.as_ref().expect("actual inspect source");
    assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
    assert_eq!(evidence.source_unit, receipt.entry_source_unit);
    assert_eq!(evidence.owner_root, evidence.source_item);
    assert_eq!(evidence.owner_span, inspect.origin);
    assert_eq!(evidence.lowering_span, inspect.origin);
    assert_eq!(inspect.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(inspect)], Route::Refine);
    assert_eq!(inspect.incoming.len(), expected_calls);
    let mut positions = std::collections::BTreeSet::new();
    for edge in &inspect.incoming {
        assert_eq!(edge.caller, f.id);
        assert_eq!(edge.role, IncomingRole::DirectCall);
        assert_eq!(edge.origin.source_id(), receipt.entry_source);
        assert_eq!(&text[edge.origin.start()..edge.origin.end()], "inspect(n)");
        assert!(edge.origin.start() >= f.origin.start() && edge.origin.end() <= f.origin.end());
        assert!(positions.insert((edge.origin.start(), edge.origin.end())));
    }
}

fn assert_local_driver_route(
    receipt: &super::ProjectBuildReceipt,
    actual: &super::Inventory,
    raw: &str,
) {
    let main_text = format!("fun main({}", raw.split_once("fun main(").unwrap().1);
    let text = &receipt.entry_source_text;
    let start = text.find(&main_text).unwrap();
    let [main] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            !row.synthetic_origin
                && row.origin.source_id() == receipt.entry_source
                && row.origin.start() == start
                && row.origin.end() == start + main_text.len()
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact authored main")
    };
    assert_eq!(main.id, receipt.codegen.entry);
    let evidence = main.source.as_ref().expect("actual ordinary entry source");
    assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
    assert_eq!(evidence.source_unit, receipt.entry_source_unit);
    assert_eq!(evidence.owner_root, evidence.source_item);
    assert_eq!(evidence.owner_span, main.origin);
    assert_eq!(evidence.lowering_span, main.origin);
    assert_eq!(main.route, ProjectRoute::Refine);
    assert_eq!(actual.by_id[&physical(main)], Route::Refine);
    assert!(main.incoming.is_empty());
}
