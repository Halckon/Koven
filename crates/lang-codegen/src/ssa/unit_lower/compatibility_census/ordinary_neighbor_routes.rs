//! Actual ordinary route classification for two historically excluded legal shapes.
//! Their existing semantics/ABI/native oracles remain independent and unchanged.
use super::{SymbolKind, UnitSource, observe};
use crate::ssa::{model::Origin, verify::verify_program};

fn exact_literal<'a>(text: &'a str, marker: &str) -> &'a str {
    text.split_once(marker)
        .expect("original fixture marker")
        .1
        .split_once("\"#;")
        .expect("original raw fixture end")
        .0
}

fn replace_once(text: &str, old: &str, new: &str) -> String {
    assert_eq!(
        text.matches(old).count(),
        1,
        "original transformation {old}"
    );
    text.replacen(old, new, 1)
}

fn same_root() -> String {
    let tests = include_str!("../../loan_receipt_borrowed_tests/two_imported_roots.rs");
    let original = tests
        .split_once("fn ordinary_two_root_sequence_proves_one_literal_value_call_per_root()")
        .unwrap()
        .1;
    let source = exact_literal(original, "let source = r#\"");
    // The old same_root neighbor uses two Value calls to the same Shared root.
    replace_once(
        source,
        "right.touchValue(13); left.touch()",
        "right.touch(); left.touchValue(11)",
    )
}

