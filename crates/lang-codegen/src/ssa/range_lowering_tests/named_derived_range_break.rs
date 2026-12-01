//! Real derived Range storage through its own provider and lexical parent lifetime.
use crate::ssa::unit_lower_test_support::{declaration, parsed};
use lang_frontend::{
    name_resolution::{
        SourceUnitInput, UnitReferenceTarget, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    ownership_checking::{
        BorrowBindingStorage, LoanKind, NamedRangeLoopTransfer, UnitDropPoint, UnitDropTarget,
        UnitIterationCleanupAction as Action, UnitIterationExitKind as Exit,
        UnitIterationSourceAccess, UnitLoanTarget, UnitPreflightFacts, UnitValueDeliveryKind,
        check_compilation_unit_ownership, owned_compilation_unit_view,
    },
    parser::{Expression, Statement},
    source::SourceMap,
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, IterationProvider, ParameterMode, UnitCallTarget,
        UnitExpressionId, UnitStatementId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

const APP: &str = r#"package app
import koven.algorithms.take
import koven.algorithms.drop
fun readItem(item: Int): Unit { if(item == 9) { println("nine") } else { println("eleven") } }
fun readChild(part: View<Int>): Unit { if(part.size == 2) { println("child") } }
fun readParent(part: View<Int>): Unit { if(part.size == 3) { println("parent") } }
fun consume(own xs: List<Int>): Unit { if(xs.size == 3) { println("owner") } }
fun scan(stop: Boolean): Unit {
    val xs=listOf(7,9,11)
    block {
        borrow val parent=take(xs,3)
        block {
            borrow val child=drop(parent,1)
            for(item in child){readItem(item);if(stop){break}}
            readChild(child)
        }
        readParent(parent)
    }
    consume(xs)
}
fun main(): Unit { scan(true); scan(false) }
"#;

#[test]
fn ordinary_named_derived_range_break_keeps_both_named_borrows_live() {
    assert_exact_derived_loop("break");
}

#[test]
fn ordinary_named_derived_range_return_retires_child_then_parent_then_backing() {
    assert_exact_derived_loop("return");
}

#[test]
fn ordinary_named_derived_range_continue_reuses_both_named_borrows() {
    assert_exact_derived_loop("continue");
}

fn assert_exact_derived_loop(transfer: &str) {
    let returned = transfer == "return";
    let source = APP.replace("if(stop){break}", &format!("if(stop){{{transfer}}}"));
    let std = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    let mut variants = vec![
        "wrong-move",
        "extra-arm-effect",
        "exact",
        "exact-comparison",
        "wrong-comparison",
    ];
    if returned {
        variants.extend(["block-direct", "block-comparison", "block-wrong-comparison"]);
    }
    for variant in variants {
        let comparison = matches!(variant, "exact-comparison" | "block-comparison");
        for reverse in [false, true] {
            let source = if variant == "wrong-move" {
                source
                    .replace(
                        "        readParent(parent)",
                        "        consume(xs)\n        readParent(parent)",
                    )
                    .replace("\n    consume(xs)\n", "\n")
            } else if variant == "extra-arm-effect" {
                source.replace(
                    &format!("if(stop){{{transfer}}}"),
                    &format!(r#"if(stop){{println("extra");{transfer}}}"#),
                )
            } else if variant == "block-direct" {
                source.replace("if(stop){return}", "if(stop){block { return }}")
            } else if variant == "block-comparison" {
                source.replace("if(stop){return}", "if(stop == true){block { return }}")
            } else if variant == "block-wrong-comparison" {
                source.replace("if(stop){return}", "if(stop != true){block { return }}")
            } else if comparison {
                source.replace("if(stop)", "if(stop == true)")
            } else if variant == "wrong-comparison" {
                source.replace("if(stop)", "if(stop != true)")
            } else {
                source.clone()
            };
            let mut sources = SourceMap::new();
            let (std_id, library) = parsed(&mut sources, "ranges.ko", std);
            let (app_id, app) = parsed(&mut sources, "app.ko", &source);
            let mut inputs = [
                SourceUnitInput::new("std", "koven/algorithms/ranges.ko", std_id, &library),
                SourceUnitInput::new("app", "app/main.ko", app_id, &app),
            ];
            if reverse {
                inputs.reverse();
            }
            let (environment, mut types) = standard_environments();
            types.authorize_range_source(&sources, std_id).unwrap();
            types
                .authorize_range_extension_source(&sources, std_id)
                .unwrap();
            let index = index_compilation_unit(&sources, &inputs).unwrap();
            let unit = index
                .source_units()
                .iter()
                .find(|item| item.source_id() == app_id)
                .unwrap()
                .id();
            let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
                .unwrap()
                .validate()
                .expect("actual names");
            let raw = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
            complete_compilation_unit_types(&sources, &inputs, &names, &types, &raw).unwrap();
            let typed = raw.validate().expect("actual complete types");
            let raw = check_compilation_unit_ownership(&sources, &inputs, &names, &types, &typed)
                .unwrap();
            let diagnostic_spans = raw
                .diagnostics()
                .iter()
                .map(|row| {
                    (
                        row.code().to_string(),
                        sources.slice(row.primary_span()).ok(),
                    )
                })
                .collect::<Vec<_>>();
            if variant == "wrong-move" {
                assert!(
                    diagnostic_spans.contains(&("L0135".into(), Some("xs"))),
                    "{diagnostic_spans:?}"
                );
                assert!(raw.validate().is_err());
                continue;
            }
            let Ok(owned) = raw.validate() else {
                panic!(
                    "first boundary strict ordinary ownership: {diagnostic_spans:?}, reversed={reverse}"
                );
            };
            if matches!(
                variant,
                "extra-arm-effect" | "wrong-comparison" | "block-wrong-comparison"
            ) {
                let view =
                    owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
                        .unwrap();
                let entry = declaration(&names, "app", "main");
                let Err(error) = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, entry)
                else {
                    panic!("{variant} exceeded the exact derived loop shape");
                };
                assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
                let whole = format!(r#"if(stop){{println("extra");{transfer}}}"#);
                if variant == "block-wrong-comparison" {
                    let span = error.span.expect("the exact unsupported guard");
                    assert_eq!(span.source_id(), app_id);
                    assert_eq!(sources.slice(span), Ok("stop != true"));
                    assert_eq!(
                        usize::try_from(span.start()).unwrap(),
                        source.find("if(stop != true){block { return }}").unwrap() + "if(".len()
                    );
                    continue;
                }
                if variant == "wrong-comparison" {
                    continue;
                }
                assert_eq!(
                    error.span.and_then(|span| sources.slice(span).ok()),
                    Some(if returned { "return" } else { whole.as_str() })
                );
                continue;
            }
            let control_text = if variant == "block-comparison" {
                "if(stop == true){block { return }}".to_owned()
            } else {
                format!("if(stop == true){{{transfer}}}")
            };
            let expr = |text| {
                let mut matches = app
                    .ast()
                    .expressions()
                    .iter()
                    .filter(|(_, row)| sources.slice(row.span()).ok() == Some(text));
                let (node, _) = matches.next().expect("actual unique expression");
                assert!(matches.next().is_none(), "{text}");
                UnitExpressionId::new(unit, node)
            };
            let plans = owned
                .ownership()
                .iterations()
                .iter()
                .filter(|plan| plan.descriptor().statement().source_unit() == unit)
                .collect::<Vec<_>>();
            let [plan] = plans.as_slice() else {
                panic!("first missing row: actual child iteration plan: {plans:?}");
            };
            let loop_id = plan.descriptor().statement();
            assert_eq!(plan.descriptor().provider(), IterationProvider::RangeView);
            assert_eq!(plan.source_access(), UnitIterationSourceAccess::Shared);
            let UnitLoanTarget::Place(source) = plan.source().expect("real child source target")
            else {
                panic!("named child");
            };
            let facts = owned.ownership().borrow_results();
            let binding = |initializer| {
                let id = expr(initializer);
                let mut matches = facts
                    .bindings()
                    .iter()
                    .filter(|row| row.initializer() == id);
                let fact = matches.next().unwrap_or_else(|| {
                    panic!("first missing row: qualified {initializer} binding")
                });
                assert!(matches.next().is_none());
                fact
            };
            let parent = binding("take(xs,3)");
            let child = binding("drop(parent,1)");
            assert_eq!(source.root(), child.binding());
            // A newly materialized View has independent metadata, not alias
            // storage. Authenticate the supplying parent through the actual
            // carrier SourceLoan and resolved typed argument, not parent().
            assert_eq!(child.storage(), BorrowBindingStorage::NewRangeDescriptor);
            assert_eq!(parent.storage(), BorrowBindingStorage::NewRangeDescriptor);
            assert!(source.is_root() && child.parent().is_none() && parent.parent().is_none());
            let child_source = child.source_loan().expect("actual child source");
            let parent_source = parent.source_loan().expect("actual parent source");
            assert_ne!(child_source, parent_source);
            let call = typed
                .types()
                .call(child.initializer())
                .expect("checked drop call");
            let UnitCallTarget::Declaration(provider) = call.target() else {
                panic!("real library callable");
            };
            let provider = index.declarations().get(provider.index()).unwrap();
            assert_eq!(provider.name(), "drop");
            assert_ne!(provider.source_unit(), unit);
            let CallableResultSource::Carrier(result) = call.result_source() else {
                panic!("actual carrier result");
            };
            assert_eq!(result.origin(), BorrowReturnOrigin::Parameter(0));
            let [mapping, _] = call.arguments() else {
                panic!("source and count");
            };
            assert_eq!(mapping.mode(), ParameterMode::Borrow);
            assert_eq!(
                (mapping.argument_index(), mapping.parameter_index()),
                (0, 0)
            );
            assert!(!mapping.crosses_thread());
            let syntax = app
                .ast()
                .expressions()
                .get(child.initializer().expression())
                .unwrap();
            let Expression::Call { arguments, .. } = syntax.payload() else {
                panic!("actual syntax");
            };
            let parent_argument = UnitExpressionId::new(unit, arguments[0].value);
            assert_eq!(child_source.call(), child.initializer());
            assert_eq!(child_source.argument(), parent_argument);
            let input = app
                .ast()
                .expressions()
                .get(parent_argument.expression())
                .unwrap();
            assert!(matches!(input.payload(), Expression::Name));
            let refs = names
                .names()
                .references()
                .iter()
                .filter(|row| row.span() == input.span())
                .collect::<Vec<_>>();
            let [reference] = refs.as_slice() else {
                panic!("unique resolved parent use");
            };
            assert_eq!(
                reference.target(),
                &UnitReferenceTarget::Symbol(parent.binding())
            );
            for (binding, loan) in [(parent, parent_source), (child, child_source)] {
                let matches = owned
                    .ownership()
                    .loans()
                    .iter()
                    .filter(|fact| fact.call() == loan.call() && fact.argument() == loan.argument())
                    .collect::<Vec<_>>();
                let [checked] = matches.as_slice() else {
                    panic!("unique checked source loan for {:?}", binding.initializer());
                };
                assert_eq!(checked.kind(), LoanKind::Shared);
                assert_eq!(checked.target(), binding.origin());
            }
            let UnitLoanTarget::Place(owner) = parent.origin() else {
                panic!("concrete List owner");
            };
            assert!(owner.is_root());
            assert_eq!(child.origin(), parent.origin());
            let Statement::For { body, .. } = app
                .ast()
                .statements()
                .get(loop_id.statement())
                .unwrap()
                .payload()
            else {
                panic!("actual for");
            };
            let loop_body = UnitStatementId::new(unit, *body);
            let [element] = plan.bindings() else {
                panic!("one actual element");
            };
            let element_actions = [
                Action::EndBinding {
                    statement: loop_id,
                    symbol: element.symbol(),
                },
                Action::EndElement(loop_id),
            ];
            let provider = [Action::FinishProvider(loop_id), Action::EndSource(loop_id)];
            let check = |kind, point, actions: &[Action]| {
                let mut matches = plan.exits().iter().filter(|row| row.kind() == kind);
                let row = matches.next().unwrap_or_else(|| {
                    panic!("first missing actual {kind:?} row, got {:?}", plan.exits())
                });
                assert!(matches.next().is_none());
                assert_eq!(row.point(), point);
                assert_eq!(row.actions(), actions, "{kind:?}");
            };
            let jump = expr(transfer);
            if comparison {
                let control = expr(control_text.as_str());
                let guard = expr("stop == true");
                if returned {
                    let rows = owned.ownership().derived_named_range_returns();
                    let receipt = rows.get(&loop_id).expect("checked named Range Return");
                    assert!(receipt.exact_return_guard(control, guard, jump));
                    assert!(!receipt.exact_return_guard(control, jump, jump));
                    assert!(!receipt.exact_return_guard(guard, guard, jump));
                    assert!(
                        !owned
                            .ownership()
                            .named_range_observer_continuations()
                            .contains_key(&loop_id),
                        "lexical Return must not share a Break or Continue receipt"
                    );
                } else {
                    let rows = owned.ownership().named_range_observer_continuations();
                    let receipt = rows
                        .get(&loop_id)
                        .expect("checked named Range continuation");
                    let (actual, wrong_kind) = if transfer == "break" {
                        (
                            NamedRangeLoopTransfer::Break(jump),
                            NamedRangeLoopTransfer::Continue(jump),
                        )
                    } else {
                        (
                            NamedRangeLoopTransfer::Continue(jump),
                            NamedRangeLoopTransfer::Break(jump),
                        )
                    };
                    assert!(receipt.exact_transfer_guard(control, guard, actual));
                    assert!(!receipt.exact_transfer_guard(control, guard, wrong_kind));
                    assert!(!receipt.exact_transfer_guard(control, jump, actual));
                }
            }
            if variant == "block-direct" {
                // No computed guard or FE change: the actual existing Return
                // seal authorizes the same two bindings and same owner.
                let receipts = owned.ownership().derived_named_range_returns();
                let receipt = receipts.get(&loop_id).expect("actual lexical Return seal");
                assert_eq!(
                    receipt.retirement(),
                    (
                        loop_id,
                        [child.binding(), parent.binding()],
                        owner.root(),
                        element.symbol()
                    ),
                );
                let control = expr("if(stop){block { return }}");
                assert!(!receipt.exact_return_guard(control, expr("stop"), jump));
            }
            let early = UnitDropPoint::ControlTransfer(jump);
            let drops = owned
                .ownership()
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(owner.root()))
                .collect::<Vec<_>>();
            let mut actions = if transfer == "continue" {
                element_actions.to_vec()
            } else {
                [element_actions.as_slice(), provider.as_slice()].concat()
            };
            if returned {
                let [drop] = drops.as_slice() else {
                    panic!("one backing Drop on the early edge");
                };
                assert_eq!(drop.point(), early);
                actions.push(Action::Drop(*(*drop)));
                let ends = facts
                    .ends()
                    .iter()
                    .filter(|row| row.point() == early)
                    .map(|row| row.binding())
                    .collect::<Vec<_>>();
                assert_eq!(ends, [child.binding(), parent.binding()]);
            } else {
                assert!(drops.is_empty());
            }
            assert_eq!(plan.exits().len(), 3);
            check(
                match transfer {
                    "return" => Exit::Return(jump),
                    "continue" => Exit::Continue(jump),
                    _ => Exit::Break(jump),
                },
                early,
                &actions,
            );
            check(
                Exit::Fallthrough,
                UnitDropPoint::AfterStatement(loop_body),
                &element_actions,
            );
            check(
                Exit::Exhaustion,
                UnitDropPoint::LoopExit(loop_id),
                &provider,
            );
            let exp_span =
                |id: UnitExpressionId| app.ast().expressions().get(id.expression()).unwrap().span();
            let exact_end = |binding| {
                let mut rows = facts
                    .ends()
                    .iter()
                    .filter(|row| row.binding() == binding && row.point() != early);
                let row = rows.next().expect("actual lexical binding End");
                assert!(rows.next().is_none());
                let UnitDropPoint::AfterStatement(statement) = row.point() else {
                    panic!("child/parent binding must outlive provider exit");
                };
                app.ast()
                    .statements()
                    .get(statement.statement())
                    .unwrap()
                    .span()
                    .end()
            };
            let child_end = exact_end(child.binding());
            let parent_end = exact_end(parent.binding());
            assert!(exp_span(expr("readChild(child)")).end() < child_end);
            assert!(child_end < exp_span(expr("readParent(parent)")).start());
            assert!(exp_span(expr("readParent(parent)")).end() < parent_end);
            let move_call = expr("consume(xs)");
            assert!(parent_end < exp_span(move_call).start());
            let actual_moves = owned
                .ownership()
                .value_deliveries()
                .iter()
                .filter(|row| {
                    row.kind() == UnitValueDeliveryKind::Move && row.place() == Some(owner)
                })
                .map(|row| row.call())
                .collect::<Vec<_>>();
            assert_eq!(actual_moves, [move_call]);
            let view =
                owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned)
                    .unwrap();
            let entry = declaration(&names, "app", "main");
            let (program, entry) =
                crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, entry)
                    .expect("ordinary derived provider Refine lowering");
            crate::ssa::verify::verify_program(&program).unwrap();
            assert_physical_loop(
                &program,
                entry,
                exp_span(expr("take(xs,3)")),
                exp_span(expr("drop(parent,1)")),
                exp_span(jump),
                transfer,
            );
            if comparison {
                use crate::ssa::model::{
                    ComparisonOperator, EntityId, Operation, ScalarConstant, TerminatorKind,
                };
                let module = program.module(entry.module()).unwrap();
                let main = module.function(entry).unwrap();
                let functions: Vec<_> = main
                    .instructions
                    .iter()
                    .filter_map(|inst| {
                        let Operation::DirectCall { callee, .. } = inst.operation else {
                            return None;
                        };
                        let body = module.function(callee)?;
                        body.instructions
                            .iter()
                            .any(|inst| {
                                inst.origin.span() == exp_span(expr("drop(parent,1)"))
                                    && matches!(inst.operation, Operation::RangeCall { .. })
                            })
                            .then_some(callee)
                    })
                    .collect();
                let [first, second] = functions.as_slice() else {
                    panic!("actual derived route for both entries");
                };
                assert_eq!(first, second);
                let run = module.function(*first).unwrap();
                let compares: Vec<_> = run.instructions.iter().filter(|inst| {
                    matches!(inst.operation, Operation::Compare { operator: ComparisonOperator::Equal, right, .. }
                        if run.instructions.iter().any(|value| value.results.as_slice() == [EntityId::Value(right)]
                            && value.operation == Operation::Constant(ScalarConstant::Boolean(true))))
                }).collect();
                let [compare] = compares.as_slice() else {
                    panic!("one actual Boolean equality");
                };
                let [EntityId::Value(condition)] = compare.results.as_slice() else {
                    panic!("guard result");
                };
                assert!(run.blocks.iter().filter_map(|block| block.terminator.as_ref()).any(|term|
                    matches!(term.kind, TerminatorKind::Conditional { condition: actual, .. } if actual == *condition)));
            }
            let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
            use crate::native_tests::boxed_enum_tests::{
                assert_success, run_counted_allocations_in_order,
            };
            assert_success(
                &run_counted_allocations_in_order(&llvm, &[0, 1]),
                match transfer {
                    "return" => b"nine\nnine\neleven\nchild\nparent\nowner\n",
                    "continue" => {
                        b"nine\neleven\nchild\nparent\nowner\nnine\neleven\nchild\nparent\nowner\n"
                    }
                    _ => b"nine\nchild\nparent\nowner\nnine\neleven\nchild\nparent\nowner\n",
                },
            );
        }
    }
}

