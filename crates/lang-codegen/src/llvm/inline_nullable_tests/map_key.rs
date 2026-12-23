//! The registered Copyable map result permits explicit aggregate construction.
use super::*;
use crate::ssa::model::MapContainerKind;

#[test]
fn registered_nullable_key_inactive_payload_is_not_a_structural_field() {
    for registered in [true, false] {
        let mut program = Program::default();
        let module_id = program.add_module("nullable_map_key");
        let module = program.module_mut(module_id).unwrap();
        let int = module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let boolean = module.intern_type(SsaTypeKind::Boolean);
        let key = if registered {
            module.add_map_result_type(int).unwrap()
        } else {
            module
                .add_aggregate_type("ordinary", vec![boolean, int])
                .unwrap()
        };
        let map = module
            .add_map_container_type(MapContainerKind::MutableMap, key, int)
            .unwrap();
        let main = module.add_function("main", vec![], origin()).unwrap();
        let function = module.function_mut(main).unwrap();
        let entry = function.add_block(vec![], origin()).unwrap();
        let absent = emit_value(
            function,
            entry,
            Operation::Constant(ScalarConstant::Boolean(false)),
            boolean,
        );
        let seven = emit_value(
            function,
            entry,
            Operation::Constant(ScalarConstant::Integer(7)),
            int,
        );
        let ninety_nine = emit_value(
            function,
            entry,
            Operation::Constant(ScalarConstant::Integer(99)),
            int,
        );
        let first = emit_value(
            function,
            entry,
            Operation::AggregateConstruct {
                aggregate: key,
                fields: vec![absent, seven],
            },
            key,
        );
        let second = emit_value(
            function,
            entry,
            Operation::AggregateConstruct {
                aggregate: key,
                fields: vec![absent, ninety_nine],
            },
            key,
        );
        let owner = emit_value(
            function,
            entry,
            Operation::MapConstruct { map_type: map },
            map,
        );
        let owner = emit_value(
            function,
            entry,
            Operation::MapPut {
                owner,
                key: first,
                value: seven,
            },
            map,
        );
        let owner = emit_value(
            function,
            entry,
            Operation::MapPut {
                owner,
                key: second,
                value: ninety_nine,
            },
            map,
        );
        let size = emit_value(
            function,
            entry,
            Operation::MapSize {
                owner: EntityId::Value(owner),
            },
            int,
        );
        let expected = emit_value(
            function,
            entry,
            Operation::Constant(ScalarConstant::Integer(if registered { 1 } else { 2 })),
            int,
        );
        let equal = emit_value(
            function,
            entry,
            Operation::Compare {
                operator: ComparisonOperator::Equal,
                left: size,
                right: expected,
            },
            boolean,
        );
        emit(function, entry, Operation::Drop { owner }, vec![]);
        let yes = function.add_block(vec![], origin()).unwrap();
        let no = function.add_block(vec![], origin()).unwrap();
        finish(
            function,
            entry,
            TerminatorKind::Conditional {
                condition: equal,
                when_true: Edge {
                    target: yes,
                    arguments: vec![],
                },
                when_false: Edge {
                    target: no,
                    arguments: vec![],
                },
            },
        );
        print(function, yes, "ok\n");
        finish(function, yes, TerminatorKind::Return { values: vec![] });
        print(function, no, "wrong size\n");
        finish(function, no, TerminatorKind::Return { values: vec![] });
        verify_program(&program).expect("valid Copyable aggregate witnesses");
        let ir = render_verified_program_with_entry(&program, main).expect("map key helpers lower");
        run_counted(&ir, 1, b"ok\n");
    }
}
