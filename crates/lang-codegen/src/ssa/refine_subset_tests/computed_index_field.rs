//! Source-qualified addition and both independent panic edges of an indexed field read.
use std::{os::unix::process::ExitStatusExt, process::Command};

use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
};

use crate::{
    llvm::entry::NativeEntryPlan,
    native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
    ssa::{
        model::{
            CheckedArithmeticOperator, EntityId, EntityType, LoanKind, Operation, Origin,
            PlaceAccess, ScalarConstant, TerminatorKind,
        },
        refine::observe_routing,
    },
};

#[test]
fn computed_copy_field_checked_add_once_before_bounds_read_and_success_drop() {
    let source = r#"
class Holder(val n: Int)
fun indexed(own xs: List<Holder>, i: Int): Int {
    return xs[i + 1].n
}
fun main(args: Array<String>): Unit {
    val i = if (args.size == 0) 0 else if (args.size == 1) 1 else 2147483647
    if (indexed(listOf(Holder(17), Holder(41)), i) == 41) {
        println("selected")
    }
}
"#;
    let unit = UnitSource::analyze("computed-copy-field.ko", source).unwrap();
    unit.assert_frontend_clean();
    let [(member, root)] = unit
        .ownership()
        .drops()
        .iter()
        .filter_map(|drop| {
            let (UnitDropPoint::AfterExpression(member), UnitDropTarget::Named(root)) =
                (drop.point(), drop.target())
            else {
                return None;
            };
            (unit.ownership().indexed_copy_field_owner(member) == Some(root))
                .then_some((member, root))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one checked member cleanup");
    };
    assert_eq!(
        unit.sources().slice(
            unit.parsed()
                .ast()
                .expressions()
                .get(member.expression())
                .unwrap()
                .span()
        ),
        Ok("xs[i + 1].n")
    );
    assert_eq!(
        unit.ownership()
            .drops()
            .iter()
            .filter(|drop| drop.target() == UnitDropTarget::Named(root))
            .count(),
        1
    );

    let main = unit.declaration("main", SymbolKind::Function);
    let (lowered, routes) = observe_routing(|| unit.lower_entry(main));
    let (program, entry) = lowered.expect("ordinary Unit with computed index");
    let module = program.module(entry.module()).unwrap();
    let f = module
        .functions
        .iter()
        .find(|function| function.name.contains(".indexed.d"))
        .unwrap();
    assert!(routes.contains(&f.name), "{routes:?}");
    let [arithmetic] = f
        .instructions
        .iter()
        .filter(|instruction| {
            matches!(
                instruction.operation,
                Operation::CheckedArithmetic {
                    operator: CheckedArithmeticOperator::Add,
                    ..
                }
            )
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one numeric evaluation");
    };
    let Origin::Source(arithmetic_span) = arithmetic.origin else {
        panic!("arithmetic source");
    };
    assert_eq!(unit.sources().slice(arithmetic_span), Ok("i + 1"));
    let [EntityId::Value(result), EntityId::Value(failed)] = arithmetic.results.as_slice() else {
        panic!("checked success and failure values");
    };
    let head = f.block(f.entry_block().unwrap()).unwrap();
    let [_, EntityId::Loan(formal)] = head.parameters.as_slice() else {
        panic!("Borrow Int ABI");
    };
    let Operation::CheckedArithmetic { left, right, .. } = arithmetic.operation else {
        unreachable!()
    };
    let definition = |value| {
        f.instructions
            .iter()
            .find(|instruction| instruction.results.contains(&EntityId::Value(value)))
            .unwrap()
    };
    assert_eq!(
        definition(left).operation,
        Operation::Read {
            source: PlaceAccess::Loan(*formal)
        }
    );
    assert_eq!(
        definition(right).operation,
        Operation::Constant(ScalarConstant::Integer(1))
    );

    let TerminatorKind::Conditional {
        condition,
        when_true,
        when_false,
    } = &head.terminator.as_ref().unwrap().kind
    else {
        panic!("explicit checked split");
    };
    assert_eq!(condition, failed);
    let abort = f.block(when_true.target).unwrap();
    assert!(matches!(
        abort.terminator.as_ref().unwrap().kind,
        TerminatorKind::Abort
    ));
    assert!(abort.instructions.iter().all(|instruction| !matches!(
        f.instruction(*instruction).unwrap().operation,
        Operation::Drop { .. }
            | Operation::ContainerElementPlace { .. }
            | Operation::HeapFieldRead { .. }
    )));
    let success = f.block(when_false.target).unwrap();
    let chain = success
        .instructions
        .iter()
        .map(|instruction| f.instruction(*instruction).unwrap())
        .collect::<Vec<_>>();
    let [place, begin, read, end, drop] = chain.as_slice() else {
        panic!("exact success-only field and cleanup chain: {chain:?}");
    };
    let Operation::ContainerElementPlace { owner, index } = place.operation else {
        panic!("real bounds check");
    };
    let transport = |incoming| {
        when_false
            .arguments
            .iter()
            .zip(&success.parameters)
            .find_map(|(source, destination)| (*source == incoming).then_some(*destination))
            .unwrap_or(incoming)
    };
    assert_eq!(EntityId::Value(index), transport(EntityId::Value(*result)));
    assert_eq!(owner, transport(head.parameters[0]));
    let [EntityId::Place(place_id)] = place.results.as_slice() else {
        panic!("checked element place");
    };
    assert_eq!(
        begin.operation,
        Operation::BorrowBegin {
            place: *place_id,
            kind: LoanKind::Shared
        }
    );
    let [EntityId::Loan(loan)] = begin.results.as_slice() else {
        panic!("shared element loan");
    };
    assert_eq!(
        read.operation,
        Operation::HeapFieldRead {
            receiver: *loan,
            field: 0
        }
    );
    assert_eq!(end.operation, Operation::BorrowEnd { loan: *loan });
    let EntityId::Value(owner) = owner else {
        panic!("owned List");
    };
    assert_eq!(drop.operation, Operation::Drop { owner });
    let [EntityId::Value(value)] = read.results.as_slice() else {
        panic!("Copy result");
    };
    assert_eq!(
        success.terminator.as_ref().unwrap().kind,
        TerminatorKind::Return {
            values: vec![*value]
        }
    );

    // Use the same already-verified Program for all three runtime outcomes.
    let native_main = module.function(entry).unwrap();
    let arg = native_main
        .block(native_main.entry_block().unwrap())
        .unwrap()
        .parameters[0];
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target: arguments,
    } = native_main.entity(arg).unwrap().ty
    else {
        panic!("borrowed process Array<String>");
    };
    let (_, string) = module.sequential_container(arguments).unwrap();
    let dir = TestDirectory::create();
    let object = dir.join("computed.o");
    let exe = dir.join("computed");
    crate::llvm::emit_verified_object(
        &program,
        unit.sources(),
        NativeEntryPlan::BorrowedArguments {
            function: entry,
            arguments,
            string,
        },
        &object,
    )
    .expect("checked source emits one object");
    let linked = Command::new(crate::test_support::clang())
        .arg(&object)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(linked.status.success(), "{linked:?}");
    for (arguments, expected_error) in [
        (&[][..], &b""[..]),
        (&["out-of-bounds"][..], &b"abort: index "[..]),
        (
            &["overflow", "now"][..],
            &b"abort: integer overflow in +
"[..],
        ),
    ] {
        let output = Command::new(&exe)
            .current_dir(dir.join("."))
            .args(arguments)
            .output()
            .unwrap();
        if expected_error.is_empty() {
            assert!(output.status.success(), "{output:?}");
            assert_eq!(
                output.stdout,
                b"selected
"
            );
            assert!(output.stderr.is_empty(), "{output:?}");
        } else {
            assert_eq!(output.status.signal(), Some(6), "{output:?}");
            assert!(output.stdout.is_empty(), "{output:?}");
            assert!(output.stderr.starts_with(expected_error), "{output:?}");
        }
    }
}