fn assert_physical_loop(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    parent_span: lang_frontend::source::Span,
    child_span: lang_frontend::source::Span,
    transfer_span: lang_frontend::source::Span,
    transfer: &str,
) {
    use crate::ssa::model::*;
    use std::collections::BTreeSet;
    let module = program.module(entry.module()).unwrap();
    let called = |callee| module.function(callee).unwrap().name.as_str();
    let scans = module
        .function(entry)
        .unwrap()
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::DirectCall { callee, .. } if called(callee).contains("scan") => Some(callee),
            _ => None,
        })
        .collect::<Vec<_>>();
    let [first, second] = scans.as_slice() else {
        panic!("two real scan invocations");
    };
    assert_eq!(first, second);
    let scan = module.function(*first).unwrap();
    let owned = scan
        .instructions
        .iter()
        .filter_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerConstruct { elements, .. }, [EntityId::Value(owner)])
                if elements.len() == 3 =>
            {
                Some(*owner)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [owner] = owned.as_slice() else {
        panic!("one original backing List");
    };
    let forms = [parent_span, child_span].map(|span| {
        let formed = scan
            .instructions
            .iter()
            .find(|inst| {
                inst.origin.span() == span && matches!(inst.operation, Operation::RangeCall { .. })
            })
            .expect("real exact provider descriptor");
        let [EntityId::Value(view), EntityId::Loan(protection)] = formed.results.as_slice() else {
            panic!("owned descriptor and shared protection");
        };
        let Operation::RangeCall { source, .. } = formed.operation else {
            unreachable!()
        };
        (*view, *protection, source)
    });
    assert_ne!(forms[0], forms[1]);
    let inputs = actual_block_inputs(scan);
    let physical = |entity| original_transport(entity, &inputs);
    let branch = scan
        .blocks
        .iter()
        .find(|block| block.terminator.as_ref().unwrap().origin.span() == transfer_span)
        .expect("real local transfer terminator");
    let definition = |entity| {
        let entity = physical(entity);
        scan.instructions
            .iter()
            .find(|inst| inst.results.contains(&entity))
            .expect("one real producing instruction")
    };
    let root_of_shared_loan = |loan| {
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = definition(EntityId::Loan(loan)).operation
        else {
            panic!("actual shared acquisition")
        };
        let Operation::RootPlace { owner } = definition(EntityId::Place(place)).operation else {
            panic!("actual owning root")
        };
        physical(EntityId::Value(owner))
    };
    if transfer == "return" {
        assert!(matches!(
            branch.terminator.as_ref().unwrap().kind,
            TerminatorKind::Return { .. }
        ));
        assert_eq!(root_of_shared_loan(forms[0].2), EntityId::Value(*owner));
        assert_eq!(root_of_shared_loan(forms[1].2), EntityId::Value(forms[0].0));

        let child_formation_block = scan
            .blocks
            .iter()
            .find_map(|block| {
                let produced = block.instructions.iter().position(|&id| {
                    scan.instruction(id)
                        .unwrap()
                        .results
                        .contains(&EntityId::Value(forms[1].0))
                })?;
                Some((block, produced))
            })
            .expect("real child RangeCall location");
        let (formation_block, formation) = child_formation_block;
        let formation_ends = formation_block.instructions[formation + 1..]
            .iter()
            .map(|&id| scan.instruction(id).unwrap())
            .take_while(|inst| matches!(inst.operation, Operation::BorrowEnd { .. }));
        assert_eq!(
            formation_ends
                .filter(|inst| {
                    matches!(inst.operation, Operation::BorrowEnd { loan } if loan == forms[1].2)
                })
                .count(),
            1,
            "metadata belongs to the actual call retirement prefix"
        );
        assert_eq!(scan.instructions.iter().filter(|inst| {
            matches!(inst.operation, Operation::BorrowEnd { loan } if physical(EntityId::Loan(loan)) == EntityId::Loan(forms[1].2))
        }).count(), 1, "child metadata input ends once at formation, not again on Return");

        let (provider, element) = provider_element(scan);
        assert_eq!(root_of_shared_loan(provider), EntityId::Value(forms[1].0));

        let actual = branch
            .instructions
            .iter()
            .map(|&id| scan.instruction(id).unwrap());
        let events = actual
            .filter_map(|inst| match &inst.operation {
                Operation::RangeEnd { view, source } => {
                    let identity = (
                        physical(EntityId::Value(*view)),
                        physical(EntityId::Loan(*source)),
                    );
                    match identity {
                        id if id == (EntityId::Value(forms[1].0), EntityId::Loan(forms[1].1)) => {
                            Some("child-range")
                        }
                        id if id == (EntityId::Value(forms[0].0), EntityId::Loan(forms[0].1)) => {
                            Some("parent-range")
                        }
                        id => panic!("unexpected early RangeEnd {id:?}"),
                    }
                }
                Operation::BorrowEnd { loan }
                    if physical(EntityId::Loan(*loan)) == EntityId::Loan(element) =>
                {
                    Some("element")
                }
                Operation::BorrowEnd { loan }
                    if physical(EntityId::Loan(*loan)) == physical(EntityId::Loan(provider)) =>
                {
                    Some("provider")
                }
                Operation::BorrowEnd { loan }
                    if physical(EntityId::Loan(*loan)) == EntityId::Loan(forms[0].2) =>
                {
                    Some("parent-source")
                }
                Operation::Drop { owner: dropped } => {
                    assert_eq!(physical(EntityId::Value(*dropped)), EntityId::Value(*owner));
                    Some("owner")
                }
                Operation::DirectCall { callee, .. } => {
                    panic!("early return must not call {}", called(*callee))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            events,
            [
                "element",
                "provider",
                "child-range",
                "parent-range",
                "parent-source",
                "owner"
            ]
        );
        assert_eq!(
            scan.instructions
                .iter()
                .filter(|inst| matches!(inst.operation, Operation::RangeEnd { .. }))
                .count(),
            4
        );
        return;
    }
    let exhausted = if transfer == "continue" {
        let pair = provider_element(scan);
        assert_eq!(root_of_shared_loan(pair.0), EntityId::Value(forms[1].0));
        continuing_exhaustion(scan, transfer_span, pair, physical)
    } else {
        let TerminatorKind::Branch(target) = &branch.terminator.as_ref().unwrap().kind else {
            panic!("break jumps to local loop exit");
        };
        assert!(branch.instructions.iter().any(|id| matches!(
            scan.instruction(*id).unwrap().operation,
            Operation::BorrowEnd { .. }
        )));
        assert!(branch.instructions.iter().all(|id| !matches!(
            scan.instruction(*id).unwrap().operation,
            Operation::RangeEnd { .. } | Operation::Drop { .. }
        )));
        target.clone()
    };
    let mut end_entities = BTreeSet::new();
    let mut scan_events = Vec::new();
    let mut visited = BTreeSet::new();
    let mut edge = exhausted;
    loop {
        assert!(visited.insert(edge.target));
        let successor = scan.block(edge.target).unwrap();
        for inst in successor
            .instructions
            .iter()
            .map(|id| scan.instruction(*id).unwrap())
        {
            match &inst.operation {
                Operation::RangeEnd { view, source } => {
                    let pair = (
                        physical(EntityId::Value(*view)),
                        physical(EntityId::Loan(*source)),
                    );
                    let at = forms
                        .iter()
                        .position(|&(v, l, _)| pair == (EntityId::Value(v), EntityId::Loan(l)))
                        .unwrap_or_else(|| panic!(
                            "RangeEnd raw=({view:?},{source:?}) resolves to {pair:?}, expected qualified parent={:?} child={:?}; actual incoming={inputs:?}",
                            forms[0], forms[1]
                        ));
                    assert!(end_entities.insert(at));
                    scan_events.push(if at == 0 { "end-parent" } else { "end-child" });
                }
                Operation::DirectCall {
                    callee, arguments, ..
                } if called(*callee).contains("readChild") => {
                    assert_eq!(arguments.len(), 1);
                    scan_events.push("read-child");
                }
                Operation::DirectCall {
                    callee, arguments, ..
                } if called(*callee).contains("readParent") => {
                    assert_eq!(arguments.len(), 1);
                    scan_events.push("read-parent");
                }
                Operation::DirectCall {
                    callee, arguments, ..
                } if called(*callee).contains("consume") => {
                    assert_eq!(
                        arguments.iter().copied().map(physical).collect::<Vec<_>>(),
                        [EntityId::Value(*owner)]
                    );
                    scan_events.push("move-owner");
                }
                Operation::Drop { owner: dropped } => {
                    assert_ne!(physical(EntityId::Value(*dropped)), EntityId::Value(*owner))
                }
                _ => {}
            }
        }
        match &successor.terminator.as_ref().unwrap().kind {
            TerminatorKind::Branch(next) => edge = next.clone(),
            TerminatorKind::Return { .. } => break,
            other => panic!("break must reach shared nonloop continuation: {other:?}"),
        }
    }
    assert_eq!(
        scan_events,
        [
            "read-child",
            "end-child",
            "read-parent",
            "end-parent",
            "move-owner"
        ]
    );
    assert_eq!(
        scan.instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::RangeEnd { .. }))
            .count(),
        2,
        "normal exhaustion and break must share the same two physical lexical retirements"
    );
}

