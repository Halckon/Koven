//! Exact ordinary Range read before continue, with real edge identities.
use crate::ssa::unit_lower_test_support::{analyze, declaration, parsed};
use lang_frontend::{
    name_resolution::SourceUnitInput,
    ownership_checking::{
        LoanKind, UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
        UnitIterationExitKind as Exit, UnitIterationSourceAccess, UnitLoanTarget,
        UnitPreflightFacts, UnitValueDeliveryKind, owned_compilation_unit_view,
    },
    parser::{Expression, Statement},
    source::SourceMap,
    type_checking::{IterationProvider, UnitExpressionId, UnitStatementId, standard_environments},
};

const BRANCH: &str = "if(flag){read(part);continue}else{read(part)}";
const APP: &str = r#"package app
import koven.algorithms.take
fun read(part: View<Int>): Unit { if(part.size >= 0) { println("read") } }
fun consume(own root: List<Int>): Unit { if(root.size == 2) { println("owner") } }
fun scan(flag: Boolean): Unit {
    val root=listOf(7,9)
    block {
        borrow val part=take(root,2)
        for(item in part){if(flag){read(part);continue}else{read(part)}}
        read(part)
    }
    consume(root)
}
fun main(): Unit { scan(true); scan(false) }
"#;

#[test]
fn ordinary_named_range_read_continue_keeps_root_through_both_backedges() {
    let standard = include_str!("../../../../lang-std/koven/algorithms/ranges.ko");
    for (reverse, count) in [(false, 2), (true, 2), (false, 0), (true, 0)] {
        let source = APP.replace("take(root,2)", &format!("take(root,{count})"));
        let mut sources = SourceMap::new();
        let (std_id, std) = parsed(&mut sources, "ranges.ko", standard);
        let (app_id, app) = parsed(&mut sources, "app.ko", &source);
        let mut inputs = [
            SourceUnitInput::new("std", "koven/algorithms/ranges.ko", std_id, &std),
            SourceUnitInput::new("app", "app/main.ko", app_id, &app),
        ];
        if reverse {
            inputs.reverse();
        }
        let (names_env, mut types) = standard_environments();
        types.authorize_range_source(&sources, std_id).unwrap();
        types
            .authorize_range_extension_source(&sources, std_id)
            .unwrap();
        let (names, typed, owned) = analyze(&sources, &inputs, &names_env, &types);
        let unit = names
            .names()
            .index()
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == app_id)
            .unwrap()
            .id();
        let expr = |text: &str| {
            let mut matches = app
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| sources.slice(node.span()) == Ok(text));
            let (id, _) = matches.next().expect("one actual expression");
            assert!(matches.next().is_none(), "{text}");
            UnitExpressionId::new(unit, id)
        };
        let control = expr(BRANCH);
        let jump = expr("continue");
        let binding_source = expr(&format!("take(root,{count})"));
        let plans: Vec<_> = owned
            .ownership()
            .iterations()
            .iter()
            .filter(|plan| plan.descriptor().statement().source_unit() == unit)
            .collect();
        let [plan] = plans.as_slice() else {
            panic!("one actual named Range plan: {plans:?}")
        };
        let statement = plan.descriptor().statement();
        let Statement::For { source, body, .. } = app
            .ast()
            .statements()
            .get(statement.statement())
            .unwrap()
            .payload()
        else {
            panic!("actual For")
        };
        let body = UnitStatementId::new(unit, *body);
        assert_eq!(
            plan.descriptor().source(),
            UnitExpressionId::new(unit, *source)
        );
        assert_eq!(plan.descriptor().provider(), IterationProvider::RangeView);
        assert_eq!(plan.source_access(), UnitIterationSourceAccess::Shared);
        let Some(UnitLoanTarget::Place(named_range)) = plan.source() else {
            panic!("named actual Range source")
        };
        let binding = owned
            .ownership()
            .borrow_results()
            .bindings()
            .iter()
            .find(|fact| fact.binding() == named_range.root())
            .expect("named binding");
        assert_eq!(binding.initializer(), binding_source);
        assert!(binding.source_loan().is_some() && binding.parent().is_none());
        let UnitLoanTarget::Place(backing) = binding.origin() else {
            panic!("real backing root")
        };
        assert!(backing.is_root() && named_range.is_root() && named_range.root() != backing.root());

        let [element] = plan.bindings() else {
            panic!("one actual item")
        };
        let end_element = [
            Action::EndBinding {
                statement,
                symbol: element.symbol(),
            },
            Action::EndElement(statement),
        ];
        let check_edge = |kind, point, actions: &[Action]| {
            let mut rows = plan.exits().iter().filter(|row| row.kind() == kind);
            let row = rows
                .next()
                .unwrap_or_else(|| panic!("missing actual {kind:?} in {:?}", plan.exits()));
            assert!(rows.next().is_none());
            assert_eq!(row.point(), point);
            assert_eq!(row.actions(), actions);
        };
        assert_eq!(plan.exits().len(), 3, "only authentic iteration exits");
        check_edge(
            Exit::Continue(jump),
            UnitDropPoint::ControlTransfer(jump),
            &end_element,
        );
        check_edge(
            Exit::Fallthrough,
            UnitDropPoint::AfterStatement(body),
            &end_element,
        );
        check_edge(
            Exit::Exhaustion,
            UnitDropPoint::LoopExit(statement),
            &[
                Action::FinishProvider(statement),
                Action::EndSource(statement),
            ],
        );

        let mut reads = 0;
        for (call, node) in app
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| sources.slice(node.span()) == Ok("read(part)"))
        {
            let Expression::Call { arguments, .. } = node.payload() else {
                panic!("actual observer")
            };
            let [argument] = arguments.as_slice() else {
                panic!("one observer operand")
            };
            let call = UnitExpressionId::new(unit, call);
            let argument = UnitExpressionId::new(unit, argument.value);
            let mut loans = owned
                .ownership()
                .loans()
                .iter()
                .filter(|loan| loan.call() == call && loan.argument() == argument);
            let loan = loans.next().expect("genuine observer Shared loan");
            assert!(loans.next().is_none());
            assert_eq!(loan.kind(), LoanKind::Shared);
            assert_eq!(loan.target(), binding.origin());
            reads += 1;
        }
        assert_eq!(reads, 3);
        let named_end = owned
            .ownership()
            .borrow_results()
            .ends()
            .iter()
            .find(|row| row.binding() == named_range.root())
            .expect("final named Range lifetime");
        let UnitDropPoint::AfterStatement(scope) = named_end.point() else {
            panic!("end of containing lexical block")
        };
        let scope = app.ast().statements().get(scope.statement()).unwrap();
        assert!(sources.slice(scope.span()).unwrap().contains(BRANCH));
        let moved_call = expr("consume(root)");
        let mut transfers = owned.ownership().value_deliveries().iter().filter(|row| {
            row.call() == moved_call
                && row.kind() == UnitValueDeliveryKind::Move
                && row.place().is_some_and(|place| place == backing)
        });
        let transfer = transfers
            .next()
            .expect("one actual ownership delivery after Range closure");
        assert!(transfers.next().is_none());
        assert!(transfer.span().start() > scope.span().end());
        assert!(
            owned
                .ownership()
                .drops()
                .iter()
                .all(|drop| drop.target() != UnitDropTarget::Named(backing.root()))
        );
        assert!(
            owned
                .ownership()
                .named_range_observer_continuations()
                .contains_key(&statement),
            "only the exact sealed three-exit proof can authorize this observer"
        );
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &types, &typed, &owned).unwrap();
        let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
            crate::ssa::unit_lower::lower_owned_unit_with_entry(
                &view,
                declaration(&names, "app", "main"),
            )
        });
        let (program, entry) =
            lowered.expect("sealed continue observer lowers through the actual ordinary path");
        assert!(
            routes.iter().any(|name| name.contains(".scan.")),
            "must use Refine: {routes:?}"
        );
        crate::ssa::verify::verify_program(&program).unwrap();
        let span =
            |id: UnitExpressionId| app.ast().expressions().get(id.expression()).unwrap().span();
        assert_physical_edges(&program, entry, span(control), span(jump), None);
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry).unwrap();
        let expected = if count == 0 {
            b"read\nowner\nread\nowner\n".as_slice()
        } else {
            b"read\nread\nread\nowner\nread\nread\nread\nowner\n".as_slice()
        };
        use crate::native_tests::boxed_enum_tests::{
            assert_success, run_counted_allocations_in_order,
        };
        assert_success(&run_counted_allocations_in_order(&llvm, &[0, 1]), expected);
    }

    use super::super::super::local_control::support::{Pipeline, lower};
    for pipeline in [Pipeline::Unit, Pipeline::UnitReversed] {
        for wrong in [
            "if(!flag){read(part);continue}else{read(part)}",
            "if(flag){other(part);continue}else{read(part)}",
            "if(flag){read(part);read(part);continue}else{read(part)}",
            "if(flag){read(part);break}else{read(part)}",
            "if(flag){read(part);return}else{read(part)}",
            "if(flag){read(part)}else{read(part);continue}",
        ] {
            let consumer = APP
                .strip_prefix("package app\nimport koven.algorithms.take\n")
                .unwrap()
                .replace(BRANCH, wrong);
            let consumer = format!("{consumer}\nfun other(part: View<Int>): Unit {{}}");
            // Ordinary rejection for a true-arm return points to the actual
            // transfer token. Other unproved observer shapes reject the if.
            let rejected_span = if wrong.contains(";return}") {
                "return"
            } else {
                wrong
            };
            let lowered = lower(&consumer, rejected_span, pipeline);
            let error = lowered.result.err().expect("unproved near control");
            assert_eq!(error.kind, crate::ssa::LoweringErrorKind::UnsupportedNode);
            assert_eq!(error.span, Some(lowered.expected_span));
        }
    }
}

