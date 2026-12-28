//! R05-B exact literal prefix before the existing named formal bijection.
use super::{Case, original};
use crate::ssa::{
    model::{EntityId, LoanKind, Operation, Origin, TerminatorKind},
    unit_lower::compatibility_census::named_output_middle::operations,
};
use lang_frontend::name_resolution::SymbolKind;

#[test]
#[ignore = "D10 R05-B two and three exact original physical Refine"]
fn original_named_owner_prefixes_refine_exact_lexical_and_formal_delivery() {
    for (case, arity) in [
        (
            Case {
                name: "two-owners-prefix",
                selector: "ordinary_two_owned_class_arguments_keep_lexical_moves_and_formal_abi_separate",
                replace: "sink(right = b, left = a)",
                replacement: r#"println("prefix"); sink(right = b, left = a)"#,
                expected_bytes: 261,
                direct: &["sink"],
            },
            2,
        ),
        (
            Case {
                name: "three-owners-prefix",
                selector: "ordinary_three_owned_class_arguments_normalize_lexical_moves_and_formal_abi",
                replace: "sink(right = c, left = a, middle = b)",
                replacement: r#"println("prefix"); sink(right = c, left = a, middle = b)"#,
                expected_bytes: 363,
                direct: &["sink"],
            },
            3,
        ),
    ] {
        let source = original(&case);
        for analyze in [
            super::UnitSource::analyze_rooted,
            super::UnitSource::analyze,
        ] {
            let unit = analyze("p/main.ko", &source).unwrap();
            unit.assert_frontend_clean();
            let decl = unit.declaration("f", SymbolKind::Function);
            let span = unit.declaration_span(decl);
            let (lowered, routes) = super::observe(|| unit.lower_entry(decl));
            let (program, entry) = lowered.unwrap();
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let module = program.module(entry.module()).unwrap();
            let f = module.function(entry).unwrap();
            assert_eq!(f.origin, Origin::Source(span));
            let key = (f.name.clone(), span.start(), span.end());
            assert_eq!(
                routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect::<Vec<_>>(),
                ["refine"]
            );
            let sink_span = unit.declaration_span(unit.declaration("sink", SymbolKind::Function));
            let [sink] = module
                .functions
                .iter()
                .filter(|row| row.origin == Origin::Source(sink_span))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one real sink")
            };
            let block = &f.blocks[0];
            assert_eq!(block.parameters.len(), arity);
            assert!(
                block
                    .parameters
                    .iter()
                    .all(|p| matches!(p, EntityId::Value(_)))
            );
            assert_eq!(
                block
                    .parameters
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                arity
            );
            let ops = operations(f);
            let [literal, root, begin, print, end, drop, call] = ops.as_slice() else {
                panic!("actual six literal operations then call")
            };
            assert!(
                matches!(&literal.operation,Operation::StringLiteral{bytes,..} if bytes.as_slice()==b"prefix")
            );
            let [EntityId::Value(owner)] = literal.results.as_slice() else {
                panic!("literal owner")
            };
            assert!(!block.parameters.contains(&EntityId::Value(*owner)));
            assert_eq!(root.operation, Operation::RootPlace { owner: *owner });
            let [EntityId::Place(place)] = root.results.as_slice() else {
                panic!("literal place")
            };
            assert_eq!(
                begin.operation,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared
                }
            );
            let [EntityId::Loan(loan)] = begin.results.as_slice() else {
                panic!("literal loan")
            };
            assert_eq!(print.operation, Operation::PrintString { value: *loan });
            assert_eq!(
                unit.sources().slice(print.origin.span()),
                Ok(r#"println("prefix")"#)
            );
            assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
            assert_eq!(drop.operation, Operation::Drop { owner: *owner });
            assert_eq!(
                call.operation,
                Operation::DirectCall {
                    callee: sink.id,
                    receiver: None,
                    arguments: block.parameters.clone()
                }
            );
            assert!(
                matches!(&block.terminator.as_ref().unwrap().kind,TerminatorKind::Return{values} if values.is_empty())
            );
        }
    }
}
