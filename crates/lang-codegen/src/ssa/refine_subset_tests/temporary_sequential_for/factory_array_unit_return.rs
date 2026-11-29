//! Bare Unit return retires the actual factory Array provider.

use super::literal_array_exits::enter_element_end;

#[test]
fn factory_array_unit_return_keeps_argument_loan_and_provider_cleanup_distinct() {
    use super::super::routing::from_same_producer;
    use crate::ssa::{
        borrow_memory_test_support::borrowed_cleanup_carrier::instructions,
        model::{EntityId, LoanKind, Operation, TerminatorKind},
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, declaration, parsed},
        verify::verify_program,
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput,
        ownership_checking::{
            UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Action,
            UnitIterationExitKind as Exit, UnitLoanTarget,
        },
        parser::Expression,
        source::SourceMap,
        type_checking::{UnitExpressionId, UnitSequentialIterationBinding, standard_environments},
    };

    const SOURCE: &str = r#"fun make(seed: Int): Array<Int> {
    println("make")
    return arrayOf(seed, 8)
}
fun f(stop: Boolean): Unit {
    for (item in make(7)) {
        if (stop) { return }
        println("visit")
    }
}
fun main(): Unit { f(true); println("between"); f(false) }"#;
    let mut sources = SourceMap::new();
    let text = format!("package p\n{SOURCE}");
    let (source, file) = parsed(&mut sources, "p/main.ko", &text);
    let inputs = [SourceUnitInput::new("root", "p/main.ko", source, &file)];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let [plan] = owned.ownership().iterations() else {
        panic!("one standalone iteration");
    };
    let descriptor = plan.descriptor();
    let provider = descriptor.source();
    let loop_id = descriptor.statement();
    assert_eq!(plan.source(), Some(&UnitLoanTarget::Temporary(provider)));
    let UnitSequentialIterationBinding::Name(binding) = descriptor.binding() else {
        panic!("actual element binding");
    };
    let (jump, jump_span) = file
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| {
            matches!(node.payload(), Expression::Return { value: None, .. }).then_some((
                UnitExpressionId::new(provider.source_unit(), id),
                node.span(),
            ))
        })
        .expect("original bare return, not the factory's value return");
    let row = plan
        .exits()
        .iter()
        .find(|exit| exit.kind() == Exit::Return(jump))
        .unwrap();
    let [
        Action::FinishProvider(finished),
        Action::EndSource(ended),
        Action::Drop(drop),
    ] = enter_element_end(row.actions(), loop_id, *binding)
    else {
        panic!("one closed provider, followed by its original drop");
    };
    assert_eq!((*finished, *ended), (loop_id, loop_id));
    assert_eq!(row.point(), UnitDropPoint::ControlTransfer(jump));
    assert_eq!(
        (drop.point(), drop.target()),
        (row.point(), UnitDropTarget::Temporary(provider))
    );

    let (lowered, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &types,
            &typed,
            &owned,
            declaration(&names, "p", "f"),
        )
    });
    assert!(
        routed.iter().any(|name| name.starts_with("koven.p.f.d")),
        "{routed:?}"
    );
    let (program, entry) = lowered.expect("ordinary Refine");
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let f = module.function(entry).unwrap();
    let factory = module
        .functions
        .iter()
        .find(|func| func.name.starts_with("koven.p.make.d"))
        .unwrap();
    let [call] = f
        .instructions
        .iter()
        .filter(|inst| {
            matches!(
                inst.operation, Operation::DirectCall { callee, .. } if callee == factory.id
            )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one direct factory call");
    };
    let [root_owner @ EntityId::Value(owner)] = call.results.as_slice() else {
        panic!("owned Array result");
    };
    let Operation::DirectCall { arguments, .. } = &call.operation else {
        unreachable!()
    };
    let [EntityId::Loan(argument)] = arguments.as_slice() else {
        panic!("real short Borrow argument");
    };
    let prefix = instructions(f, call.block).unwrap();
    let dispatch = prefix.iter().position(|inst| inst.id == call.id).unwrap();
    let [ended] = prefix
        .iter()
        .enumerate()
        .filter_map(|(i, inst)| {
            (inst.operation == Operation::BorrowEnd { loan: *argument }).then_some(i)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("the actual call argument ends once");
    };
    let (open, root) = prefix
        .iter()
        .enumerate()
        .find_map(
            |(i, inst)| match (&inst.operation, inst.results.as_slice()) {
                (Operation::RootPlace { owner: actual }, [EntityId::Place(place)])
                    if actual == owner =>
                {
                    Some((i, *place))
                }
                _ => None,
            },
        )
        .unwrap();
    assert!(dispatch < ended && ended < open);
    let shared_of = |place| {
        f.instructions
            .iter()
            .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
                (
                    Operation::BorrowBegin {
                        place: at,
                        kind: LoanKind::Shared,
                    },
                    [loan @ EntityId::Loan(_)],
                ) if *at == place => Some(*loan),
                _ => None,
            })
            .unwrap()
    };
    let source_loan = shared_of(root);
    let element = f
        .instructions
        .iter()
        .find_map(|inst| match (&inst.operation, inst.results.as_slice()) {
            (Operation::ContainerElementPlace { owner, .. }, [EntityId::Place(place)])
                if from_same_producer(f, *owner, source_loan) =>
            {
                Some(*place)
            }
            _ => None,
        })
        .unwrap();
    let element_loan = shared_of(element);
    let early = f
        .blocks
        .iter()
        .find(|block| {
            block.terminator.as_ref().is_some_and(|term| {
                term.origin.span() == jump_span
                    && matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty())
            })
        })
        .expect("actual caller return, not provider exhaustion");
    let sequence = instructions(f, early.id)
        .unwrap()
        .into_iter()
        .filter_map(|i| match i.operation {
            Operation::BorrowEnd { loan }
                if from_same_producer(f, EntityId::Loan(loan), element_loan) =>
            {
                Some("element")
            }
            Operation::BorrowEnd { loan }
                if from_same_producer(f, EntityId::Loan(loan), source_loan) =>
            {
                Some("source")
            }
            Operation::Drop { owner }
                if from_same_producer(f, EntityId::Value(owner), *root_owner) =>
            {
                Some("factory result")
            }
            Operation::BorrowEnd { loan }
                if from_same_producer(f, EntityId::Loan(loan), EntityId::Loan(*argument)) =>
            {
                Some("duplicate argument end")
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(sequence, ["element", "source", "factory result"]);
    assert_eq!(f.instructions.iter().filter(|i| matches!(i.operation,
        Operation::Drop { owner } if from_same_producer(f, EntityId::Value(owner), *root_owner)
    )).count(), 2, "one drop on return and one on exhaustion");

    #[cfg(target_os = "macos")]
    {
        let output =
            crate::native_tests::emit_link_and_run("factory-int-array-return.ko", SOURCE, "main");
        crate::native_tests::boxed_enum_tests::assert_success(
            &output,
            b"make\nbetween\nmake\nvisit\nvisit\n",
        );
    }
}