fn provider_element(
    scan: &crate::ssa::model::Function,
) -> (crate::ssa::model::LoanId, crate::ssa::model::LoanId) {
    use crate::ssa::model::*;
    let projects = scan
        .instructions
        .iter()
        .filter(|inst| matches!(inst.operation, Operation::RangeElementPlace { .. }))
        .collect::<Vec<_>>();
    let [project] = projects.as_slice() else {
        panic!("one real projected element");
    };
    let Operation::RangeElementPlace { view: provider, .. } = project.operation else {
        unreachable!()
    };
    let elements = scan
        .instructions
        .iter()
        .filter_map(|inst| match inst.operation {
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } if project.results == [EntityId::Place(place)] => {
                let [EntityId::Loan(element)] = inst.results.as_slice() else {
                    panic!("one real element loan");
                };
                Some(*element)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let [element] = elements.as_slice() else {
        panic!("one acquisition of child element");
    };

    (provider, *element)
}

fn continuing_exhaustion(
    scan: &crate::ssa::model::Function,
    jump: lang_frontend::source::Span,
    (provider, element): (crate::ssa::model::LoanId, crate::ssa::model::LoanId),
    physical: impl Fn(crate::ssa::model::EntityId) -> crate::ssa::model::EntityId,
) -> crate::ssa::model::Edge {
    use crate::ssa::model::*;
    use std::collections::{BTreeMap, BTreeSet};
    let provider = physical(EntityId::Loan(provider));
    let length = scan
        .instructions
        .iter()
        .find_map(|inst| {
            let Operation::RangeLength { view } = inst.operation else {
                return None;
            };
            (physical(view) == provider).then_some(inst.results[0])
        })
        .expect("range length of the actual provider");
    let (header, cursor, exhausted) = scan
        .blocks
        .iter()
        .find_map(|block| {
            let TerminatorKind::Conditional {
                condition,
                when_false,
                ..
            } = &block.terminator.as_ref()?.kind
            else {
                return None;
            };
            block.instructions.iter().find_map(|id| {
                let inst = scan.instruction(*id)?;
                let Operation::Compare {
                    operator: ComparisonOperator::LessThan,
                    left,
                    right,
                } = inst.operation
                else {
                    return None;
                };
                (physical(EntityId::Value(right)) == length
                    && inst.results == [EntityId::Value(*condition)])
                .then_some((block.id, EntityId::Value(left), when_false.clone()))
            })
        })
        .expect("exact cursor guard of the checked child provider");
    let control = scan
        .blocks
        .iter()
        .find_map(|block| {
            let term = block.terminator.as_ref()?;
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &term.kind
            else {
                return None;
            };
            let span = term.origin.span();
            (block.id != header
                && span.source_id() == jump.source_id()
                && span.start() < jump.start()
                && span.end() > jump.end())
            .then_some([when_true, when_false])
        })
        .expect("real if(stop) controlling continue");
    let walk = |mut edge: Edge, expect_jump| {
        let mut seen = BTreeSet::new();
        let mut aliases = BTreeMap::new();
        let mut ended = Vec::new();
        let mut advances = Vec::new();
        let mut jumped = false;
        loop {
            let block = scan.block(edge.target).unwrap();
            assert!(seen.insert(block.id));
            let forwarded = edge
                .arguments
                .iter()
                .map(|id| aliases.get(id).copied().unwrap_or(*id))
                .collect::<Vec<_>>();
            if block.id == header {
                let slot = block
                    .parameters
                    .iter()
                    .position(|id| *id == cursor)
                    .expect("actual cursor header phi");
                let [next] = advances.as_slice() else {
                    panic!("one cursor advance");
                };
                assert_eq!(forwarded[slot], *next);
                for (&parameter, &argument) in block.parameters.iter().zip(&edge.arguments) {
                    // The cursor is a real recurrence with multiple origins,
                    // unlike the invariant provider carried by loan parameters.
                    if matches!(parameter, EntityId::Loan(_)) && physical(parameter) == provider {
                        assert_eq!(physical(argument), provider);
                    }
                }
                break;
            }
            aliases.extend(block.parameters.iter().copied().zip(forwarded));
            for inst in block
                .instructions
                .iter()
                .map(|id| scan.instruction(*id).unwrap())
            {
                match inst.operation {
                    Operation::BorrowEnd { loan } => ended.push(physical(EntityId::Loan(loan))),
                    Operation::Binary {
                        operator: BinaryOperator::Add,
                        ..
                    } => {
                        let [next] = inst.results.as_slice() else {
                            panic!("actual advance value");
                        };
                        advances.push(*next);
                    }
                    Operation::DirectCall { .. }
                    | Operation::RangeCall { .. }
                    | Operation::RangeEnd { .. }
                    | Operation::Drop { .. } => {
                        panic!(
                            "no extra dispatch, formation or backing retirement on either backedge"
                        );
                    }
                    _ => {}
                }
            }
            let term = block.terminator.as_ref().unwrap();
            let TerminatorKind::Branch(next) = &term.kind else {
                panic!("edge must re-enter original header");
            };
            if term.origin.span() == jump {
                assert!(!jumped);
                jumped = true;
            }
            edge = next.clone();
        }
        assert_eq!(jumped, expect_jump);
        assert_eq!(
            ended,
            [EntityId::Loan(element)],
            "only this iteration's actual element ends"
        );
    };
    walk(control[0].clone(), true);
    walk(control[1].clone(), false);
    let first = scan.block(exhausted.target).unwrap();
    let provider_ends = first
        .instructions
        .iter()
        .filter(|id| {
            matches!(
                scan.instruction(**id).unwrap().operation,
                Operation::BorrowEnd { loan } if physical(EntityId::Loan(loan)) == provider
            )
        })
        .count();
    assert_eq!(provider_ends, 1, "only exhaustion ends actual provider");
    exhausted
}

// Follow actual predecessor edges even before the selected break block. For
// invariant carriers, the loop recurrence contributes no new physical root;
// every genuine entry path must agree on the single originating entity.
fn actual_block_inputs(
    caller: &crate::ssa::model::Function,
) -> std::collections::BTreeMap<crate::ssa::model::EntityId, Vec<crate::ssa::model::EntityId>> {
    use crate::ssa::model::*;
    let mut inputs = std::collections::BTreeMap::<EntityId, Vec<EntityId>>::new();
    for predecessor in &caller.blocks {
        let term = &predecessor.terminator.as_ref().unwrap().kind;
        let edges: &[&Edge] = match term {
            TerminatorKind::Branch(edge) => &[edge],
            TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } => &[when_true, when_false],
            TerminatorKind::Return { .. } => &[],
            other => panic!("unexpected fixture CFG predecessor: {other:?}"),
        };
        for edge in edges {
            let destination = caller.block(edge.target).unwrap();
            assert_eq!(destination.parameters.len(), edge.arguments.len());
            for (&parameter, &argument) in destination.parameters.iter().zip(&edge.arguments) {
                inputs.entry(parameter).or_default().push(argument);
            }
        }
    }
    inputs
}

fn original_transport(
    entity: crate::ssa::model::EntityId,
    inputs: &std::collections::BTreeMap<
        crate::ssa::model::EntityId,
        Vec<crate::ssa::model::EntityId>,
    >,
) -> crate::ssa::model::EntityId {
    let mut pending = vec![entity];
    let mut seen = std::collections::BTreeSet::new();
    let mut originals = std::collections::BTreeSet::new();
    while let Some(id) = pending.pop() {
        if seen.insert(id) {
            if let Some(incoming) = inputs.get(&id) {
                pending.extend(incoming.iter().copied());
            } else {
                originals.insert(id);
            }
        }
    }
    assert_eq!(
        originals.len(),
        1,
        "physical {entity:?} must have exactly one origin: {originals:?}; real aliases {seen:?}"
    );
    originals.into_iter().next().unwrap()
}
