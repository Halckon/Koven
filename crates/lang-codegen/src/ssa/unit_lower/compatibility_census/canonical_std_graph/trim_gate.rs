//! Focused ordinary route/admission diagnosis for real standard trim helpers.
use super::*;

#[test]
#[ignore = "focused canonical trim admission diagnostics (SSA and LLVM only)"]
fn canonical_trim_originals_report_visited_subset_gates() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    for relative in [
        "probes/z31_text_search_trim.ko",
        "programs/text_pipeline_v2/main.ko",
    ] {
        let file = corpus.join(relative);
        let original = std::fs::read_to_string(&file).unwrap();
        let single_path = file.file_name().unwrap().to_str().unwrap();
        let project = format!("package app\n{original}");
        for (layout, root, path, text) in [
            (
                "single-like graph",
                "single",
                single_path,
                original.as_str(),
            ),
            (
                "Project-like source/graph",
                "src",
                "app/main.ko",
                project.as_str(),
            ),
        ] {
            // The shared canonical graph verifies final ordinary SSA and LLVM,
            // reports source-qualified routes, and never forces a family.
            // Both target source identities must now actually route through Refine.
            // Trace records the same visited decisions, never forces a route.
            assert_eq!(
                crate::ssa::refine::route_gate_trace::observe_refine(
                    &[
                        ("koven/text/text.ko", 4777, 5033),
                        ("koven/text/text.ko", 5138, 5477)
                    ],
                    || observe_case(
                        relative,
                        layout,
                        root,
                        path,
                        text,
                        ObserveOptions {
                            negative: false,
                            require_net_guards: false,
                            strict_text_forwarding: false,
                        },
                    )
                ),
                "ssa-llvm-verified"
            );
        }
    }
}

#[test]
fn shared_string_scalar_loop_rejects_consuming_its_borrowed_formal() {
    use crate::native_tests::boxed_enum_tests::unit_source::{SourceRejectionKind, UnitSource};
    let source = r#"fun consume(own text: String, position: Int): Int = position
fun scan(text: String, limit: Int): Int {
    var cursor = 0
    while (cursor < limit) {
        cursor = consume(text, cursor)
    }
    return cursor
}
"#;
    for rooted in [false, true] {
        let result = if rooted {
            UnitSource::analyze_rooted("trim-loop-negative.ko", source)
        } else {
            UnitSource::analyze("trim-loop-negative.ko", source)
        };
        let Err(rejected) = result else {
            panic!("borrowed String cannot be consumed in a scalar loop");
        };
        assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(_, d)| d.code().to_string() == "L0133"),
            "{:?}",
            rejected.report.diagnostics
        );
    }
}

#[test]
#[ignore = "focused canonical trim inner admission diagnostics (SSA and LLVM only)"]
fn canonical_trim_originals_report_visited_inner_gates() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    for relative in [
        "probes/z31_text_search_trim.ko",
        "programs/text_pipeline_v2/main.ko",
    ] {
        let file = corpus.join(relative);
        let original = std::fs::read_to_string(&file).unwrap();
        let single_path = file.file_name().unwrap().to_str().unwrap();
        let project = format!("package app\n{original}");
        for (layout, root, path, text) in [
            (
                "single-like graph",
                "single",
                single_path,
                original.as_str(),
            ),
            (
                "Project-like source/graph",
                "src",
                "app/main.ko",
                project.as_str(),
            ),
        ] {
            // The shared canonical graph verifies final ordinary SSA and LLVM,
            // reports source-qualified routes, and never forces a family.
            // Observe actual inner gates without requiring Refine; strict route
            // acceptance remains a separate unchanged selector.
            assert_eq!(
                crate::ssa::refine::observe_trim_inner(|| {
                    crate::ssa::refine::route_gate_trace::observe(
                        &[
                            ("koven/text/text.ko", 4777, 5033),
                            ("koven/text/text.ko", 5138, 5477),
                        ],
                        || {
                            observe_case(
                                relative,
                                layout,
                                root,
                                path,
                                text,
                                ObserveOptions {
                                    negative: false,
                                    require_net_guards: false,
                                    strict_text_forwarding: false,
                                },
                            )
                        },
                    )
                }),
                "ssa-llvm-verified"
            );
        }
    }
}
