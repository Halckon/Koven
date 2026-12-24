//! Per-check deterministic work observations, private to unit tests.
use std::{cell::RefCell, fmt::Write};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Counts {
    pub(super) sites: usize,
    pub(super) bodies: usize,
    pub(super) statements: usize,
}

thread_local! {
    static COUNTS: RefCell<Option<Vec<Counts>>> = const { RefCell::new(None) };
}

pub(super) fn record(work: Counts) {
    COUNTS.with(|counts| {
        if let Some(rows) = counts.borrow_mut().as_mut() {
            rows.push(work);
        }
    });
}

fn measure<T>(lower: impl FnOnce() -> T) -> (T, Vec<Counts>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTS.with(|counts| *counts.borrow_mut() = None);
        }
    }
    COUNTS.with(|counts| assert!(counts.replace(Some(Vec::new())).is_none()));
    let _reset = Reset;
    let result = lower();
    (
        result,
        COUNTS.with(|counts| counts.borrow_mut().take().unwrap()),
    )
}

fn source_with_prefix(prefix: &str, definitions: &str) -> String {
    let existing = include_str!("../../../../refine_subset_tests/scalar/read_then_clear.rs");
    let raw = existing
        .split_once(concat!("const FRESH_GUARD_SOURCE: &str = r#", "\""))
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(raw.matches("            if (x != null)").count(), 1);
    format!(
        "{definitions}\n{}",
        raw.replace(
            "            if (x != null)",
            &format!("{prefix}            if (x != null)")
        )
    )
}

#[test]
fn repeated_static_output_authenticates_each_site_but_checks_each_body_once_per_budget() {
    use crate::{
        native_tests::boxed_enum_tests::unit_source::UnitSource,
        ssa::{
            model::{Operation, Origin},
            refine::observe_routing,
        },
    };
    use lang_frontend::name_resolution::SymbolKind;

    let lower = |source: &str, expected_refine: bool, n: Option<usize>| {
        let unit = UnitSource::analyze("static-output-work.ko", source).unwrap();
        unit.assert_frontend_clean();
        let declaration = |name| unit.declaration(name, SymbolKind::Function);
        let ((result, routes), work) =
            measure(|| observe_routing(|| unit.lower_entry(declaration("main"))));
        let (program, entry) =
            result.expect("legal source, even when the bounded proof is rejected");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let module = program.module(entry.module()).unwrap();
        let emitted = |name| {
            let origin = Origin::Source(unit.declaration_span(declaration(name)));
            let [function] = module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source-qualified function: {name}");
            };
            function
        };
        let caller = emitted("f");
        assert_eq!(routes.contains(&caller.name), expected_refine, "{routes:?}");
        assert!(!work.is_empty(), "the real closed-output check ran");
        if let Some(n) = n {
            for row in &work {
                assert_eq!(
                    *row,
                    Counts {
                        sites: 2 * n,
                        bodies: 2,
                        statements: 2 * n
                    }
                );
            }
            let checkpoint = emitted("checkpoint");
            let hidden = emitted("hidden");
            // Every emitted call has its authored source location and exact
            // dispatch target. Memo hits cannot replace or skip call sites.
            for (function, target, spelling) in [
                (caller, checkpoint, "checkpoint()"),
                (checkpoint, hidden, "hidden()"),
            ] {
                let sites: Vec<_> = function.instructions.iter().filter(|inst| matches!(inst.operation, Operation::DirectCall { callee, .. } if callee == target.id)).map(|inst| inst.origin.span()).collect();
                assert_eq!(sites.len(), n);
                let starts: Vec<_> = sites
                    .iter()
                    .map(|span| {
                        assert_eq!(unit.sources().slice(*span), Ok(spelling));
                        span.start()
                    })
                    .collect();
                assert!(
                    starts.windows(2).all(|pair| pair[0] < pair[1]),
                    "each authored call is emitted once, in source order"
                );
            }
        }
        work
    };
    for n in [4, 16] {
        let mut definitions = String::from("fun hidden(): Unit {\n");
        let mut prefix = String::new();
        for _ in 0..n {
            writeln!(definitions, "    println(\"between\")").unwrap();
        }
        definitions += "}\nfun checkpoint(): Unit {\n";
        for _ in 0..n {
            writeln!(definitions, "    hidden()").unwrap();
            writeln!(prefix, "            checkpoint()").unwrap();
        }
        definitions += "}\n";
        let source = source_with_prefix(&prefix, &definitions);
        lower(&source, true, Some(n));
    }

    // First certify hidden with allowance 1, then ask for the *same frozen
    // body* below checkpoint with allowance 0. Its leaf call must be rejected.
    let deeper = source_with_prefix(
        "            hidden()\n            checkpoint()\n",
        "fun leaf(): Unit { println(\"between\") }\nfun hidden(): Unit { leaf() }\nfun checkpoint(): Unit { hidden() }",
    );
    let rejected = lower(&deeper, false, None);
    assert!(
        rejected.iter().any(|row| row.bodies >= 4),
        "distinct remaining allowance must recheck the body: {rejected:?}"
    );
}
