//! Original SPEC-0896 generic Equatable conformance, including the concrete
//! String specialization's existing Shared ABI and real comparison.
use super::{SymbolKind, UnitSource, observe};
use crate::{
    native_tests::boxed_enum_tests::unit_source::SourceRejectionKind,
    ssa::{
        model::{EntityId, EntityType, LoanKind, Operation, Origin, SsaTypeKind},
        verify::verify_program,
    },
};

#[test]
fn original_equatable_bound_all_concrete_instances_refine() {
    const SOURCE: &str =
        include_str!("../../../../../../conformance/probes/z29_equatable_bound.ko");
    const NEGATIVE: &str =
        include_str!("../../../../../../conformance/probes/z30_neg_equatable_ordinary_class.ko");
    // An additional independent inequality case checks that the bound-and-ABI
    // trigger does not erase the negation; z29 itself remains byte-exact.
    let unequal = r#"fun <T : Equatable> different(a: T, b: T): Boolean = a != b
fun main(): Unit {
    if (different("left", "right") && !different("same", "same")) { println("ne-bound") }
}
"#;
    for (source, name, count, stdout) in [
        (SOURCE, "same", 3, &b"eq-bound\n"[..]),
        (unequal, "different", 1, &b"ne-bound\n"[..]),
    ] {
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("equatable.ko", source)
            } else {
                UnitSource::analyze("equatable.ko", source)
            }
            .unwrap();
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(source)
            );
            let declaration = unit.declaration(name, SymbolKind::Function);
            let main = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("exact ordinary Unit lowers");
            verify_program(&program).unwrap();
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            let module = program.module(entry.module()).unwrap();
            let origin = Origin::Source(unit.declaration_span(declaration));
            let workers: Vec<_> = module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .collect();
            assert_eq!(workers.len(), count, "actual concrete specializations");
            let mut string_workers = 0;
            for worker in workers {
                let span = worker.origin.span();
                let key = (worker.name.clone(), span.start(), span.end());
                let actual: Vec<_> = routes
                    .iter()
                    .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                    .collect();
                assert_eq!(
                    actual,
                    ["refine"],
                    "all original concrete comparisons must refine: {key:?}"
                );
                let parameters = &worker
                    .block(worker.entry_block().unwrap())
                    .unwrap()
                    .parameters;
                let is_string = parameters.len() == 2
                    && parameters.iter().all(|id| {
                        matches!(worker.entity(*id).unwrap().ty,
                        EntityType::Loan {kind: LoanKind::Shared, target}
                        if module.types.get(target.index()) == Some(&SsaTypeKind::StringOwner))
                    });
                if !is_string {
                    continue;
                }
                string_workers += 1;
                let comparisons: Vec<_> = worker
                    .instructions
                    .iter()
                    .filter_map(|inst| match inst.operation {
                        Operation::StringEqual { left, right } => Some([left, right]),
                        _ => None,
                    })
                    .collect();
                let [operands] = comparisons.as_slice() else {
                    panic!("one actual String equality")
                };
                assert_eq!(parameters.as_slice(), operands.as_slice());
                assert!(parameters.iter().all(|id| matches!(id, EntityId::Loan(_))));
                assert!(!worker.instructions.iter().any(|inst| matches!(
                    inst.operation,
                    Operation::Drop { .. }
                        | Operation::BorrowBegin { .. }
                        | Operation::BorrowEnd { .. }
                        | Operation::StringClone { .. }
                )));
            }
            assert_eq!(
                string_workers, 1,
                "actual concrete String worker selected by Shared ABI"
            );
            assert!(!llvm.is_empty());
            #[cfg(target_os = "macos")]
            if !rooted {
                let directory = crate::native_tests::TestDirectory::create();
                let ir = directory.join("equatable.ll");
                let exe = directory.join("equatable");
                std::fs::write(&ir, &llvm).unwrap();
                let linked = std::process::Command::new(crate::test_support::ir_clang())
                    .arg(&ir)
                    .arg("-o")
                    .arg(&exe)
                    .output()
                    .unwrap();
                assert!(linked.status.success(), "{linked:?}");
                let run = std::process::Command::new(exe).output().unwrap();
                crate::native_tests::boxed_enum_tests::assert_success(&run, stdout);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = stdout;
        }
    }
    let wrong_bound = SOURCE.replacen("value class Point", "class Point", 1);
    assert_ne!(wrong_bound, SOURCE);
    for (source, expected) in [(NEGATIVE, "L0085"), (wrong_bound.as_str(), "L0161")] {
        for rooted in [false, true] {
            let result = if rooted {
                UnitSource::analyze_rooted("equatable-negative.ko", source)
            } else {
                UnitSource::analyze("equatable-negative.ko", source)
            };
            let Err(rejected) = result else {
                panic!("non-Equatable class must not receive an executable Unit")
            };
            assert!(matches!(rejected.kind, SourceRejectionKind::Diagnostics));
            assert!(
                rejected
                    .report
                    .diagnostics
                    .iter()
                    .any(|(_, d)| d.code().to_string() == expected),
                "{:?}",
                rejected.report.diagnostics
            );
        }
    }
}
