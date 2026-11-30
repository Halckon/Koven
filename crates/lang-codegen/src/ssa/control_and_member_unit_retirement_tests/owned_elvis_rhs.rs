//! Original nullable wrapper custody through the non-diverging Elvis RHS.
use crate::native_tests::boxed_enum_tests::{
    assert_success, lower_to_llvm, run_counted_allocations, unit_source::UnitSource,
};
use lang_frontend::name_resolution::SymbolKind;

const NAMED_NULLABLE_ELVIS_RHS_LOOP: &str =
    "class Node {}\nfun read(x: Node?) {}\nfun run(own x: Node?, flags: List<Boolean>, flag: Boolean) {
            val selected = x ?: if (flag) {
                for (_ in flags) { val used = read(x) }
                Node()
            } else Node()
        }";

#[test]
fn original_named_nullable_elvis_rhs_loop_uses_the_same_owner() {
    use crate::ssa::model::{EntityId, Operation, TerminatorKind};
    let unit = UnitSource::analyze("elvis-rhs-loop.ko", NAMED_NULLABLE_ELVIS_RHS_LOOP).unwrap();
    unit.assert_frontend_clean();
    let (lowered, routes) = crate::ssa::refine::observe_routing(|| {
        unit.lower_entry(unit.declaration("run", SymbolKind::Function))
    });
    let (program, entry) = lowered.unwrap();
    crate::ssa::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let run = module.function(entry).unwrap();
    assert!(routes.contains(&run.name));
    let block = |id| run.block(id).unwrap();
    let terminal = |id| &block(id).terminator.as_ref().unwrap().kind;
    let operations = |id| {
        block(id)
            .instructions
            .iter()
            .map(|id| run.instruction(*id).unwrap())
    };
    let entry = run.entry_block().unwrap();
    let original = block(entry).parameters[0];
    let TerminatorKind::NullableBranch {
        owner,
        view,
        when_null,
        when_non_null,
    } = terminal(entry)
    else {
        panic!("the tested wrapper controls the initial branch");
    };
    assert_eq!(EntityId::Value(*owner), original);
    assert_eq!(when_null.arguments[0], original);
    assert_eq!(when_non_null.arguments[0], original);
    let present = when_non_null.target;
    let present_ops = operations(present).collect::<Vec<_>>();
    let [take] = present_ops.as_slice() else {
        panic!("non-null edge only takes the actual payload");
    };
    assert_eq!(
        block(present).parameters.last(),
        Some(&EntityId::Loan(*view))
    );
    assert!(
        matches!(take.operation, Operation::NullableTake { owner, proof }
        if EntityId::Value(owner) == block(present).parameters[0] && proof == *view)
    );
    let TerminatorKind::Branch(result) = terminal(present) else {
        panic!("present result joins")
    };
    assert_eq!(result.arguments, take.results);
    let join = block(result.target);
    let EntityId::Value(result_owner) = join.parameters[0] else {
        panic!("actual result owner")
    };
    assert!(operations(join.id).any(|inst| inst.operation
        == Operation::Drop {
            owner: result_owner
        }));

    let rhs = when_null.target;
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = terminal(rhs)
    else {
        panic!("the null edge alone evaluates the fallback");
    };
    assert_eq!(when_true.arguments[0], block(rhs).parameters[0]);
    assert_eq!(when_false.arguments[0], block(rhs).parameters[0]);
    let skipped = when_false.target;
    assert!(operations(skipped).any(|inst|
        matches!(inst.operation, Operation::Drop { owner } if EntityId::Value(owner) == block(skipped).parameters[0])));
    let TerminatorKind::Branch(entered) = terminal(when_true.target) else {
        panic!("loop preheader")
    };
    assert_eq!(entered.arguments[0], block(when_true.target).parameters[0]);
    let header = entered.target;
    let TerminatorKind::Conditional {
        when_true: body,
        when_false: exhausted,
        ..
    } = terminal(header)
    else {
        panic!("real test for another iteration or exhaustion");
    };
    assert_eq!(body.arguments[0], block(header).parameters[0]);
    assert_eq!(exhausted.arguments[0], block(header).parameters[0]);
    let body_ops = operations(body.target).collect::<Vec<_>>();
    let call = body_ops
        .iter()
        .find(|inst| {
            unit.sources().slice(inst.origin.span()) == Ok("read(x)")
                && matches!(inst.operation, Operation::DirectCall { .. })
        })
        .unwrap();
    let Operation::DirectCall {
        callee, arguments, ..
    } = &call.operation
    else {
        unreachable!()
    };
    assert!(module.function(*callee).unwrap().name.contains(".read."));
    let [EntityId::Loan(read)] = arguments.as_slice() else {
        panic!("borrow the wrapper slot")
    };
    let begin = body_ops
        .iter()
        .find(|inst| inst.results == [EntityId::Loan(*read)])
        .unwrap();
    let Operation::BorrowBegin { place, .. } = begin.operation else {
        panic!("begin real call loan")
    };
    assert!(body_ops.iter().any(|inst| inst.results == [EntityId::Place(place)]
        && matches!(inst.operation, Operation::RootPlace { owner } if EntityId::Value(owner) == block(body.target).parameters[0])));
    assert!(body_ops.iter().any(|inst| inst.id.index() > call.id.index()
        && inst.operation == Operation::BorrowEnd { loan: *read }));
    assert!(
        !body_ops
            .iter()
            .any(|inst| matches!(inst.operation, Operation::Drop { .. }))
    );
    let TerminatorKind::Branch(backedge) = terminal(body.target) else {
        panic!("real loop backedge")
    };
    assert_eq!(backedge.target, header);
    assert_eq!(backedge.arguments[0], block(body.target).parameters[0]);
    assert!(operations(exhausted.target).any(|inst|
        matches!(inst.operation, Operation::Drop { owner } if EntityId::Value(owner) == block(exhausted.target).parameters[0])));
}

#[test]
fn original_named_nullable_elvis_rhs_loop_executes_each_owner_path_once() {
    let visible = NAMED_NULLABLE_ELVIS_RHS_LOOP.replace("fun read(x: Node?) {}",
        "fun read(x: Node?) { if (x == null) { println(\"read-null\") } else { println(\"wrong-owner\") } }");
    let program = format!(
        "{visible}\nfun entry(): Unit {{
        val flags = listOf(true, false)
        val empty = listOf<Boolean>()
        run(Node(), flags, true)
        println(\"present\")
        run(null, flags, false)
        println(\"skip\")
        run(null, empty, true)
        println(\"empty\")
        run(null, flags, true)
        println(\"done\")
    }}"
    );
    let ir = lower_to_llvm("elvis-rhs-loop.ko", &program);
    assert_success(
        &run_counted_allocations(&ir, 5),
        b"present\nskip\nempty\nread-null\nread-null\ndone\n",
    );
}
