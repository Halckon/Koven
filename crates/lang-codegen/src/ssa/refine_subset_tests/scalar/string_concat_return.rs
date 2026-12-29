use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_literal_string_concat_refines_without_a_route_anchor() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations, unit_source::UnitSource,
        },
        ssa::model::Operation,
    };
    use lang_frontend::name_resolution::SymbolKind;

    const EXPRESSION: &str = r#""前\0" + "后""#;
    let plain = format!("fun f(): String = {EXPRESSION}");
    let anchored = format!("fun f(): String {{ val anchor: Int? = null; return {EXPRESSION} }}");
    for source in [&anchored, &plain] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit lowers");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "literal String concatenation must not require an anchor: {source}"
        );
        let f = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert_eq!(
            f.instructions
                .iter()
                .filter(|i| matches!(i.operation, Operation::StringConcat { .. }))
                .count(),
            1
        );
    }
    let source = format!("{plain}\nfun entry(): Unit {{ println(f()) }}");
    let unit = UnitSource::analyze("literal-concat-native.ko", &source).unwrap();
    let (program, entry) = unit
        .lower_entry(unit.declaration("entry", SymbolKind::Function))
        .unwrap();
    let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
    assert_success(&run_counted_allocations(&llvm, 1), "前\0后\n".as_bytes());
}

#[test]
fn ordinary_string_concat_reads_owned_operands_before_their_exact_retirement() {
    use crate::{
        native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order, unit_source::UnitSource,
        },
        ssa::{
            model::{EntityId, Operation, TerminatorKind},
            refine::observe_routing,
        },
    };
    use lang_frontend::{
        name_resolution::SymbolKind,
        ownership_checking::{UnitDropPoint, UnitDropTarget},
        type_checking::UnitExpressionId,
    };

    for (declaration, call, order, owners) in [
        (
            "fun f(text: String, own suffix: String): String = text + suffix",
            r#"f("前\0", "后".clone())"#,
            &[0usize, 1][..],
            &["suffix"][..],
        ),
        (
            "fun f(own text: String, own suffix: String): String = text + suffix",
            r#"f("前\0".clone(), "后".clone())"#,
            &[1usize, 0, 2][..],
            &["suffix", "text"][..],
        ),
    ] {
        let source = format!("{declaration}\nfun main(): Unit {{ println({call}) }}");
        for rooted in [false, true] {
            let unit = if rooted {
                UnitSource::analyze_rooted("named-concat-owner.ko", &source)
            } else {
                UnitSource::analyze("named-concat-owner.ko", &source)
            }
            .unwrap();
            unit.assert_frontend_clean();
            let typed = unit.types();
            let [(binary_local, binary)] = unit
                .parsed()
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| unit.sources().slice(node.span()) == Ok("text + suffix"))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual binary expression");
            };
            let [.., final_drop] = unit
                .ownership()
                .drops()
                .iter()
                .filter(|drop| {
                    matches!(drop.point(), UnitDropPoint::AfterBinaryOperands(_))
                        && drop.value_origin().end() <= binary.span().start()
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("real binary ownership proof");
            };
            let UnitDropPoint::AfterBinaryOperands(binary_id) = final_drop.point() else {
                unreachable!();
            };
            assert_eq!(
                binary_id,
                UnitExpressionId::new(binary_id.source_unit(), binary_local)
            );
            assert!(typed.expression_falls_through(binary_id) == Some(true));
            let actual_drop_order = unit
                .ownership()
                .drops()
                .iter()
                .filter_map(|drop| {
                    if drop.point() != UnitDropPoint::AfterBinaryOperands(binary_id) {
                        return None;
                    }
                    assert!(matches!(drop.target(), UnitDropTarget::Named(_)));
                    assert!(!drop.is_conditional_temporary());
                    Some(unit.sources().slice(drop.value_origin()).unwrap())
                })
                .collect::<Vec<_>>();
            assert_eq!(actual_drop_order, owners);

            let main = unit.declaration("main", SymbolKind::Function);
            let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
            let (program, entry) = lowered.unwrap();
            let f = program
                .module(entry.module())
                .unwrap()
                .functions
                .iter()
                .find(|func| func.name.contains(".f.d"))
                .unwrap();
            assert!(routes.contains(&f.name), "{routes:?}");
            let [block] = f.blocks.as_slice() else {
                panic!("closed expression lowers as one block");
            };
            let [left, right] = block.parameters.as_slice() else {
                panic!("two actual ABI parameters");
            };
            assert!(matches!(left, EntityId::Loan(_)) == (owners.len() == 1));
            let EntityId::Value(right_owner) = *right else {
                panic!("actual owned suffix ABI");
            };
            let [concat, retire @ ..] = block.instructions.as_slice() else {
                panic!("concat followed by owner cleanup");
            };
            let concat = f.instruction(*concat).unwrap();
            assert_eq!(
                concat.operation,
                Operation::StringConcat {
                    left: *left,
                    right: *right
                }
            );
            let [EntityId::Value(result)] = concat.results.as_slice() else {
                panic!("fresh owned string result");
            };
            let mut expected = vec![Operation::Drop { owner: right_owner }];
            if let EntityId::Value(left_owner) = *left {
                expected.push(Operation::Drop { owner: left_owner });
            }
            assert_eq!(
                retire
                    .iter()
                    .map(|&id| &f.instruction(id).unwrap().operation)
                    .collect::<Vec<_>>(),
                expected.iter().collect::<Vec<_>>()
            );
            assert!(matches!(&block.terminator.as_ref().unwrap().kind,
                TerminatorKind::Return { values } if values.as_slice() == [*result]));
            crate::ssa::verify::verify_program(&program).unwrap();
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            assert_success(
                &run_counted_allocations_in_order(&llvm, order),
                "前\0后\n".as_bytes(),
            );
        }
    }

    let (result, routed) = route(r#"fun f(own unused: String, text: String): String = text + "x""#);
    assert!(
        routed,
        "an exact unused owning entry plus the actual literal retirement authorize this binary"
    );
    let program = result.expect("ordinary Refine accepts the exactly retired unrelated owner");
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
}
