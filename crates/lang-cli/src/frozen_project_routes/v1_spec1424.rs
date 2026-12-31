//! D10-R07: exact historical SPEC-1424 original inputs, not the alternate
//! rewrites or a new V1 implementation. The frozen survey source is
//! 1acda016f2784af1ed9c27faf22a32bf3b045143:bench/v1/repro/ (including extended/);
//! stdout is the OUTPUTS row in its bench/v1/repro_cases.py as used by
//! 82d77fc2b:bench/v1-repairs/recheck.py (with its final newline).
//! The old native dual-entry 94 observations remain a distinct denominator.
use super::{Case, HEADER, Route, generated, observe_actual_case, physical};
use lang_codegen::project_route_observation::ProjectSourceRole;
use lang_frontend::type_checking::UnitCallableTarget;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

struct Original {
    name: &'static str,
    raw: &'static [u8],
    expected: &'static [u8],
    raw_sha: &'static str,
    project_sha: &'static str,
    output_sha: &'static str,
    ordinary: &'static [(&'static str, usize, usize)],
    lambdas: &'static [(usize, usize)],
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn observe(original: Original) {
    observe_from(original, "1acda016f2784af1ed9c27faf22a32bf3b045143");
}

fn observe_from(original: Original, source_identity: &str) {
    let source = [HEADER, original.raw].concat();
    assert_eq!(sha(original.raw), original.raw_sha);
    assert_eq!(sha(&source), original.project_sha);
    assert_eq!(sha(original.expected), original.output_sha);
    println!(
        "spec1424-original {} frozen-source={source_identity} raw-sha={} project-sha={} stdout-sha={} source-bytes={} stdout-bytes={}",
        original.name,
        original.raw_sha,
        original.project_sha,
        original.output_sha,
        original.raw.len(),
        original.expected.len()
    );
    let (receipt, inventory) = observe_actual_case(
        Case {
            name: original.name,
            original: original.raw,
            expected: original.expected,
        },
        "spec1424-project",
    );
    assert_eq!(receipt.entry_source_text.as_bytes(), source);
    if original.name == "spec1424-nested-key" {
        assert_eq!(inventory.by_id.len(), 3);
        assert!(
            inventory
                .by_id
                .values()
                .all(|route| *route == Route::Refine),
            "all three actual original actors must use Refine: {:?}",
            inventory.by_id
        );
    }
    let text = &receipt.entry_source_text;
    let mut physical_ids = BTreeSet::new();
    let mut source_tokens = BTreeSet::new();
    for &(marker, start, end) in original.ordinary {
        assert_eq!(text.matches(marker).count(), 1);
        assert_eq!(text.find(marker), Some(start));
        let [row] = receipt
            .codegen
            .functions
            .iter()
            .filter(|row| {
                !row.synthetic_origin
                    && row.origin.source_id() == receipt.entry_source
                    && (row.origin.start(), row.origin.end()) == (start, end)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one authored actual function at {marker}:{start}..{end}");
        };
        assert!(physical_ids.insert(physical(row)));
        if marker == "fun main(" {
            assert_eq!(receipt.codegen.entry, row.id);
        }
        if let Some(evidence) = row.source.as_ref() {
            assert_eq!(evidence.role, ProjectSourceRole::Ordinary);
            assert_eq!(evidence.source_unit, receipt.entry_source_unit);
            assert_eq!(
                evidence.source_item.source_unit(),
                receipt.entry_source_unit
            );
            assert_eq!(evidence.owner_root, evidence.source_item);
            assert_eq!(evidence.owner_span, row.origin);
            assert_eq!(evidence.lowering_span, row.origin);
            assert!(evidence.lambda.is_none());
            assert!(evidence.static_self.is_none());
            assert!(evidence.type_arguments.is_empty() && evidence.callable_arguments.is_empty());
            assert!(matches!(
                evidence.callable,
                UnitCallableTarget::Declaration(_)
            ));
            assert!(source_tokens.insert(evidence.source_token));
        } else {
            // A real emitted row without authenticated event evidence is
            // unknown, not presumed Refine from the anchor or native success.
            assert_eq!(inventory.by_id[&physical(row)], Route::Unclassified);
        }
        println!(
            "spec1424-authored {} {marker:?} {start}..{end} id={:?} route={:?}",
            original.name,
            physical(row),
            inventory.by_id[&physical(row)]
        );
    }
    // Record generated roles only from actual final emission evidence. The
    // common reducer validates registry, lambda and incoming operation source
    // identity (including actual cross-source origins); missing associations
    // are left unclassified. Do not infer a generated function simply from
    // the lexical presence of an inline lambda.
    let mut lambda_links = vec![Vec::new(); original.lambdas.len()];
    for row in &receipt.codegen.functions {
        let Some(evidence) = row.source.as_ref() else {
            continue;
        };
        if !generated(evidence)
            && !matches!(
                evidence.role,
                ProjectSourceRole::ScopedWorker | ProjectSourceRole::OwnedNested
            )
        {
            continue;
        }
        if generated(evidence) && row.incoming.is_empty() {
            assert_eq!(inventory.by_id[&physical(row)], Route::Unclassified);
        }
        if let Some((_, span)) = evidence.lambda.as_ref()
            && span.source_id() == receipt.entry_source
        {
            for (index, &(start, end)) in original.lambdas.iter().enumerate() {
                if (span.start(), span.end()) == (start, end) {
                    lambda_links[index].push(physical(row));
                }
            }
        }
        println!(
            "spec1424-generated {} id={:?} actual-role={:?} source-token={} lambda={:?} incoming={:?} classification={:?}",
            original.name,
            physical(row),
            evidence.role,
            evidence.source_token,
            evidence.lambda,
            row.incoming
                .iter()
                .map(|edge| (
                    edge.caller,
                    edge.instruction,
                    edge.block,
                    edge.role,
                    edge.origin
                ))
                .collect::<Vec<_>>(),
            inventory.by_id[&physical(row)]
        );
    }
    for (&(start, end), links) in original.lambdas.iter().zip(lambda_links) {
        assert!(start < end && end <= text.len());
        assert!(text[start..end].starts_with('{') && text[start..end].ends_with('}'));
        println!(
            "spec1424-lexical-lambda {} {start}..{end} actual-associated={links:?}",
            original.name
        );
    }
    println!(
        "spec1424-observed {} emitted={} routes={:?}; no-route-closure-claim",
        original.name,
        inventory.by_id.len(),
        inventory.counts
    );
}

#[test]
#[ignore = "D10-R07 SPEC-1424 frozen borrowed_return same-object actual route observation"]
fn frozen_borrowed_return_actual_project_routes() {
    observe(Original {
        name: "spec1424-borrowed-return",
        raw: include_bytes!("v1_spec1424/borrowed_return.ko.in"),
        expected: b"found\n",
        raw_sha: "4729f6902fb8abd9c62d77ef9dc2f310fb2b8dbc5af9f7f0f5fb7aabe799761e",
        project_sha: "34a0c832ab89ff681389d9f5a63db44f73d61d730e0620db1498127caf11b405",
        output_sha: "b47fd07588a2c2dfc9dbefdbcc6de44d91ccdd2bdec48f75cb1ae071e7dea8bf",
        ordinary: &[("fun matches(", 52, 208), ("fun main(", 209, 307)],
        lambdas: &[],
    });
}

#[test]
#[ignore = "D10-R07 SPEC-1424 frozen map_field_read same-object actual route observation"]
fn frozen_map_field_read_actual_project_routes() {
    observe(Original {
        name: "spec1424-map-field-read",
        raw: include_bytes!("v1_spec1424/map_field_read.ko.in"),
        expected: b"7\n",
        raw_sha: "3a6821319b12283d2a869fe68d97e095f633d2f15db60df2e12fc2ab494f9030",
        project_sha: "b725e26443550d2572be7cc0d8c11747dd5b64cf8f4354dd01d0dd51f7fc4736",
        output_sha: "10159baf262b43a92d95db59dae1f72c645127301661e0a3ce4e38b295a97c58",
        ordinary: &[("fun total(", 62, 123), ("fun main(", 124, 294)],
        lambdas: &[],
    });
}

#[test]
#[ignore = "D10-R07 SPEC-1424 frozen nested_builder same-object actual generated route observation"]
fn frozen_nested_builder_actual_project_routes() {
    observe(Original {
        name: "spec1424-nested-builder",
        raw: include_bytes!("v1_spec1424/nested_builder.ko.in"),
        expected: b"2\n",
        raw_sha: "e5ae778dfde2262ba0e12c5e8a2afcb2efc0f866b05ac4dbba73587bdcde4338",
        project_sha: "e3e8a741fe56bb5d648cf218dfae2257f40129c4998c4cd319c3dc4c416f84cf",
        output_sha: "53c234e5e8472b6ac51c1ae1cab3fe06fad053beb8ebfd8977b010655bfdd3c3",
        ordinary: &[("fun main(", 32, 172)],
        lambdas: &[(75, 169), (120, 134)],
    });
}

// Exact frozen bench/v1/repro/extended/nested_key.ko; no alternative source or output.
#[test]
#[ignore = "D10-R07 SPEC-1424 frozen nested_key strict same-object Refine routing"]
fn frozen_nested_key_actual_project_routes() {
    observe(Original {
        name: "spec1424-nested-key",
        raw: include_bytes!("v1_spec1424/nested_key.ko.in"),
        expected: b"A\n",
        raw_sha: "5dd346ce58b21638b51f84398821bd608d173376724e5e34b7d02f41cbaef021",
        project_sha: "27dd4a614f697fb7fb1c387897412258b4d3fdcd9ca33a3df4f18912ba7af62e",
        output_sha: "06f961b802bc46ee168555f066d28f4f0e9afdf3f88174c1ee6f9de004fc30a0",
        ordinary: &[
            ("fun read(", 83, 125),
            ("fun show(", 126, 171),
            ("fun main(", 173, 251),
        ],
        lambdas: &[],
    });
}

// Exact adjacent program already covered by the CG gate-only control in
// spec1424_nested_key::expression_field_output_adjacent_sources_do_not_use_the_new_lane.
// It differs from the frozen original only by the two authored parentheses.
// This is an ordinary same-object Project observation, not a strict Refine
// expectation: an old Compatibility observation is not a current route result.
#[test]
#[ignore = "D10-R07 existing parenthesized nested_key neighbor actual Project route observation"]
fn frozen_nested_key_parenthesized_adjacent_actual_project_routes() {
    let raw = include_bytes!("v1_spec1424/nested_key_parenthesized.ko.in");
    let original = std::str::from_utf8(include_bytes!("v1_spec1424/nested_key.ko.in")).unwrap();
    assert_eq!(original.matches("println(p.value)").count(), 1);
    assert_eq!(
        raw.as_slice(),
        original
            .replace("println(p.value)", "println((p.value))")
            .as_bytes()
    );
    observe_from(
        Original {
            name: "spec1424-nested-key-parenthesized-adjacent",
            raw,
            expected: b"A\n",
            raw_sha: "90121ea99d9348cb59d809161ed19085ca9f44b5103bcf226147b51dd33c572e",
            project_sha: "ac9c934833329a93d65677f653b46cb90563474081724d67099f984a63bfabfd",
            output_sha: "06f961b802bc46ee168555f066d28f4f0e9afdf3f88174c1ee6f9de004fc30a0",
            ordinary: &[
                ("fun read(", 83, 127),
                ("fun show(", 128, 173),
                ("fun main(", 175, 253),
            ],
            lambdas: &[],
        },
        "existing CG parenthesized nested_key adjacent source",
    );
}

// Exact historical SPEC-1424 extended/loop_list.ko, not the explicit-own alternative.
// The historical OUTPUTS row expects 4; only actual emitted route evidence
// from the ordinary Project object may establish its current route.
#[test]
#[ignore = "D10-R07 SPEC-1424 frozen loop_list same-object actual route observation"]
fn frozen_loop_list_actual_project_routes() {
    observe(Original {
        name: "spec1424-loop-list",
        raw: include_bytes!("v1_spec1424/loop_list.ko.in"),
        expected: b"4\n",
        raw_sha: "1ace623686228de060625a9a2399818df39bda0d316ea2e314b6d989e6d1339b",
        project_sha: "44c4ca30a3e694da682a23cc911e824866af1ad389c3a05f3d4017fcb7a73abc",
        output_sha: "7de1555df0c2700329e815b93b32c571c3ea54dc967b89e81ab73b9972b72d1d",
        ordinary: &[("fun main(", 12, 265)],
        lambdas: &[],
    });
}

// Exact historical SPEC-1424 extended/borrow_try.ko, distinct from the later
// SPEC-1501 clox probe. Preserve the original Result-returning entry.
#[test]
#[ignore = "D10-R07 SPEC-1424 frozen borrow_try same-object actual route observation"]
fn frozen_borrow_try_actual_project_routes() {
    observe(Original {
        name: "spec1424-borrow-try",
        raw: include_bytes!("v1_spec1424/borrow_try.ko.in"),
        expected: b"hi\n",
        raw_sha: "c8cc794517c6225ec91ffcaee2dc2b11302fd9818d74c8dec9fc3027edb777de",
        project_sha: "9d951638bcb5ff8b988db449d1c04d4047d6b719b4c7a8540a1630b0086c2db6",
        output_sha: "98ea6e4f216f2fb4b69fff9b3a44842c38686ca685f3f55dc48c5d3fb1107be4",
        ordinary: &[("fun main(", 78, 285)],
        lambdas: &[],
    });
}

// Exact historical SPEC-1424 builder_capture.ko (outside extended/).
// Record the actual generated roles, never infer them from this lexical lambda.
#[test]
#[ignore = "D10-R07 SPEC-1424 frozen builder_capture same-object actual route observation"]
fn frozen_builder_capture_actual_project_routes() {
    observe(Original {
        name: "spec1424-builder-capture",
        raw: include_bytes!("v1_spec1424/builder_capture.ko.in"),
        expected: b"012\n",
        raw_sha: "261bbaf333105b68fd81317f380148c4c014311fe93cf79df6a89b5573bcb1f1",
        project_sha: "c78b3b3ea45c61a8c7e43d7f1ce6065cf850df7ec446afb7e11155a31802bd58",
        output_sha: "bc3a6e9e858c0c5c4f89024275860e99135bb80c15203759feb68914b2eabd7a",
        ordinary: &[("fun main(", 32, 184)],
        lambdas: &[(89, 181)],
    });
}
