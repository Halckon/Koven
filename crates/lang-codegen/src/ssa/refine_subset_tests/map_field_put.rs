use super::route;
use crate::ssa::{
    model::{EntityId, LoanKind, Operation},
    verify::verify_program,
};

#[test]
fn projected_map_put_refine_activates_after_arguments_and_retires_exact_field_loan() {
    for (rhs, completes) in [("key()", true), ("return", false)] {
        let source = format!(
            "class Table(val id: Int, var slots: MutableMap<Int, Int>)\n\
             fun key(): Int {{ println(\"key\"); return 3 }}\n\
             fun f(): Unit {{\n\
                 val table = Table(1, mutableMapOf<Int, Int>())\n\
                 table.slots.put(key(), {rhs})\n\
             }}"
        );
        let (program, refined) = route(&source);
        assert!(refined, "{source}");
        let program = program.unwrap();
        verify_program(&program).unwrap();
        let function = program.modules[0]
            .functions
            .iter()
            .find(|fun| fun.name.starts_with("koven.p.f.d"))
            .unwrap();
        let ops = &function.instructions;
        let calls = ops
            .iter()
            .filter(|i| matches!(i.operation, Operation::DirectCall { .. }))
            .collect::<Vec<_>>();
        let writes = ops
            .iter()
            .filter(|i| matches!(i.operation, Operation::MapPutInout { .. }))
            .collect::<Vec<_>>();
        let activations = ops
            .iter()
            .filter(|i| {
                matches!(
                    i.operation,
                    Operation::BorrowBegin {
                        kind: LoanKind::Exclusive,
                        ..
                    }
                )
            })
            .collect::<Vec<_>>();

        if !completes {
            assert_eq!(calls.len(), 1, "{source}");
            assert!(writes.is_empty() && activations.is_empty(), "{source}");
            continue;
        }
        let [write] = writes.as_slice() else {
            panic!("one projected Map write")
        };
        let [begin] = activations.as_slice() else {
            panic!("one projected Map activation")
        };
        let Operation::MapPutInout { loan, key, value } = write.operation else {
            unreachable!()
        };
        let Operation::BorrowBegin { place, .. } = begin.operation else {
            unreachable!()
        };
        assert_eq!(begin.results, [EntityId::Loan(loan)]);
        let field = ops
            .iter()
            .find(|i| i.results == [EntityId::Place(place)])
            .unwrap();
        assert!(matches!(
            field.operation,
            Operation::FieldPlace { field: 1, .. }
        ));
        let [key_call, value_call] = calls.as_slice() else {
            panic!("exact two calls")
        };
        assert_eq!(key_call.results, [EntityId::Value(key)]);
        assert_eq!(value_call.results, [EntityId::Value(value)]);
        let end = ops
            .iter()
            .find(|i| i.operation == Operation::BorrowEnd { loan })
            .unwrap();
        let block = function.block(write.block).unwrap();
        let order = [*key_call, *value_call, field, *begin, *write, end].map(|i| {
            block
                .instructions
                .iter()
                .position(|&id| id == i.id)
                .unwrap()
        });
        assert!(order.windows(2).all(|pair| pair[0] < pair[1]), "{order:?}");
    }
}
