//! Separate post-#995 Project route observations. The V1 native sources and
//! output oracles are reused verbatim; this is not another V1 native test run.
use super::{Case, HEADER, observe_actual_case, physical};
use sha2::{Digest, Sha256};

const CURSOR: &str = include_str!("../../tests/borrow_cursor_cli.rs");
const RETURNED: &str = include_str!("../../tests/native_cli/returned_closure_drop.rs");
const RESULT: &str = include_str!("../../tests/native_cli/result_function_payload.rs");
const FIELD: &str = include_str!("../../tests/native_cli/element_fields.rs");
const WHEN: &str = include_str!("../../tests/native_cli/when_sequential_membership.rs");

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn raw(source: &str) -> (&str, &str) {
    source
        .split_once("r#\"")
        .unwrap()
        .1
        .split_once("\"#")
        .unwrap()
}

fn test_body<'a>(source: &'a str, name: &str) -> &'a str {
    let marker = format!("fn {name}() {{");
    assert_eq!(source.matches(marker.as_str()).count(), 1);
    source.split_once(marker.as_str()).unwrap().1
}

fn helper<'a>(source: &'a str, name: &str) -> &'a str {
    let marker = format!("const {name}: &str = ");
    assert_eq!(source.matches(marker.as_str()).count(), 1);
    raw(source.split_once(marker.as_str()).unwrap().1).0
}

// The selected byte-string oracles contain only JSON-compatible escapes.
// Exact expected hashes below make an extraction drift fail before building.
fn byte_oracle(tail: &str) -> String {
    let token = tail.split_once("b\"").unwrap().1;
    let end = token.find('"').unwrap();
    serde_json::from_str(&format!("\"{}\"", &token[..end])).unwrap()
}

fn cursor_oracle(tail: &str) -> String {
    let lines = tail
        .split_once("run_koven(source).lines().collect::<Vec<_>>(),")
        .unwrap()
        .1
        .split_once('[')
        .unwrap()
        .1
        .split_once(']')
        .unwrap()
        .0;
    // Original compares lines; all output is printed by println. Preserve the
    // existing line text, and require the actual final newline as well.
    let mut expected = String::new();
    for line in lines.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let text: String = serde_json::from_str(line.strip_suffix(',').unwrap()).unwrap();
        expected.push_str(&text);
        expected.push('\n');
    }
    expected
}

struct Original<'a> {
    name: &'static str,
    file: &'a str,
    test: &'static str,
    helper: Option<&'static str>,
    line_oracle: bool,
    source_sha: &'static str,
    project_sha: &'static str,
    output_sha: &'static str,
    anchors: &'static [&'static str],
}

fn observe(original: Original<'_>) {
    observe_with_prefix(original, "");
}

fn observe_with_prefix(original: Original<'_>, prefix: &str) {
    let (body, tail) = raw(test_body(original.file, original.test));
    let source = format!(
        "{prefix}{}{body}",
        original
            .helper
            .map_or("", |name| helper(original.file, name))
    );
    let expected = if original.line_oracle {
        cursor_oracle(tail)
    } else {
        byte_oracle(tail)
    };
    assert_eq!(sha(source.as_bytes()), original.source_sha);
    assert_eq!(
        sha(&[HEADER, source.as_bytes()].concat()),
        original.project_sha
    );
    assert_eq!(sha(expected.as_bytes()), original.output_sha);
    println!(
        "v1-batch27-input {} test={} source-sha256={} project-sha256={} output-sha256={} source-bytes={} expected-bytes={}",
        original.name,
        original.test,
        original.source_sha,
        original.project_sha,
        original.output_sha,
        source.len(),
        expected.len()
    );
    let (receipt, inventory) = observe_actual_case(
        Case {
            name: original.name,
            original: source.as_bytes(),
            expected: expected.as_bytes(),
        },
        "v1-batch27-project",
    );
    let authored = receipt.entry_source_text.as_str();
    // Confirm the actual emitted functions for the selected feature, not
    // merely a successful main or a function name. Missing event evidence
    // stays unclassified in the common same-object reducer.
    for &anchor in original.anchors {
        assert_eq!(authored.matches(anchor).count(), 1);
        let start = authored.find(anchor).unwrap();
        let matching = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == receipt.entry_source
                    && row.origin.start() == start
                    && row.origin.end() >= start + anchor.len()
            })
            .collect::<Vec<_>>();
        assert!(!matching.is_empty(), "no actual emission for {anchor}");
        for row in matching {
            println!(
                "v1-batch27-anchor {} anchor={anchor:?} id={:?} classified={:?}",
                original.name,
                physical(row),
                inventory.by_id[&physical(row)]
            );
        }
    }
    // Diagnostic observation: actual Compatibility, legacy and unknown
    // routes are results, not inferred Refine or an acceptance claim.
    println!(
        "v1-batch27-observed {} emitted={} routes={:?} no-route-closure-claim",
        original.name,
        inventory.by_id.len(),
        inventory.counts
    );
}

