//! One exact original operand-return control, without its old nullable anchor.
use super::{Counts, SymbolKind, UnitSource, observe};
use crate::ssa::{
    map_provider_exits_pipeline_tests::{OrdinaryGraph as Graph, one_query as one},
    model::{
        BlockId, EntityId, EntityType, Function, Instruction, LoanKind, Operation, Origin,
        PlaceAccess, ScalarConstant, SsaTypeKind, TerminatorKind,
    },
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    parser::Expression,
    source::Span,
    type_checking::{BuiltinType, ParameterMode, UnitCallTarget, UnitExpressionId},
};
use std::collections::{BTreeMap, BTreeSet};

fn original() -> &'static str {
    include_str!("../../unit_field_borrow_tests.rs")
        .split_once("fn comparison_operand_return_keeps_evaluation_order_on_both_unit_routes() {")
        .unwrap()
        .1
        .split_once("let source = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

fn within(whole: Span, site: Span) -> bool {
    whole.source_id() == site.source_id()
        && whole.start() <= site.start()
        && site.end() <= whole.end()
}

fn exact_route(function: &Function, routes: &Counts, layout: &str, scope: &str) -> bool {
    let span = function.origin.span();
    let key = (function.name.clone(), span.start(), span.end());
    let actual: Vec<_> = routes
        .iter()
        .filter_map(|(&path, rows)| rows.contains(&key).then_some(path))
        .collect();
    let [route] = actual.as_slice() else {
        panic!("one actual ordinary route {key:?}: {actual:?}")
    };
    println!(
        "operand-bypass {layout} {scope}: {route} {:?} {span:?}",
        function.id()
    );
    *route == "refine"
}

fn value(row: &Instruction) -> EntityId {
    let [result @ EntityId::Value(_)] = row.results.as_slice() else {
        panic!("one actual value: {row:?}")
    };
    *result
}

// All-predecessor identity of a real Shared root loan; no same-type substitute.
fn loan_from(
    graph: &Graph<'_>,
    loan: EntityId,
    seed: EntityId,
) -> (
    crate::ssa::model::InstructionId,
    crate::ssa::model::InstructionId,
) {
    let begin = one(
        graph.instructions.iter().copied().filter(|row| {
            matches!(
                row.operation,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                }
            ) && row
                .results
                .iter()
                .any(|&v| graph.anchored(loan, &[v]).is_ok())
        }),
        "actual Shared loan producer",
    )
    .unwrap();
    let Operation::BorrowBegin { place, .. } = begin.operation else {
        unreachable!()
    };
    let root = one(
        graph.instructions.iter().copied().filter(|row| {
            matches!(row.operation, Operation::RootPlace { .. })
                && row
                    .results
                    .iter()
                    .any(|&v| graph.anchored(EntityId::Place(place), &[v]).is_ok())
        }),
        "actual loan root place",
    )
    .unwrap();
    let Operation::RootPlace { owner } = root.operation else {
        unreachable!()
    };
    graph.anchored(EntityId::Value(owner), &[seed]).unwrap();
    (root.id, begin.id)
}

fn source_literal<'a>(graph: &Graph<'a>, span: Span, constant: ScalarConstant) -> &'a Instruction {
    one(
        graph.instructions.iter().copied().filter(|row| {
            row.origin == Origin::Source(span)
                && row.operation == Operation::Constant(constant.clone())
        }),
        "one exact authored scalar literal",
    )
    .unwrap()
}

fn selected_root(mut current: EntityId, transport: &BTreeMap<EntityId, EntityId>) -> EntityId {
    let mut seen = BTreeSet::new();
    while let Some(&arg) = transport.get(&current) {
        assert!(
            seen.insert(current),
            "acyclic actual selected edge transport"
        );
        current = arg;
    }
    current
}

struct Selection<'f> {
    graph: Graph<'f>,
    flag: EntityId,
    flag_value: EntityId,
    if_span: Span,
    flag_span: Span,
}

impl<'f> Selection<'f> {
    fn condition(
        &self,
        input: EntityId,
        flag: bool,
        transported: &BTreeMap<EntityId, EntityId>,
        executed: &[&Instruction],
        depth: usize,
    ) -> bool {
        assert!(depth < 64, "bounded acyclic original condition");
        let input = selected_root(input, transported);
        if input == self.flag_value {
            if self.flag_value != self.flag {
                let read = self.graph.definition(input).unwrap();
                assert!(executed.iter().any(|row| row.id == read.id));
            }
            return flag;
        }
        let producer = self.graph.definition(input).unwrap();
        assert!(
            executed.iter().any(|row| row.id == producer.id),
            "predicate must actually execute"
        );
        match producer.operation {
            Operation::Constant(ScalarConstant::Boolean(v)) => v,
            Operation::BooleanNot { operand } => self.condition(
                EntityId::Value(operand),
                flag,
                transported,
                executed,
                depth + 1,
            ),
            ref op => panic!("unexpected actual short-circuit predicate {op:?}"),
        }
    }