fn deeper_factory() -> String {
    let fixture = include_str!("../../refine_subset_tests/scalar/constructor_overwrite.rs");
    let source = exact_literal(fixture, "const OVERWRITE_SOURCE: &str = r#\"");
    let source = replace_once(
        source,
        "fun observe",
        r#"fun three(): Int { println("operand"); return 3 }
fun make(own n: Int): Node { if (n == 7) { println("rhs") }; return Node() }
fun observe"#,
    );
    let source = replace_once(&source, "x = Node()", "x = make(three() + 4)");
    let value_input = replace_once(
        &source,
        "fun three(): Int",
        "fun three(own input: Int): Int",
    );
    let value_input = replace_once(&value_input, "return 3 }", "return input }");
    let value_input = replace_once(&value_input, "three() + 4", "three(3) + 4");
    let nested_input = replace_once(
        &value_input,
        "fun three(",
        r#"fun pick(): Int { println("pick"); return 3 }
fun three("#,
    );
    let nested_input = replace_once(&nested_input, "three(3) + 4", "three(pick()) + 4");
    let deeper_input = replace_once(
        &nested_input,
        "fun pick(): Int",
        "fun pick(own value: Int): Int",
    );
    let deeper_input = replace_once(
        &deeper_input,
        "println(\"pick\"); return 3",
        "println(\"pick\"); return value",
    );
    replace_once(&deeper_input, "three(pick())", "three(pick(3))")
}

#[test]
fn original_excluded_receiver_and_factory_neighbors_report_actual_ordinary_routes() {
    let mut failures = Vec::new();
    let mut verified = 0;
    for (case, path, text, entry, target) in [
        ("same-root", "two_roots.ko", same_root(), "entry", "run"),
        (
            "deeper-factory",
            "computed-overwrite.ko",
            deeper_factory(),
            "main",
            "f",
        ),
    ] {
        for rooted in [true, false] {
            let analyzed = if rooted {
                UnitSource::analyze_rooted(path, &text)
            } else {
                UnitSource::analyze(path, &text)
            };
            let unit = match analyzed {
                Ok(unit) => unit,
                Err(error) => {
                    println!(
                        "ordinary-neighbor\t{case}\t{rooted}\tfrontend-rejected\t{:?}",
                        error.report
                    );
                    failures.push((case, rooted, "frontend-rejected"));
                    continue;
                }
            };
            unit.assert_frontend_clean();
            assert_eq!(
                unit.sources().source_text(unit.parsed().source_id()),
                Ok(text.as_str())
            );
            let declaration = unit.declaration(target, SymbolKind::Function);
            let span = unit.declaration_span(declaration);
            let origin = Origin::Source(span);
            let (lowered, routes) =
                observe(|| unit.lower_entry(unit.declaration(entry, SymbolKind::Function)));
            let (program, actual_entry) = match lowered {
                Ok(value) => value,
                Err(error) => {
                    println!(
                        "ordinary-neighbor\t{case}\t{rooted}\tlowering-rejected\t{error:?}\tcompleted-partial={routes:?}"
                    );
                    failures.push((case, rooted, "lowering-rejected"));
                    continue;
                }
            };
            if let Err(error) = verify_program(&program) {
                println!("ordinary-neighbor\t{case}\t{rooted}\tssa-invalid\t{error:?}");
                failures.push((case, rooted, "ssa-invalid"));
                continue;
            }
            if let Err(error) =
                crate::llvm::render_verified_program_with_entry(&program, actual_entry)
            {
                println!("ordinary-neighbor\t{case}\t{rooted}\tllvm-invalid\t{error:?}");
                failures.push((case, rooted, "llvm-invalid"));
                continue;
            }
            let module = program.module(actual_entry.module()).unwrap();
            let functions = module
                .functions
                .iter()
                .filter(|f| f.origin == origin)
                .collect::<Vec<_>>();
            let [function] = functions.as_slice() else {
                println!(
                    "ordinary-neighbor\t{case}\t{rooted}\tsource-instance-unavailable\tcount={}\t{span:?}\t{routes:?}",
                    functions.len()
                );
                failures.push((case, rooted, "source-instance-unavailable"));
                continue;
            };
            let key = (function.name.clone(), span.start(), span.end());
            let completed = routes
                .iter()
                .filter_map(|(&route, entries)| entries.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            let route = match completed.as_slice() {
                [] => "unclassified",
                [route] => *route,
                _ => panic!("ambiguous actual route for {case}: {completed:?}"),
            };
            println!(
                "ordinary-neighbor\t{case}\t{rooted}\tverified-route={route}\t{:?}\t{span:?}",
                function.id
            );
            for inst in &function.instructions {
                if matches!(
                    inst.operation,
                    crate::ssa::model::Operation::DirectCall { .. }
                ) {
                    println!(
                        "ordinary-neighbor-call\t{case}\t{rooted}\t{inst:?}\t{:?}",
                        unit.sources().slice(inst.origin.span())
                    );
                }
            }
            verified += 1;
        }
    }
    // Classification is diagnostic, but these are already legal original sources:
    // a new compilation or verification failure must never become a passing test.
    assert!(
        failures.is_empty(),
        "ordinary neighboring source regression: {failures:?}"
    );
    assert_eq!(verified, 4);
}

/// Authenticate the old Borrow control separately from its transitive-observable
/// owned-class sibling. The original scalar test remains unchanged.
#[test]
fn original_unused_borrowed_class_with_owned_scalar_reports_actual_route() {
    use crate::ssa::model::{
        CheckedArithmeticOperator, EntityId, EntityType, LoanKind, Operation, ScalarConstant,
        SsaTypeKind, TerminatorKind,
    };
    use lang_frontend::{
        ownership_checking::OwnershipBindingKind,
        parser::{BinaryOperator, Expression},
        type_checking::{BuiltinType, ParameterMode, UnitExpressionId},
    };
    let test = include_str!("../../refine_subset_tests/scalar/owned_generic.rs");
    let control = test
        .split_once("fn ordinary_owned_class_entry_drop_precedes_checked_scalar_body_without_abort_cleanup()")
        .unwrap()
        .1
        .split_once("for source in [")
        .unwrap()
        .1
        .trim_start()
        .strip_prefix('"')
        .unwrap()
        .split_once('"')
        .unwrap()
        .0;
    let source = control.replace("\\n", "\n");
    assert_eq!(
        source,
        "class Node(val n: Int)\nfun f(unused: Node, own x: Int): Int = x + 1"
    );
    // route(source) in the old test adds this exact package prefix.
    let source = format!("package p\n{source}");
    for rooted in [false, true] {
        let unit = if rooted {
            UnitSource::analyze_rooted("p/main.ko", &source)
        } else {
            UnitSource::analyze("p/main.ko", &source)
        }
        .expect("the original Borrow control is legal");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source.as_str())
        );
        let decl = unit.declaration("f", SymbolKind::Function);
        let span = unit.declaration_span(decl);
        let signature = unit
            .types()
            .signatures()
            .declaration(decl)
            .unwrap()
            .callable()
            .unwrap();
        let [borrowed, scalar] = signature.parameters() else {
            panic!("two actual authored parameters");
        };
        assert_eq!(borrowed.name(), Some("unused"));
        assert_eq!(scalar.name(), Some("x"));
        let borrowed = (borrowed.symbol().unwrap(), borrowed.mode(), borrowed.ty());
        let scalar = (scalar.symbol().unwrap(), scalar.mode(), scalar.ty());
        assert_ne!(borrowed.0, scalar.0);
        assert_eq!(borrowed.0.source_unit(), scalar.0.source_unit());
        assert_eq!(borrowed.1, ParameterMode::Borrow);
        assert_eq!(scalar.1, ParameterMode::Value);
        assert_eq!(
            unit.ownership().binding_kind(borrowed.0),
            Some(OwnershipBindingKind::Shared)
        );
        assert_eq!(
            unit.ownership().binding_kind(scalar.0),
            Some(OwnershipBindingKind::Owned)
        );
        let int = unit.types().types().builtin(BuiltinType::Int).unwrap();
        assert_eq!(scalar.2, int);
        assert_ne!(borrowed.2, int);
        assert_eq!(signature.return_type(), int);
        assert!(unit.ownership().drops().is_empty());
        let ast = unit.parsed().ast().expressions();
        let [(binary, left)] = ast
            .iter()
            .filter_map(|(id, node)| match node.payload() {
                Expression::Binary {
                    left,
                    operator: BinaryOperator::Add,
                    ..
                } if node.span().source_id() == span.source_id()
                    && node.span().start() >= span.start()
                    && node.span().end() <= span.end() =>
                {
                    assert_eq!(unit.sources().slice(node.span()), Ok("x + 1"));
                    Some((id, *left))
                }
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual authored Add");
        };
        let left_span = ast.get(left).unwrap().span();
        assert_eq!(unit.sources().slice(left_span), Ok("x"));
        let [reference] = unit
            .names()
            .names()
            .references_at(scalar.0.source_unit(), left_span)
        else {
            panic!("one actual reference to scalar formal");
        };
        assert_eq!(
            reference.target(),
            &lang_frontend::name_resolution::UnitReferenceTarget::Symbol(scalar.0)
        );
        assert_eq!(
            unit.types()
                .expression_type(UnitExpressionId::new(scalar.0.source_unit(), binary)),
            Some(int)
        );
        let (program, entry, routes) = crate::ssa::refine::route_gate_trace::observe_refine(
            &[("p/main.ko", span.start(), span.end())],
            || {
                let (lowered, routes) = observe(|| unit.lower_entry(decl));
                let (program, entry) = lowered.expect("original ordinary Borrow control lowers");
                verify_program(&program).expect("actual ordinary SSA verifies");
                // This Int entry is structural, not a process-wrapper entry.
                crate::llvm::render_verified_program(&program).expect("actual LLVM verifies");
                let function = program
                    .module(entry.module())
                    .unwrap()
                    .function(entry)
                    .unwrap();
                assert_eq!(function.origin, Origin::Source(span));
                let key = (function.name.clone(), span.start(), span.end());
                let observed: Vec<_> = routes
                    .iter()
                    .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                    .collect();
                let [route] = observed.as_slice() else {
                    panic!("exact completed actual route")
                };
                crate::ssa::refine::route_gate_trace::verify(|path, start, end| {
                    assert_eq!((path, start, end), ("p/main.ko", span.start(), span.end()));
                    (span, *route)
                });
                (program, entry, routes)
            },
        );
        let module = program.module(entry.module()).unwrap();
        let function = module.function(entry).unwrap();
        assert_eq!(function.origin, Origin::Source(span));
        let params = &function
            .block(function.entry_block().unwrap())
            .unwrap()
            .parameters;
        let [borrowed @ EntityId::Loan(_), EntityId::Value(scalar)] = params.as_slice() else {
            panic!("actual loan then by-value scalar ABI");
        };
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = function.entity(*borrowed).unwrap().ty
        else {
            panic!("actual Shared incoming class");
        };
        assert!(matches!(
            module.type_kind(target),
            Some(SsaTypeKind::HeapOwner { .. })
        ));
        assert_eq!(
            module.type_kind(
                function
                    .entity(EntityId::Value(*scalar))
                    .unwrap()
                    .ty
                    .semantic_type()
            ),
            Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        );
        assert!(function.instructions.iter().all(|row| !matches!(
            row.operation,
            Operation::Drop { .. } | Operation::BorrowBegin { .. } | Operation::BorrowEnd { .. }
        )));
        assert!(
            function
                .instructions
                .iter()
                .all(|row| !row.operation.entities().contains(borrowed)
                    && matches!(
                        row.operation,
                        Operation::Constant(_) | Operation::CheckedArithmetic { .. }
                    )),
            "only the actual scalar expression executes; the incoming Shared loan is never read"
        );
        let [add] = function.instructions.iter().filter(|row| matches!(
            row.operation,
            Operation::CheckedArithmetic { operator: CheckedArithmeticOperator::Add, left, .. }
                if left == *scalar
        )).collect::<Vec<_>>()[..] else {
            panic!("actual checked Add of the original scalar formal");
        };
        assert_eq!(add.origin, Origin::Source(ast.get(binary).unwrap().span()));
        let Operation::CheckedArithmetic { right, .. } = add.operation else {
            unreachable!()
        };
        assert!(
            function
                .instructions
                .iter()
                .any(|row| row.results.as_slice() == [EntityId::Value(right)]
                    && matches!(
                        row.operation,
                        Operation::Constant(ScalarConstant::Integer(1))
                    ))
        );
        let [EntityId::Value(value), EntityId::Value(failure)] = add.results.as_slice() else {
            panic!("actual checked Add failure");
        };
        let block = function.block(add.block).unwrap();
        let TerminatorKind::Conditional {
            condition,
            when_true,
            when_false,
        } = &block.terminator.as_ref().unwrap().kind
        else {
            panic!("checked Add failure splits normal and fatal");
        };
        assert_eq!(condition, failure);
        let abort = function.block(when_true.target).unwrap();
        assert!(abort.instructions.is_empty());
        assert_eq!(
            abort.terminator.as_ref().unwrap().kind,
            TerminatorKind::Abort
        );
        assert_ne!(when_true.target, when_false.target);
        let success = function.block(when_false.target).unwrap();
        let TerminatorKind::Return { values } = &success.terminator.as_ref().unwrap().kind else {
            panic!("actual normal Add successor returns");
        };
        let [returned] = values.as_slice() else {
            panic!("one actual scalar result")
        };
        use crate::ssa::borrow_memory_test_support::borrowed_cleanup_carrier::{
            incoming, parameter,
        };
        let predecessors = incoming(function, success.id);
        let [(predecessor, edge)] = predecessors.as_slice() else {
            panic!("only the successful checked arithmetic edge may enter this block");
        };
        assert_eq!(*predecessor, add.block);
        assert_eq!(*edge, when_false);
        assert_eq!(edge.arguments.len(), success.parameters.len());

        // The ordinary emitter allocates live successor parameters before it
        // emits instructions. Return may therefore read the transported Add
        // result, not the result's defining ValueId. Authenticate its exact
        // live column on the actual false (no overflow) edge. The preceding
        // verifier also checks dominance for a directly returned Add result.
        let exact_result = |candidate| {
            let candidate = EntityId::Value(candidate);
            let produced = EntityId::Value(*value);
            if candidate == produced {
                return true;
            }
            parameter(function, candidate).is_some_and(|(target, slot)| {
                target == success.id
                    && edge.arguments.get(slot) == Some(&produced)
                    && function.entity(candidate).unwrap().ty
                        == function.entity(produced).unwrap().ty
            })
        };
        assert!(
            !exact_result(*scalar),
            "same-type incoming operand is not the sum"
        );
        assert!(
            !exact_result(right),
            "same-type literal operand is not the sum"
        );
        assert!(
            exact_result(*returned),
            "return must deliver the actual Add result"
        );
        println!(
            "borrowed-scalar-result rooted={rooted} produced={value:?} returned={returned:?} edge={edge:?}"
        );
        let key = (function.name.clone(), span.start(), span.end());
        let observed: Vec<_> = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
            .collect();
        assert_eq!(
            observed.as_slice(),
            ["refine"],
            "original actual unused Borrow + owned scalar route"
        );
        println!(
            "borrowed-scalar-control\trooted={rooted}\trefine\t{}\t{span:?}\t{:?}",
            function.name, function.instructions
        );
    }
}