#[test]
#[ignore = "future #995 same-object Project route observation, not frozen13"]
fn cursor_cfg() {
    observe(Original {
        name: "v1-spec1381-cursor-cfg",
        file: CURSOR,
        test: "linked_lists_are_walked_without_copies_and_dropped_once",
        helper: None,
        line_oracle: true,
        source_sha: "2529e64f222b5f16f8338362e22874bd4d85099e782e70b22c5ea60d1cd30efa",
        project_sha: "aa3823b693c7d2f3fb8d2ab2e4783ff23050434eff82f0f817105312264c9b21",
        output_sha: "0aae231750bb08190ef90bbe21ac56e82471fa461ee3410f4ec2590359db94b6",
        anchors: &["fun sum(", "fun count(", "fun find(", "fun firstAbove("],
    });
}

#[test]
#[ignore = "future #995 same-object Project route observation, not frozen13"]
fn returned_closure_scope() {
    observe(Original {
        name: "v1-spec1391-returned-closure-scope",
        file: RETURNED,
        test: "exits_loops_and_replacement_release_the_resource_once",
        helper: Some("RESOURCE"),
        line_oracle: false,
        source_sha: "1c5be24f7e276e386015603908c928f3babe2110258d4a8fc1848ef55a2cf49d",
        project_sha: "e7502d1876be8fd0ac48a1d2284bb7ead18e9d8a5ac41eb9132ce643df6060ec",
        output_sha: "25be047abfb150dce049f7d0008effc78068d3c8a9e6f7d95cd8f8e7995afc98",
        anchors: &["fun make(", "fun early("],
    });
}

#[test]
#[ignore = "future #995 same-object Project route observation, not frozen13"]
fn stored_result_callback() {
    observe(Original {
        name: "v1-spec1383-stored-result-callback",
        file: RESULT,
        test: "stored_closures_propagate_on_both_sides",
        helper: None,
        line_oracle: false,
        source_sha: "6e16a42a42dae2a2a9aba70e479a9a16bee4f2923a77df1007f0f7056df49b85",
        project_sha: "74e002121e9e8e09c44e1ed14bbf68a561ff550c5c9902375b747a7d37951fb2",
        output_sha: "63413e9519b96799ef8eefbd959238c57b4349062ac171fd04f3fc2eaef98452",
        anchors: &["fun make(", "fun use("],
    });
}

#[test]
#[ignore = "future #995 same-object Project route observation, not frozen13"]
fn element_field_replacement() {
    observe(Original {
        name: "v1-spec1380-element-field-replacement",
        file: FIELD,
        test: "element_fields_are_written_in_place",
        helper: Some("HELPERS"),
        line_oracle: false,
        source_sha: "07a29c60b6a5b63e8359331ff0f8adcb70c36555e4d4599d297fc36866b4c2a3",
        project_sha: "55fc6f73c2b55075ceb74505507c9231a373551ad8b0f966658a542af0f3ebe8",
        output_sha: "8b87e1d5baf94c59c914a716e855ede0fa7567a97506ed4a573d86ce191e38b0",
        anchors: &["fun rename(", "fun say("],
    });
}

#[test]
#[ignore = "future #995 same-object Project route observation, not frozen13"]
fn sequential_when_early_return() {
    observe(Original {
        name: "v1-spec0981-sequential-when-early-return",
        file: WHEN,
        test: "containers_are_evaluated_lazily_in_source_order",
        helper: None,
        line_oracle: false,
        source_sha: "2d39b6b116ba7c080aa80a0d55fe89bd4d3217fd62812d9912e02274b0e19259",
        project_sha: "671236412f82ec8c48610de8a67deddbf41efeaa48ed31348b74191a46f9bdfc",
        output_sha: "589c5f468eec5fa44ac0a69f7be3b577ac8807c3d857b703040fa90b913d6412",
        anchors: &["fun select(", "fun early(", "fun mk("],
    });
}