pub(super) fn assert_physical_edges(
    program: &crate::ssa::model::Program,
    entry: crate::ssa::model::FunctionId,
    control: lang_frontend::source::Span,
    jump: lang_frontend::source::Span,
    provider: Option<lang_frontend::source::Span>,
) {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};
    use std::collections::{BTreeMap, BTreeSet};
    let module = program.module(entry.module()).unwrap();
    let (scan, control_block, [yes, no]) = module
        .functions
        .iter()
        .find_map(|function| {
            function.blocks.iter().find_map(|block| {
                let terminal = block.terminator.as_ref()?;
                let TerminatorKind::Conditional {
                    when_true,
                    when_false,
                    ..
                } = &terminal.kind
                else {
                    return None;
                };
                (terminal.origin.span() == control).then_some((
                    function,
                    block,
                    [when_true, when_false],
                ))
            })
        })
        .expect("real scoped observer if");
    let element = scan
        .instructions
        .iter()
        .filter(|instruction| provider.is_none_or(|span| instruction.origin.span() == span))
        .find_map(
            |instruction| match (&instruction.operation, instruction.results.as_slice()) {
                (Operation::RangeElementPlace { .. }, [EntityId::Place(place)]) => Some(*place),
                _ => None,
            },
        )
        .expect("actual loop element place");
    let item = scan
        .instructions
        .iter()
        .find_map(
            |instruction| match (&instruction.operation, instruction.results.as_slice()) {
                (Operation::BorrowBegin { place, .. }, [EntityId::Loan(item)])
                    if *place == element =>
                {
                    Some(*item)
                }
                _ => None,
            },
        )
        .expect("actual loop element loan");
    let walk = |mut edge: crate::ssa::model::Edge, expect_continue| {
        let mut seen = BTreeSet::new();
        let mut aliases = BTreeMap::<EntityId, EntityId>::new();
        let mut observer = None;
        let mut ended = Vec::new();
        let mut jumped = false;
        loop {
            let target = scan.block(edge.target).unwrap();
            assert!(seen.insert(target.id));
            assert_ne!(target.id, control_block.id);
            let term = target.terminator.as_ref().unwrap();
            // The next conditional is the original has-next provider test,
            // not a second observer, exhaustion or a synthetic return edge.
            if matches!(term.kind, TerminatorKind::Conditional { .. }) {
                let read = observer.expect("one actual observer dispatch before backedge");
                assert_ne!(read, item);
                assert_eq!(ended, [read, item], "observer then actual element only");
                assert_eq!(jumped, expect_continue);
                return target.id;
            }
            let physical = |entity| aliases.get(&entity).copied().unwrap_or(entity);
            let incoming = target
                .parameters
                .iter()
                .copied()
                .zip(edge.arguments.iter().copied().map(physical))
                .collect::<Vec<_>>();
            aliases.extend(incoming);
            for instruction in target
                .instructions
                .iter()
                .map(|id| scan.instruction(*id).unwrap())
            {
                let physical = |entity| aliases.get(&entity).copied().unwrap_or(entity);
                match &instruction.operation {
                    Operation::DirectCall {
                        callee, arguments, ..
                    } => {
                        assert!(module.function(*callee).unwrap().name.contains(".read."));
                        let [argument] = arguments.as_slice() else {
                            panic!("exact one operand")
                        };
                        let EntityId::Loan(loan) = physical(*argument) else {
                            panic!("actual observer loan")
                        };
                        assert!(observer.replace(loan).is_none());
                    }
                    Operation::BorrowEnd { loan } => {
                        let EntityId::Loan(loan) = physical(EntityId::Loan(*loan)) else {
                            unreachable!()
                        };
                        ended.push(loan);
                    }
                    Operation::RangeEnd { .. } | Operation::Drop { .. } => {
                        panic!("no backing/Range retirement on backedge")
                    }
                    _ => {}
                }
            }
            let TerminatorKind::Branch(next) = &term.kind else {
                panic!("real iteration re-entry")
            };
            if term.origin.span() == jump {
                assert!(!jumped);
                jumped = true;
            }
            edge = next.clone();
        }
    };
    assert_eq!(
        walk(yes.clone(), true),
        walk(no.clone(), false),
        "both return to the same original header"
    );
    assert_eq!(
        scan.instructions
            .iter()
            .filter(|instruction| matches!(instruction.operation, Operation::RangeEnd { .. }))
            .count(),
        1
    );
}