    fn selected_path(&self, flag: bool) -> (Vec<&'f Instruction>, EntityId) {
        let mut current = self.graph.function.entry_block().unwrap();
        let mut seen = BTreeSet::<BlockId>::new();
        let mut transport = BTreeMap::new();
        let mut executed = Vec::new();
        let mut branch_flag = false;
        loop {
            assert!(seen.insert(current), "original acyclic CFG");
            executed.extend(self.graph.ops(current).unwrap());
            let term = self.graph.term(current).unwrap();
            assert!(term.abort.is_none());
            let edge = match &term.kind {
                TerminatorKind::Branch(edge) => edge,
                TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                } => {
                    if !branch_flag {
                        // The actual first authored inner if must branch on the
                        // exact incoming Boolean, not a same-type constant.
                        assert!(
                            term.origin == Origin::Source(self.if_span)
                                || term.origin == Origin::Source(self.flag_span)
                        );
                        assert_eq!(
                            selected_root(EntityId::Value(*condition), &transport),
                            self.flag_value
                        );
                        self.graph
                            .anchored(EntityId::Value(*condition), &[self.flag_value])
                            .unwrap();
                        assert_ne!(when_true.target, when_false.target);
                        self.graph
                            .incoming_from(when_true.target, &[current])
                            .unwrap();
                        self.graph
                            .incoming_from(when_false.target, &[current])
                            .unwrap();
                        branch_flag = true;
                    }
                    if self.condition(EntityId::Value(*condition), flag, &transport, &executed, 0) {
                        when_true
                    } else {
                        when_false
                    }
                }
                TerminatorKind::Return { values } => {
                    assert!(branch_flag, "the original Boolean was actually tested");
                    let [returned] = values.as_slice() else {
                        panic!("actual Int return")
                    };
                    let root = selected_root(EntityId::Value(*returned), &transport);
                    assert!(
                        executed.iter().any(|row| row.results.contains(&root)),
                        "actual return producer executed"
                    );
                    return (executed, root);
                }
                other => panic!("unexpected actual original path terminator {other:?}"),
            };
            let target = self.graph.block(edge.target).unwrap();
            // Graph::new authenticates every actual predecessor/column/definition
            // and type. Resolve the selected edge, never an arbitrary phi input.
            assert_eq!(target.parameters.len(), edge.arguments.len());
            for &parameter in &target.parameters {
                let incoming = self.graph.argument(edge, parameter).unwrap();
                assert!(transport.insert(parameter, incoming).is_none());
            }
            current = target.id;
        }
    }
}

fn one_source_expression(
    unit: &UnitSource,
    body: Span,
    text: &str,
) -> (lang_frontend::ast::ExpressionId, Span) {
    one(
        unit.parsed()
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (within(body, node.span()) && unit.sources().slice(node.span()) == Ok(text))
                    .then_some((id, node.span()))
            }),
        "one exact authored expression",
    )
    .unwrap()
}