// Four independent SPEC-1391 combinations. These are not the previous
// lexical exit/loop/replacement case and do not repeat that build.
#[test]
#[ignore = "future #995 adjacent actual Project route observation"]
fn closure_selected_factory_arms() {
    observe(Original {
        name: "v1-spec1391-selected-factory-arms",
        file: RETURNED,
        test: "a_selected_unknown_closure_keeps_its_resource",
        helper: Some("RESOURCE"),
        line_oracle: false,
        source_sha: "d560a94a9b4f3d761fa87e1d3e9fd5d14b72126edd78d0780f9084f416afc4e7",
        project_sha: "6b0ae04614cedeae1f20730d439c24ebfb5df676e96310b2f440b0c37fed24dd",
        output_sha: "66b098be8a1aa86dcd247d673b00bef802907db346bfede00d020e00c2ac56e5",
        anchors: &["fun make(", "fun pick("],
    });
}

#[test]
#[ignore = "future #995 adjacent actual Project route observation"]
fn closure_known_selection_beside_factory() {
    observe(Original {
        name: "v1-spec1391-known-selection-beside-factory",
        file: RETURNED,
        test: "a_selection_of_known_local_closures_still_compiles_beside_a_resource_closure",
        helper: Some("RESOURCE"),
        line_oracle: false,
        source_sha: "da93d090642a44d875be29df8bfb991f22f03050ef55dddb8ffea4b8ce1d85a1",
        project_sha: "3923a9c85e77c827d303bb1a6d3df650e4aefa0391f490d5576eedc94fa26d06",
        output_sha: "cff4a27ad1bfb0b79c207143f7c9e46cb2a83adc2b47e3b0cf21c06304a9ffc9",
        anchors: &["fun make(", "fun emit(", "fun invoke(", "fun probe("],
    });
}

#[test]
#[ignore = "future #995 adjacent actual Project route observation"]
fn closure_captures_result_with_inner_closure() {
    observe(Original {
        name: "v1-spec1391-captured-result-inner-closure",
        file: RETURNED,
        test: "a_lambda_owning_a_result_keeps_the_inner_closure_resource",
        helper: Some("RESOURCE"),
        line_oracle: false,
        source_sha: "5483acde2207709170db5e6cc448b072dc04cac3cacee3c935104b892216d125",
        project_sha: "0dd50d4d5b92b7b35130bd0bcae2ababbf51486aceb88cd323122ccdb9389246",
        output_sha: "7ab68478b9e50c35b4cf98457a201dbef209e54d42d383da0e2d3fa7405902ca",
        anchors: &["fun load(", "fun read("],
    });
}

#[test]
#[ignore = "future #995 adjacent actual Project route observation"]
fn closure_phantom_parameter_receiver_control() {
    // The original native fixture prepends an import before RESOURCE; keep
    // that exact format prefix. No live closure is assumed to be emitted:
    // this is a negative lifetime-effect control with a legal native result.
    let test = "a_phantom_callback_parameter_does_not_keep_a_receiver_open";
    let format = test_body(RETURNED, test)
        .split_once("format!(\n            \"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let prefix: String = serde_json::from_str(&format!(
        "\"{}\"",
        format.strip_suffix("{RESOURCE}{}").unwrap()
    ))
    .unwrap();
    observe_with_prefix(
        Original {
            name: "v1-spec1391-phantom-parameter-receiver-control",
            file: RETURNED,
            test,
            helper: Some("RESOURCE"),
            line_oracle: false,
            source_sha: "cce1f5712fa67055ea540c83e7680771db6e169564b8fd24132bf0f904a2fecf",
            project_sha: "e5fcfb1588d6106fefbca6102383217137d8dfb454112c1687d17a964f2cb7e8",
            output_sha: "2ed27c1421e6928dbe13dbfdb5c59e1045b30341fe7ebe05700006bc5ac572c0",
            anchors: &["fun main("],
        },
        &prefix,
    );
}

// Three independent SPEC-1382 positive Project cases; none is the prior
// callback-payload, element-field, or closure-lifetime observation.
const HANDLES: &str = include_str!("../../tests/native_cli/result_closed_payload.rs");

