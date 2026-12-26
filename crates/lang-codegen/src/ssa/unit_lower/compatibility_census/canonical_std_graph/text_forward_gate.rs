//! Source-qualified diagnostic for the actual canonical forwarder route.
//! Keep the strict Refine/loan oracle separate from this admission evidence.
use super::{ObserveOptions, observe_case};

#[test]
#[ignore = "focused canonical text admission diagnostics (SSA and LLVM only)"]
fn canonical_text_originals_report_visited_route_gates() {
    let targets = [
        ("koven/text/text.ko", 3108, 3187),
        ("koven/text/text.ko", 3189, 3274),
    ];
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
            // Shared tracing authenticates the final emitted identities and
            // records the actual route/visited gates without forcing a family.
            // Do not demand the desired Refine route here: the strict
            // forwarder oracle independently does that.
            assert_eq!(
                crate::ssa::refine::route_gate_trace::observe(&targets, || {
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
                }),
                "ssa-llvm-verified"
            );
        }
    }
}