#[test]
fn original_operand_bypass_keeps_actual_default_short_circuit_and_return_order() {
    let source = original();
    assert_eq!(source.matches("/*route*/").count(), 9);
    let mut all_refine = true;
    for rooted in [false, true] {
        let layout = if rooted { "Rooted" } else { "MemoryDocument" };
        let unit = if rooted {
            UnitSource::analyze_rooted("operand-exit.ko", source)
        } else {
            UnitSource::analyze("operand-exit.ko", source)
        }
        .expect("original full legal fixture");
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(source)
        );
        let declaration = |name| unit.declaration(name, SymbolKind::Function);
        let worker = declaration("exitsBeforeBypass");
        let main = declaration("main");
        let rhs = declaration("rhs");
        let span = unit.declaration_span(worker);
        let main_span = unit.declaration_span(main);
        let declared = &unit.names().names().index().declarations()[worker.index()];
        assert_eq!(declared.id(), worker);
        assert_eq!(declared.name_span().source_id(), span.source_id());
        let source_unit = declared.source_unit();
        let typed = unit.types();
        let boolean = typed.types().builtin(BuiltinType::Boolean).unwrap();
        let int = typed.types().builtin(BuiltinType::Int).unwrap();
        let signature = typed
            .signatures()
            .declaration(worker)
            .unwrap()
            .callable()
            .unwrap();
        let [formal] = signature.parameters() else {
            panic!("one original Boolean formal")
        };
        assert_eq!(formal.name(), Some("flag"));
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(formal.ty(), boolean);
        assert_eq!(signature.return_type(), int);
        assert!(signature.receiver().is_none());
        let flag_symbol = formal.symbol().unwrap();
        assert_eq!(flag_symbol.source_unit(), source_unit);
        assert_eq!(typed.symbol_type(flag_symbol), Some(boolean));

        let (inner_if, if_span) = one_source_expression(
            &unit,
            span,
            "if (flag) { println(\"left\"); return 41 } else true",
        );
        let (flag_id, flag_span) = one_source_expression(&unit, span, "flag");
        let ast = unit.parsed().ast();
        assert!(matches!(ast.expressions().get(inner_if).unwrap().payload(),
            Expression::If { condition, .. } if *condition == flag_id));
        let [reference] = unit.names().names().references_at(source_unit, flag_span) else {
            panic!("one exact original flag reference")
        };
        assert_eq!(
            reference.target(),
            &UnitReferenceTarget::Symbol(flag_symbol)
        );
        let (rhs_call, _) = one_source_expression(&unit, span, "rhs()");
        let rhs_call = UnitExpressionId::new(source_unit, rhs_call);
        assert_eq!(
            typed.call(rhs_call).unwrap().target(),
            UnitCallTarget::Declaration(rhs)
        );
        assert_ne!(unit.ownership().call_may_dispatch(rhs_call), Some(true));

        let (ret41, ret41_span) = one_source_expression(&unit, span, "return 41");
        let (ret7, ret7_span) = one_source_expression(&unit, span, "return 7");
        let ret_literal = |id| {
            let Expression::Return {
                value: Some(value), ..
            } = ast.expressions().get(id).unwrap().payload()
            else {
                panic!("actual authored return")
            };
            ast.expressions().get(*value).unwrap().span()
        };
        let lit41 = ret_literal(ret41);
        let lit7 = ret_literal(ret7);
        let (_, print_span) = one_source_expression(&unit, span, "println(\"left\")");
        let (_, text_span) = one_source_expression(&unit, span, "\"left\"");

        // Prefer actual full main. A failure in another of the nine workers
        // is reported, not silently treated as evidence of a full-main pass.
        // The unchanged original worker remains an ordinary SSA entry only.
        let (lowered, routes) = observe(|| unit.lower_entry(main));
        let ((program, output), routes, full_main) = match lowered {
            Ok(result) => (result, routes, true),
            Err(error) => {
                println!(
                    "operand-bypass {layout} full main SSA rejected: {error:?}; completed={routes:?}; trying original worker only"
                );
                let (result, worker_routes) = observe(|| unit.lower_entry(worker));
                (result.unwrap_or_else(|e| panic!("{layout}: original worker SSA rejected: {e:?}; completed={worker_routes:?}")), worker_routes, false)
            }
        };
        verify_program(&program).expect("actual ordinary SSA");
        if full_main {
            crate::llvm::render_verified_program_with_entry(&program, output)
                .expect("actual original main LLVM entry");
        } else {
            crate::llvm::render_verified_program(&program)
                .expect("actual original worker LLVM; no native wrapper");
        }
        let module = program.module(output.module()).unwrap();
        let target = one(
            module
                .functions
                .iter()
                .filter(|function| function.origin == Origin::Source(span)),
            "one actual source-qualified original worker",
        )
        .unwrap();
        all_refine &= exact_route(
            target,
            &routes,
            layout,
            if full_main {
                "full main"
            } else {
                "worker-only"
            },
        );
        if !full_main {
            assert_eq!(target.id(), output, "actual selected original worker entry");
        }
        let graph = Graph::new(target).unwrap();
        let root = target.entry_block().unwrap();
        let [actual_flag] = graph.block(root).unwrap().parameters.as_slice() else {
            panic!("one actual Boolean input")
        };
        let flag_type = target.entity(*actual_flag).unwrap().ty;
        let boolean_ssa = flag_type.semantic_type();
        assert_eq!(module.type_kind(boolean_ssa), Some(&SsaTypeKind::Boolean));
        assert_eq!(
            flag_type,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: boolean_ssa
            }
        );
        let read = one(
            graph.instructions.iter().copied().filter(|row| {
                row.origin == Origin::Source(flag_span)
                    && matches!(row.operation, Operation::Read { .. })
            }),
            "authored actual flag read",
        )
        .unwrap();
        let Operation::Read {
            source: PlaceAccess::Loan(input),
        } = read.operation
        else {
            panic!("actual Shared flag read")
        };
        graph
            .anchored(EntityId::Loan(input), &[*actual_flag])
            .unwrap();
        let flag_value = value(read);
        assert_eq!(
            target.entity(flag_value).unwrap().ty,
            EntityType::Value(boolean_ssa)
        );
        // No actual RHS dispatch from this worker; other original functions
        // are outside the selected assertion, and may have unrelated calls.
        assert!(
            target
                .instructions
                .iter()
                .all(|row| !matches!(row.operation, Operation::DirectCall { .. }))
        );
        assert!(!target.instructions.iter().any(|row| matches!(row.operation, Operation::BorrowEnd { loan } if EntityId::Loan(loan) == *actual_flag)));

        if full_main {
            let caller = module.function(output).unwrap();
            assert_eq!(caller.origin, Origin::Source(main_span));
            let caller_graph = Graph::with_abort(caller).unwrap();
            let calls: Vec<_> = caller_graph.instructions.iter().copied().filter(|row|
                matches!(row.operation, Operation::DirectCall { callee, .. } if callee == target.id())).collect();
            assert_eq!(calls.len(), 2);
            for flag in [true, false] {
                let spelling = format!("exitsBeforeBypass({flag})");
                let (call_id, call_span) = one_source_expression(&unit, main_span, &spelling);
                let actual = one(
                    calls
                        .iter()
                        .copied()
                        .filter(|row| row.origin == Origin::Source(call_span)),
                    "actual authored main call",
                )
                .unwrap();
                let descriptor = typed
                    .call(UnitExpressionId::new(source_unit, call_id))
                    .unwrap();
                assert_eq!(descriptor.target(), UnitCallTarget::Declaration(worker));
                let Expression::Call { arguments, .. } =
                    ast.expressions().get(call_id).unwrap().payload()
                else {
                    panic!("actual call AST")
                };
                let [arg] = arguments.as_slice() else {
                    panic!("one literal flag argument")
                };
                let source = ast.expressions().get(arg.value).unwrap().span();
                let seed = value(source_literal(
                    &caller_graph,
                    source,
                    ScalarConstant::Boolean(flag),
                ));
                let Operation::DirectCall {
                    receiver,
                    arguments,
                    ..
                } = &actual.operation
                else {
                    unreachable!()
                };
                assert!(receiver.is_none());
                let [argument @ EntityId::Loan(_)] = arguments.as_slice() else {
                    panic!("one actual Shared flag argument")
                };
                assert_eq!(caller.entity(*argument).unwrap().ty, flag_type);
                loan_from(&caller_graph, *argument, seed);
            }
        }

        let result41 = value(source_literal(&graph, lit41, ScalarConstant::Integer(41)));
        let result7 = value(source_literal(&graph, lit7, ScalarConstant::Integer(7)));
        assert_ne!(result41, result7);
        assert!(within(ret41_span, lit41) && within(ret7_span, lit7));
        let print = one(
            graph
                .instructions
                .iter()
                .copied()
                .filter(|row| matches!(row.operation, Operation::PrintString { .. })),
            "actual unique print",
        )
        .unwrap();
        assert_eq!(print.origin, Origin::Source(print_span));
        let Operation::PrintString { value: printed } = print.operation else {
            unreachable!()
        };
        let text = one(graph.instructions.iter().copied().filter(|row|
            row.origin == Origin::Source(text_span) && matches!(&row.operation, Operation::StringLiteral { bytes, .. } if bytes.as_slice() == b"left")),
            "actual authored left literal").unwrap();
        let owner = value(text);
        let (root, begin) = loan_from(&graph, EntityId::Loan(printed), owner);
        let end = one(
            graph.instructions.iter().copied().filter(
                |row| matches!(row.operation, Operation::BorrowEnd { loan } if loan == printed),
            ),
            "actual output loan end",
        )
        .unwrap();
        let drop = one(
            graph.instructions.iter().copied().filter(|row| {
                matches!(row.operation, Operation::Drop { owner: dropped }
            if graph.anchored(EntityId::Value(dropped), &[owner]).is_ok())
            }),
            "actual output owner drop",
        )
        .unwrap();
        let select = Selection {
            graph,
            flag: *actual_flag,
            flag_value,
            if_span,
            flag_span,
        };
        let (true_path, true_result) = select.selected_path(true);
        let (false_path, false_result) = select.selected_path(false);
        assert_eq!(true_result, result41);
        assert_eq!(false_result, result7);
        let position = |id| {
            true_path
                .iter()
                .position(|row| row.id == id)
                .expect("true-path actual output/cleanup instruction")
        };
        assert!(
            position(text.id) < position(root)
                && position(root) < position(begin)
                && position(begin) < position(print.id)
                && position(print.id) < position(end.id)
                && position(end.id) < position(drop.id)
        );
        assert!(false_path.iter().all(|row| !matches!(
            row.operation,
            Operation::PrintString { .. } | Operation::PrintLiteral { .. }
        ) && row.id != text.id
            && row.id != end.id
            && row.id != drop.id));
    }
    assert!(
        all_refine,
        "representative original worker must complete actual ordinary Refine in both layouts"
    );
}
