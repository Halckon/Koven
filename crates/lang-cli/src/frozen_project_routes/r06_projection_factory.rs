//! Real same-object Project link/execution for exact retained R06 source neighbors.
use super::{Case, Inventory, ProjectBuildReceipt, Route, observe_actual_case, physical};
use lang_codegen::project_route_observation::{ProjectRoute, ProjectSourceRole};

const ROUTING: &str = include_str!("../../../lang-codegen/src/ssa/refine_subset_tests/routing.rs");
const FACTORY: &str = include_str!(
    "../../../lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/factory_array_unit_return.rs"
);

fn raw(file: &str, selector: &str, marker: &str) -> String {
    assert_eq!(file.matches(selector).count(), 1);
    file.split_once(selector)
        .unwrap()
        .1
        .split_once(marker)
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
        .to_owned()
}

fn observe(
    name: &'static str,
    original: &str,
    expected: &[u8],
    function: &str,
    route: Route,
) -> (ProjectBuildReceipt, Inventory) {
    let (receipt, actual) = observe_actual_case(
        Case {
            name,
            original: original.as_bytes(),
            expected,
        },
        "r06-projection-factory",
    );
    let text = &receipt.entry_source_text;
    assert_eq!(&text[12..], original);
    let [row] = receipt
        .codegen
        .functions
        .iter()
        .filter(|row| {
            row.origin.source_id() == receipt.entry_source
                && row.source.as_ref().is_some_and(|evidence| {
                    evidence.source_unit == receipt.entry_source_unit
                        && evidence.role == ProjectSourceRole::Ordinary
                        && evidence.source_item.source_unit() == receipt.entry_source_unit
                        && evidence.owner_root == evidence.source_item
                        && evidence.owner_span == row.origin
                        && evidence.lowering_span == row.origin
                        && evidence.lambda.is_none()
                })
                && text
                    .get(row.origin.start()..row.origin.end())
                    .is_some_and(|source| source.starts_with(function))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact real Project procedure {function}")
    };
    assert!(!row.synthetic_origin);
    let expected_route = match route {
        Route::Refine => ProjectRoute::Refine,
        Route::Compatibility => ProjectRoute::Compatibility,
        _ => panic!("expected a classified R06 route"),
    };
    assert_eq!(row.route, expected_route, "actual original R06 function");
    assert_eq!(actual.by_id[&physical(row)], route);
    assert!(
        actual
            .by_id
            .values()
            .all(|route| matches!(route, Route::Refine | Route::Compatibility))
    );
    println!("R06 {name} actual emitted routes: {:?}", actual.counts);
    (receipt, actual)
}

#[test]
#[ignore = "D10-R06 exact old prefix source plus minimal executable driver; actual same-object Project"]
fn original_inert_prefix_projection_project() {
    let source = raw(
        ROUTING,
        "fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {",
        "let source = r#\"",
    );
    assert_eq!(source.matches("{ println(label) }").count(), 1);
    assert_eq!(source.matches("fun f(): Unit {").count(), 1);
    let original = source
        .replace("{ println(label) }", "{ println(label) }; break")
        .replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    assert_eq!(original.len(), 327);
    // The old probe had no public main. Keep its exact source and append only
    // a driver, rather than claiming the original was an executable project.
    let driver = format!("{original}\nfun main(): Unit {{ f() }}");
    observe(
        "r06-inert-prefix",
        &driver,
        b"same\n",
        "fun f(): Unit { while (false) {};",
        Route::Refine,
    );
}

#[test]
#[ignore = "D10-R06 exact old one-hop factory source, actual same-object Project"]
fn original_one_hop_factory_project() {
    let source = raw(
        FACTORY,
        "fn factory_array_scalar_value_argument_preserves_only_its_real_shared_loan() {",
        "const SOURCE: &str = r#\"",
    );
    assert_eq!(source.matches("make(7, 8)").count(), 1);
    let original = format!(
        "fun other(): Int = 8\nfun pick(): Int = other()\n{}",
        source.replace("make(7, 8)", "make(7, pick())")
    );
    assert_eq!(original.len(), 435);
    observe(
        "r06-nested-scalar",
        &original,
        b"make\nbetween\nmake\neight\nnine\n",
        "fun f(stop: Boolean): Unit {",
        Route::Refine,
    );
}

#[test]
#[ignore = "D10-R06 retained nonempty literal-false prefix; exact same-object Project observation"]
fn original_nonempty_false_prefix_projection_project() {
    let source = raw(
        ROUTING,
        "fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {",
        "let source = r#\"",
    );
    assert_eq!(source.matches("{ println(label) }").count(), 1);
    assert_eq!(source.matches("fun f(): Unit {").count(), 1);
    let original = source
        .replace("{ println(label) }", "{ println(label) }; break")
        .replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    assert_eq!(original.matches("{}").count(), 1);
    let original = original.replace("{}", r#"{ println("x") }"#);
    assert_eq!(original.len(), 341);
    let driver = format!("{original}\nfun main(): Unit {{ f() }}");
    assert_eq!(driver.len(), 366);
    // Bind the actual source-authored f route to the same object that runs.
    observe(
        "r06-nonempty-false-prefix",
        &driver,
        b"same\n",
        r#"fun f(): Unit { while (false) { println("x") };"#,
        Route::Refine,
    );
}

#[test]
#[ignore = "D10-R06 observed interpolation neighbor with literal-false header; exact same-object Project"]
fn original_interpolated_false_prefix_projection_project() {
    use sha2::{Digest, Sha256};
    let sha = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let source = raw(
        ROUTING,
        "fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {",
        "let source = r#\"",
    );
    assert_eq!(source.matches("{ println(label) }").count(), 1);
    assert_eq!(source.matches("fun f(): Unit {").count(), 1);
    let original = source
        .replace("{ println(label) }", "{ println(label) }; break")
        .replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    assert_eq!(original.matches("{}").count(), 1);
    // Match the actual, newly observed positive CG neighbor exactly; the
    // nonterminating true-header control remains compile-only.
    let original = original.replace("{}", r#"{ println("${1}") }"#);
    assert_eq!(original.len(), 344);
    assert_eq!(
        sha(original.as_bytes()),
        "023899b73e4056a1f5cd24433887a194864d94f41e74a0eae4f5808a10686005"
    );
    let driver = format!("{original}\nfun main(): Unit {{ f() }}");
    assert_eq!(driver.len(), 369);
    assert_eq!(
        sha(driver.as_bytes()),
        "c334afd568c0962f0c79d51686d36ecc99c9310521fc81a6c1f338643110f2cd"
    );
    assert_eq!(
        sha(&[super::HEADER, driver.as_bytes()].concat()),
        "f9fbc621a19600b95e8b193f7b1117c5e780c5699c90ca754bc491b46b953798"
    );
    observe(
        "r06-interpolated-false-prefix",
        &driver,
        b"same\n",
        r#"fun f(): Unit { while (false) { println("${1}") };"#,
        Route::Refine,
    );
}

#[test]
#[ignore = "D10-R06 exact original two-output false prefix; actual same-object Project"]
fn original_two_output_false_prefix_projection_project() {
    use sha2::{Digest, Sha256};
    let sha = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let source = raw(
        ROUTING,
        "fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {",
        "let source = r#\"",
    );
    assert_eq!(source.matches("{ println(label) }").count(), 1);
    assert_eq!(source.matches("fun f(): Unit {").count(), 1);
    let original = source
        .replace("{ println(label) }", "{ println(label) }; break")
        .replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    assert_eq!(original.matches("{}").count(), 1);
    let original = original.replace("{}", r#"{ println("x"); println("y") }"#);
    assert_eq!(original.len(), 355);
    assert_eq!(
        sha(original.as_bytes()),
        "ce373ab033c6f85b301bb80feb01f7bb176e44146c0b1857191da96824b2a002"
    );
    let driver = format!("{original}\nfun main(): Unit {{ f() }}");
    assert_eq!(driver.len(), 380);
    assert_eq!(
        sha(driver.as_bytes()),
        "00220e51d3014b20e84bee6d4f523ef873fae78b2f17498070bcf3e27014c4e9"
    );
    assert_eq!(
        sha(&[super::HEADER, driver.as_bytes()].concat()),
        "53be4169646586583b27cec2872ee4434d160f7bc37b21d3ceda870b0533d32e"
    );
    observe(
        "r06-two-output-false-prefix",
        &driver,
        b"same\n",
        r#"fun f(): Unit { while (false) { println("x"); println("y") };"#,
        Route::Refine,
    );
}

#[test]
#[ignore = "D10-R06 exact original three-output false prefix; actual same-object Project"]
fn original_three_output_false_prefix_projection_project() {
    use sha2::{Digest, Sha256};
    let sha = |bytes: &[u8]| {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let source = raw(
        ROUTING,
        "fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {",
        "let source = r#\"",
    );
    assert_eq!(source.matches("{ println(label) }").count(), 1);
    assert_eq!(source.matches("fun f(): Unit {").count(), 1);
    let original = source
        .replace("{ println(label) }", "{ println(label) }; break")
        .replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    assert_eq!(original.matches("{}").count(), 1);
    let original = original.replace("{}", r#"{ println("x"); println("y"); println("z") }"#);
    assert_eq!(original.len(), 369);
    assert_eq!(
        sha(original.as_bytes()),
        "525b75690789746e94c7a8b97c3556c3553b86e29d19ae48b4014a4794288f43"
    );
    let driver = format!("{original}\nfun main(): Unit {{ f() }}");
    assert_eq!(driver.len(), 394);
    assert_eq!(
        sha(driver.as_bytes()),
        "8c9d0a8d2cbc8b14a494cf367134cd55bd2908ff50e0c5e0cc7a79a4f28187ed"
    );
    assert_eq!(
        sha(&[super::HEADER, driver.as_bytes()].concat()),
        "779c379176fb8f8ae172dabb6db8dea8d17365aaa50c230c075b36a71884c450"
    );
    observe(
        "r06-three-output-false-prefix",
        &driver,
        b"same\n",
        r#"fun f(): Unit { while (false) { println("x"); println("y"); println("z") };"#,
        Route::Refine,
    );
}

#[test]
#[ignore = "D10-R06 exact original fourth-output false prefix; actual same-object Project"]
fn original_four_output_false_prefix_projection_project() {
    use lang_codegen::project_route_observation::IncomingRole;
    use lang_frontend::type_checking::UnitCallableTarget;
    use sha2::{Digest, Sha256};
    use std::collections::{BTreeMap, BTreeSet};

    let sha = |bytes: &[u8]| -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    let source = raw(
        ROUTING,
        "fn array_for_nullable_text_projection_retires_children_before_dropping_the_root() {",
        "let source = r#\"",
    );
    assert_eq!(source.matches("{ println(label) }").count(), 1);
    assert_eq!(source.matches("fun f(): Unit {").count(), 1);
    let original = source
        .replace("{ println(label) }", "{ println(label) }; break")
        .replace("fun f(): Unit {", "fun f(): Unit { while (false) {};");
    assert_eq!(original.matches("{}").count(), 1);
    let previous = original.replace("{}", r#"{ println("x"); println("y"); println("z") }"#);
    // Same exact raw fourth-output CG neighbor, not a new source or a wrapper.
    let original = original.replace(
        "{}",
        r#"{ println("x"); println("y"); println("z"); println("w") }"#,
    );
    assert_eq!(previous.len(), 369);
    assert_eq!(
        sha(previous.as_bytes()),
        "525b75690789746e94c7a8b97c3556c3553b86e29d19ae48b4014a4794288f43"
    );
    assert_eq!(original.replace(r#"; println("w")"#, ""), previous);
    assert_eq!(original.len(), 383);
    assert_eq!(
        sha(original.as_bytes()),
        "cc0495a567efe43c03da2722e3c4d24c8955b3cb8af5ba79f2d0766e41d1882c"
    );
    let driver = format!("{original}\nfun main(): Unit {{ f() }}");
    assert_eq!(driver.len(), 408);
    assert_eq!(
        sha(driver.as_bytes()),
        "0fcc471233e6edf017ad611d869c4af9bc5cf9f0505c3305057d0eebc2674d56"
    );
    assert_eq!(
        sha(&[super::HEADER, driver.as_bytes()].concat()),
        "7d9c3b7319953d91fcb8973d35d00ecd2c206d1d992f8942afc1f3def3aaecde"
    );

    let (receipt, actual) = observe(
        "r06-four-output-false-prefix",
        &driver,
        b"same\n",
        r#"fun f(): Unit { while (false) { println("x"); println("y"); println("z"); println("w") };"#,
        Route::Refine,
    );
    // The measured third-output Project has these four ordinary actors and
    // three direct edges, all Refine. Retain their exact source identities.
    let text = &receipt.entry_source_text;
    let starts = ["fun make(", "fun missing(", "fun f(", "fun main("].map(|marker| {
        assert_eq!(text.matches(marker).count(), 1);
        text.find(marker).unwrap()
    });
    let row = |index: usize| {
        let start = starts[index];
        let boundary = starts.get(index + 1).copied().unwrap_or(text.len());
        let end = start + text[start..boundary].trim_end().len();
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                row.origin.source_id() == receipt.entry_source
                    && row.origin.start() == start
                    && row.origin.end() == end
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored actor for {start}..{end}");
        };
        let source = row.source.as_ref().expect("actual source evidence");
        assert!(!row.synthetic_origin);
        assert_eq!(source.role, ProjectSourceRole::Ordinary);
        assert_eq!(source.source_unit, receipt.entry_source_unit);
        assert_eq!(source.source_item.source_unit(), receipt.entry_source_unit);
        assert_eq!(source.owner_root, source.source_item);
        assert_eq!(source.owner_span, row.origin);
        assert_eq!(source.lowering_span, row.origin);
        assert!(source.lambda.is_none() && source.static_self.is_none());
        assert!(source.type_arguments.is_empty() && source.callable_arguments.is_empty());
        assert!(matches!(
            source.callable,
            UnitCallableTarget::Declaration(_)
        ));
        row
    };
    let [make, missing, f, main] = [row(0), row(1), row(2), row(3)];
    let actors = [make, missing, f, main];
    assert_eq!(
        actors
            .map(physical)
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len(),
        4
    );
    assert_eq!(
        actors
            .map(|row| row.source.as_ref().unwrap().source_token)
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len(),
        4
    );
    assert_eq!(
        actors
            .map(|row| row.source.as_ref().unwrap().callable)
            .into_iter()
            .collect::<BTreeSet<_>>()
            .len(),
        4
    );
    assert_eq!(main.id, receipt.codegen.entry);
    assert_eq!(
        main.source.as_ref().unwrap().callable,
        UnitCallableTarget::Declaration(receipt.entry_declaration)
    );
    for row in actors {
        assert_eq!(row.route, ProjectRoute::Refine);
        assert_eq!(actual.by_id[&physical(row)], Route::Refine);
    }
    assert_eq!(actual.counts, BTreeMap::from([(Route::Refine, 4)]));
    assert!(main.incoming.is_empty());
    for (callee, caller, spelling) in [
        (make, f, "make()"),
        (missing, f, "missing()"),
        (f, main, "f()"),
    ] {
        let [edge] = callee.incoming.as_slice() else {
            panic!("one actual direct dispatch for {spelling}");
        };
        assert_eq!(edge.caller, caller.id);
        assert_eq!(edge.role, IncomingRole::DirectCall);
        assert_eq!(edge.origin.source_id(), receipt.entry_source);
        assert_eq!(&text[edge.origin.start()..edge.origin.end()], spelling);
    }
    assert_ne!(
        make.incoming[0].instruction,
        missing.incoming[0].instruction
    );
}