#[test]
#[ignore = "future #995 owned-handle actual Project route observation"]
fn handles_box_success_and_error_propagation() {
    observe(Original {
        name: "v1-spec1382-box-success-error-propagation",
        file: HANDLES,
        test: "a_propagated_box_releases_its_content_once",
        helper: None,
        line_oracle: false,
        source_sha: "d3bf45f3f8bef57ddd13ebee4ddf10e5cbcc5bb8b74ba6f72511a5b378938558",
        project_sha: "e0820d7b5f9ffe9c86c721f513084c7678f45bd27d4a334f8241fe6a4c07131e",
        output_sha: "54704ed0f280e01ff17d1eb4508fecf16a58a8cffb734bd3c76d465c33239fe4",
        anchors: &[
            "fun load(",
            "fun relay(",
            "fun success(",
            "fun fail(",
            "fun error(",
        ],
    });
}

#[test]
#[ignore = "future #995 owned-handle actual Project route observation"]
fn handles_error_rc_shared_and_sole_retirement() {
    observe(Original {
        name: "v1-spec1382-error-rc-shared-sole-retirement",
        file: HANDLES,
        test: "a_propagated_error_rc_keeps_one_count",
        helper: None,
        line_oracle: false,
        source_sha: "5aacaf43492bbcba4ea74f6709d3ae76aefa61533949f03fa4bcef0cedd33598",
        project_sha: "83b9f940ed1538df06e57359683e03b0d60bbad4ac9c6ec6c0a7361c1db67ad1",
        output_sha: "e55c33d95b76c2f36df67139153f02dc21cdd7c0e79ea47acceaedd54e55ac91",
        anchors: &["fun load(", "fun relay(", "fun only("],
    });
}

#[test]
#[ignore = "future #995 owned-handle actual Project route observation"]
fn handles_box_borrow_through_nested_owners() {
    observe(Original {
        name: "v1-spec1382-box-borrow-nested-owners",
        file: HANDLES,
        test: "a_box_inside_another_owner_is_read_and_lent_in_place",
        helper: None,
        line_oracle: false,
        source_sha: "cbb808689b1c2f2c420744c352f7d0afaabc54642a81560422ed5597b51c4a25",
        project_sha: "b3df078d551cce130d370d9563ffd9cbf2ac891cb461feea956a9033ff80a780",
        output_sha: "5e98acfa2fd38d19d18ef40aa3e4f87535ece621f08094e7133d44870e03126e",
        anchors: &[
            "fun show(",
            "fun find(",
            "fun load(",
            "fun optional(",
            "fun result(",
        ],
    });
}

// Additional existing native positives; this records their actual default
// Project route without repeating the previously selected early/loop case
// or the single-resource Result propagation source.
#[test]
#[ignore = "future #995 returned-closure unused-resource same-object Project observation"]
fn closure_unused_returned_owner_stays_lexical() {
    observe(Original {
        name: "v1-spec1391-unused-returned-owner-lexical",
        file: RETURNED,
        test: "a_returned_closure_keeps_its_resource_until_the_scope_ends",
        helper: Some("RESOURCE"),
        line_oracle: false,
        source_sha: "19d0604327702273b5e4e74da4534fdc264b58558d51d2583e6e111bee51a724",
        project_sha: "14b879db81ee9a307850a28738962eafef0d05cb82e4bed4f8d34e9018221ce4",
        output_sha: "f731c6aaf385ea4b4254897e6997076411f9ef399078c21b8fe5e130b7a06d36",
        anchors: &["fun make(", "fun main("],
    });
}

#[test]
#[ignore = "future #995 multi-capture Result same-object Project observation"]
fn stored_result_three_owned_captures_with_repeated_arguments() {
    // The existing observe helper extracts the first exact native fixture:
    // String + List + Rc<D>, two calls per live result and last-reference drop.
    observe(Original {
        name: "v1-spec1383-stored-result-three-owned-captures",
        file: RESULT,
        test: "stored_functions_take_parameters_and_captures",
        helper: None,
        line_oracle: false,
        source_sha: "4af647f977a0dda4264e4ebde3ba15b4eba78e669fb2ed197791a29bfaaee9ae",
        project_sha: "b1f0ed3f344b122885df0163604deb1e0d05e87ffc6e3f5dcf6ebff5a4c1e497",
        output_sha: "436e49d354ec4a534e17aacb2130883493903badc2eebef6bea5c1fd6b558442",
        anchors: &["fun make(", "fun use("],
    });
}
