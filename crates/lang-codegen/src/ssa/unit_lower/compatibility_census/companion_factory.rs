//! Exact original V1 p28 companion factory, not a synthesized route witness.
use super::{UnitSource, observe};
use crate::ssa::model::{EntityId, LoanKind, Operation, Origin, ScalarConstant, TerminatorKind};
use lang_frontend::{name_resolution::SymbolKind, parser::Item};

const ORIGINAL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../conformance/probes/p28_companion.ko"
));

// Preserve the same returned nominal, but qualify the factory on an unrelated
// classifier. A same-named member is not a factory of the result classifier.
const OTHER: &str = r#"class P(val x: Int)
class Q { companion { fun origin(): P = P(0) } }
fun main(): Unit { val p = Q.origin(); if (p.x == 0) { println("companion") } }
"#;

#[test]
fn original_p28_companion_factory_refines_exact_nominal_dispatch_and_owned_result() {
    for (text, expected_route) in [(ORIGINAL, "refine"), (OTHER, "compatibility")] {
        for analyze in [UnitSource::analyze_rooted, UnitSource::analyze] {
            let unit = analyze("p28_companion.ko", text).expect("valid original companion source");
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text)
            );

            let main = unit.declaration("main", SymbolKind::Function);
            let caller_span = unit.declaration_span(main);
            let ast = unit.parsed().ast().items();
            let [origin] = unit
                .parsed()
                .roots()
                .iter()
                .filter_map(|root| {
                    let Item::Classifier(classifier) = ast.get(*root).ok()?.payload() else {
                        return None;
                    };
                    classifier.body.as_ref()
                })
                .flat_map(|body| &body.members)
                .filter_map(|member| {
                    let Item::Companion(companion) = ast.get(*member).ok()?.payload() else {
                        return None;
                    };
                    Some(&companion.body.members)
                })
                .flatten()
                .filter_map(|member| {
                    let node = ast.get(*member).ok()?;
                    matches!(node.payload(), Item::Function { .. }).then_some(node.span())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact authored companion function");
            };
            assert_eq!(origin.source_id(), unit.parsed().source_id());
            assert_eq!(unit.sources().slice(origin), Ok("fun origin(): P = P(0)"));
            let (lowered, routes) = observe(|| unit.lower_entry(main));
            let (program, entry) = lowered.expect("ordinary Unit emits");
            crate::ssa::verify::verify_program(&program).unwrap();
            let module = program.module(entry.module()).unwrap();
            let caller = module.function(entry).unwrap();
            assert_eq!(caller.origin, Origin::Source(caller_span));
            let [factory] = module
                .functions
                .iter()
                .filter(|f| f.origin == Origin::Source(origin))
                .collect::<Vec<_>>()[..]
            else {
                panic!("exactly one emitted source-selected companion instance");
            };
            for function in [caller, factory] {
                let span = function.origin.span();
                let key = (function.name.clone(), span.start(), span.end());
                let completed = routes
                    .iter()
                    .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                    .collect::<Vec<_>>();
                assert_eq!(completed, [expected_route], "{routes:?}");
            }
            let [call] = caller
                .instructions
                .iter()
                .filter(|row| {
                    matches!(row.operation,
                Operation::DirectCall { callee, .. } if callee == factory.id())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact call of the source-selected companion");
            };
            let Operation::DirectCall {
                receiver: None,
                arguments,
                ..
            } = &call.operation
            else {
                panic!("companion has no runtime receiver");
            };
            assert!(arguments.is_empty());
            let [EntityId::Value(actual)] = call.results.as_slice() else {
                panic!("call actually returns owning class");
            };
            let call_text = if text == ORIGINAL {
                "P.origin()"
            } else {
                "Q.origin()"
            };
            assert_eq!(unit.sources().slice(call.origin.span()), Ok(call_text));
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            if text == OTHER {
                // The legal unrelated companion still lowers and verifies,
                // but it is not admitted by this narrow factory nomination.
                continue;
            }
            let [allocation] = factory
                .instructions
                .iter()
                .filter(|row| matches!(row.operation, Operation::HeapAllocate { .. }))
                .collect::<Vec<_>>()[..]
            else {
                panic!("factory actually constructs exactly one heap owner");
            };
            let Operation::HeapAllocate {
                payload,
                owner: owner_ty,
            } = allocation.operation
            else {
                unreachable!()
            };
            let [EntityId::Value(owner)] = allocation.results.as_slice() else {
                panic!("actual constructed owner");
            };
            assert_eq!(factory.return_types.as_slice(), [owner_ty]);
            assert_eq!(
                caller
                    .entity(EntityId::Value(*actual))
                    .unwrap()
                    .ty
                    .semantic_type(),
                owner_ty
            );
            let [aggregate] = factory
                .instructions
                .iter()
                .filter(|row| row.results.as_slice() == [EntityId::Value(payload)])
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual allocated payload");
            };
            let Operation::AggregateConstruct { fields, .. } = &aggregate.operation else {
                panic!("payload constructed once");
            };
            let [field] = fields.as_slice() else {
                panic!("one actual field");
            };
            let [literal] = factory
                .instructions
                .iter()
                .filter(|row| row.results.as_slice() == [EntityId::Value(*field)])
                .collect::<Vec<_>>()[..]
            else {
                panic!("field comes from the literal");
            };
            assert_eq!(
                literal.operation,
                Operation::Constant(ScalarConstant::Integer(0))
            );
            assert_eq!(unit.sources().slice(literal.origin.span()), Ok("0"));
            assert!(
                matches!(&factory.block(allocation.block).unwrap().terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { values } if values.as_slice() == [*owner])
            );
            assert!(
                !factory
                    .instructions
                    .iter()
                    .any(|row| matches!(row.operation, Operation::Drop { .. })),
                "returned heap owner is transferred, not dropped by the factory"
            );

            let [root] = caller
                .instructions
                .iter()
                .filter(|row| row.operation == Operation::RootPlace { owner: *actual })
                .collect::<Vec<_>>()[..]
            else {
                panic!("field is read through the actual caller owner");
            };
            let [EntityId::Place(place)] = root.results.as_slice() else {
                panic!("owner storage");
            };
            let [borrow] = caller
                .instructions
                .iter()
                .filter(|row| {
                    row.operation
                        == Operation::BorrowBegin {
                            place: *place,
                            kind: LoanKind::Shared,
                        }
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("the actual owner receives one Shared observation");
            };
            let [EntityId::Loan(loan)] = borrow.results.as_slice() else {
                panic!("Shared field receiver");
            };
            let [read] = caller
                .instructions
                .iter()
                .filter(|row| {
                    row.operation
                        == Operation::HeapFieldRead {
                            receiver: *loan,
                            field: 0,
                        }
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("read exact field of the actual returned owner");
            };
            let [end] = caller
                .instructions
                .iter()
                .filter(|row| row.operation == Operation::BorrowEnd { loan: *loan })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual receiver loan ends");
            };
            assert_eq!(read.block, borrow.block);
            assert_eq!(read.block, end.block);
            let block = caller.block(read.block).unwrap();
            let pos = |id| {
                block
                    .instructions
                    .iter()
                    .position(|&row| row == id)
                    .unwrap()
            };
            assert!(pos(borrow.id) < pos(read.id) && pos(read.id) < pos(end.id));
            // The verified module and counted native execution establish that
            // the returned owner is retired exactly once, including the branch.
            #[cfg(target_os = "macos")]
            {
                use crate::native_tests::boxed_enum_tests::{
                    assert_success, run_counted_allocations_in_order,
                };
                assert_success(
                    &run_counted_allocations_in_order(&llvm, &[0]),
                    b"companion\n",
                );
            }
            #[cfg(not(target_os = "macos"))]
            assert!(!llvm.is_empty());
        }
    }
}
