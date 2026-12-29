//! SPEC-1392：对象字段的独占借用可以写 Map、可以作 MoveOnly `Inout` 实参；其余借用照旧拒绝。
use super::super::model::MapContainerKind;
use super::*;

#[derive(Clone, Copy, Debug)]
enum Loan {
    /// `ExclusiveHeapFieldLoan`，使用时仍活跃且没有后代。
    Field,
    /// 共享字段借用。
    SharedField,
    /// 使用前已结束的字段借用。
    Ended,
    /// 使用时仍有共享再借用。
    Reborrowed,
    /// 同一字段已被另一个独占借用占用。
    Overlapping,
    /// 从共享对象借用派生的“独占”字段借用。
    SharedBase,
    /// 自有局部对象直接字段的独占借用。
    OwnedField,
    /// 自有局部对象的同一字段使用时仍有共享再借用。
    OwnedReborrowed,
    /// 自有局部对象的字段借用只读。
    OwnedShared,
    /// 局部容器自身的独占借用，不指向堆对象内的存储。
    Local,
}

#[derive(Clone, Copy, Debug)]
enum Use {
    MapPut,
    /// 被调用者的 `Inout` 形参。
    Call,
    /// 同一个字段借用传给两个 `Inout` 形参。
    CallTwice,
}

fn example(case: Loan, usage: Use) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("field-loans");
    let module = program.module_mut(module_id).unwrap();
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let map = module
        .add_map_container_type(MapContainerKind::MutableMap, integer, integer)
        .unwrap();
    let payload = module
        .add_aggregate_type("Holder.payload", vec![map; 2])
        .unwrap();
    let heap = module.declare_heap_owner("Holder").unwrap();
    module.define_heap_owner(heap, payload).unwrap();
    let lend = |kind, target| EntityType::Loan { kind, target };

    let callee_loans =
        vec![lend(LoanKind::Exclusive, map); 1 + usize::from(matches!(usage, Use::CallTwice))];
    let callee = module
        .add_function("callee", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(callee).unwrap();
    let entry = function.add_block(callee_loans, origin.clone()).unwrap();
    function
        .set_terminator(
            entry,
            TerminatorKind::Return { values: Vec::new() },
            origin.clone(),
        )
        .unwrap();

    let caller = module
        .add_function("caller", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(caller).unwrap();
    let base_kind = if matches!(case, Loan::SharedBase) {
        LoanKind::Shared
    } else {
        LoanKind::Exclusive
    };
    let mut parameters = vec![lend(base_kind, heap), EntityType::Value(integer)];
    let owned = matches!(
        case,
        Loan::OwnedField | Loan::OwnedReborrowed | Loan::OwnedShared
    );
    if matches!(case, Loan::Local) {
        parameters.push(EntityType::Value(map));
    } else if owned {
        parameters.push(EntityType::Value(heap));
    }
    let entry = function.add_block(parameters, origin.clone()).unwrap();
    let parameters = function.block(entry).unwrap().parameters.clone();
    let (base, number) = (loan(parameters[0]), value(parameters[1]));
    let mut append = |operation, results| {
        function
            .append_instruction(entry, operation, results, origin.clone())
            .unwrap()
            .1
    };
    let field = Operation::ExclusiveHeapFieldLoan { base, field: 0 };
    let mut open = Vec::new();
    let target = match case {
        Loan::SharedField => loan(
            append(
                Operation::SharedHeapFieldLoan { base, field: 0 },
                vec![lend(LoanKind::Shared, map)],
            )[0],
        ),
        Loan::Local => {
            let owner = value(parameters[2]);
            let EntityId::Place(place) =
                append(Operation::RootPlace { owner }, vec![EntityType::Place(map)])[0]
            else {
                panic!("root place");
            };
            let kind = LoanKind::Exclusive;
            loan(
                append(
                    Operation::BorrowBegin { place, kind },
                    vec![lend(kind, map)],
                )[0],
            )
        }
        Loan::OwnedField | Loan::OwnedReborrowed | Loan::OwnedShared => {
            let owner = value(parameters[2]);
            let mut place = |operation, ty| {
                let EntityId::Place(place) = append(operation, vec![EntityType::Place(ty)])[0]
                else {
                    panic!("field place");
                };
                place
            };
            let base = place(Operation::HeapPayloadPlace { owner }, payload);
            let place = place(Operation::FieldPlace { base, field: 0 }, map);
            let kind = if matches!(case, Loan::OwnedShared) {
                LoanKind::Shared
            } else {
                LoanKind::Exclusive
            };
            loan(
                append(
                    Operation::BorrowBegin { place, kind },
                    vec![lend(kind, map)],
                )[0],
            )
        }
        _ => loan(append(field.clone(), vec![lend(LoanKind::Exclusive, map)])[0]),
    };
    match case {
        Loan::Ended => {
            append(Operation::BorrowEnd { loan: target }, Vec::new());
        }
        Loan::Reborrowed | Loan::OwnedReborrowed => open.push(loan(
            append(
                Operation::SharedReborrow { source: target },
                vec![lend(LoanKind::Shared, map)],
            )[0],
        )),
        Loan::Overlapping => {
            open.push(loan(append(field, vec![lend(LoanKind::Exclusive, map)])[0]))
        }
        _ => {}
    }
    let operation = match usage {
        Use::MapPut => Operation::MapPutInout {
            loan: target,
            key: number,
            value: number,
        },
        Use::Call | Use::CallTwice => Operation::DirectCall {
            callee,
            receiver: None,
            arguments: vec![
                EntityId::Loan(target);
                1 + usize::from(matches!(usage, Use::CallTwice))
            ],
        },
    };
    append(operation, Vec::new());
    if !matches!(case, Loan::Ended) {
        open.push(target);
    }
    for loan in open {
        append(Operation::BorrowEnd { loan }, Vec::new());
    }
    if owned || matches!(case, Loan::Local) {
        let owner = value(parameters[2]);
        append(Operation::Drop { owner }, Vec::new());
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: Vec::new() }, origin)
        .unwrap();
    program
}

#[test]
fn only_live_exclusive_field_loans_write_maps_and_reach_inout_parameters() {
    for usage in [Use::MapPut, Use::Call] {
        for case in [Loan::Field, Loan::OwnedField] {
            assert_eq!(verify_program(&example(case, usage)), Ok(()), "{case:?}");
        }
    }
    let local_map = "map inout mutation requires an Inout parameter or exclusive heap field loan";
    let wrong_kind = "operand and result types do not match the operation contract";
    for (case, usage, expected) in [
        (Loan::SharedField, Use::MapPut, wrong_kind),
        (Loan::SharedField, Use::Call, wrong_kind),
        (Loan::Ended, Use::MapPut, "LoanInactive"),
        (Loan::Ended, Use::Call, "LoanInactive"),
        (Loan::Reborrowed, Use::MapPut, "LoanDependencyActive"),
        (Loan::Reborrowed, Use::Call, "LoanDependencyActive"),
        (Loan::Overlapping, Use::MapPut, "LoanDependencyActive"),
        (Loan::Overlapping, Use::Call, "LoanDependencyActive"),
        (Loan::OwnedShared, Use::MapPut, wrong_kind),
        (Loan::OwnedReborrowed, Use::MapPut, "LoanDependencyActive"),
        (Loan::OwnedReborrowed, Use::Call, "LoanDependencyActive"),
        (
            Loan::OwnedField,
            Use::CallTwice,
            "Inout arguments must be disjoint from other loans",
        ),
        (Loan::SharedBase, Use::MapPut, "OperationContract"),
        (Loan::SharedBase, Use::Call, "OperationContract"),
        (Loan::Local, Use::MapPut, local_map),
        (
            Loan::Field,
            Use::CallTwice,
            "Inout arguments must be disjoint from other loans",
        ),
    ] {
        let errors = match verify_program(&example(case, usage)) {
            Ok(()) => panic!("{case:?} {usage:?} must be refused"),
            Err(errors) => format!("{errors:?}"),
        };
        assert!(
            errors.contains(expected),
            "{case:?} {usage:?}: expected {expected}, got {errors}"
        );
    }
}

/// `outer.0.0` 是被改写的 Map，另有一个共享借用取自 `outer` 或 `outer.0` 的 `field`。
fn nested_example(from_inner: bool, field: usize) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("nested-field-loans");
    let module = program.module_mut(module_id).unwrap();
    let integer = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let map = module
        .add_map_container_type(MapContainerKind::MutableMap, integer, integer)
        .unwrap();
    let mut heap = |name: &str, fields| {
        let payload = module
            .add_aggregate_type(format!("{name}.payload"), fields)
            .unwrap();
        let heap = module.declare_heap_owner(name).unwrap();
        module.define_heap_owner(heap, payload).unwrap();
        heap
    };
    let inner = heap("Inner", vec![map; 2]);
    let outer = heap("Outer", vec![inner; 2]);
    let lend = |kind, target| EntityType::Loan { kind, target };
    let caller = module
        .add_function("caller", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(caller).unwrap();
    let entry = function
        .add_block(
            vec![lend(LoanKind::Exclusive, outer), EntityType::Value(integer)],
            origin.clone(),
        )
        .unwrap();
    let parameters = function.block(entry).unwrap().parameters.clone();
    let (base, number) = (loan(parameters[0]), value(parameters[1]));
    let mut append = |operation, results| {
        function
            .append_instruction(entry, operation, results, origin.clone())
            .unwrap()
            .1
    };
    let exclusive = |base| Operation::ExclusiveHeapFieldLoan { base, field: 0 };
    let parent = loan(append(exclusive(base), vec![lend(LoanKind::Exclusive, inner)])[0]);
    let target = loan(append(exclusive(parent), vec![lend(LoanKind::Exclusive, map)])[0]);
    let (base, ty) = if from_inner {
        (parent, map)
    } else {
        (base, inner)
    };
    let other = loan(
        append(
            Operation::SharedHeapFieldLoan { base, field },
            vec![lend(LoanKind::Shared, ty)],
        )[0],
    );
    append(
        Operation::MapPutInout {
            loan: target,
            key: number,
            value: number,
        },
        Vec::new(),
    );
    for loan in [other, target, parent] {
        append(Operation::BorrowEnd { loan }, Vec::new());
    }
    function
        .set_terminator(entry, TerminatorKind::Return { values: Vec::new() }, origin)
        .unwrap();
    program
}

/// 多层独占借用期间，只有在某一层取了不同字段的共享借用才与它不相交；父对象与同一字段仍冲突。
#[test]
fn a_nested_map_loan_only_admits_loans_of_sibling_fields() {
    for from_inner in [false, true] {
        assert_eq!(verify_program(&nested_example(from_inner, 1)), Ok(()));
        let errors = verify_program(&nested_example(from_inner, 0)).unwrap_err();
        assert!(
            format!("{errors:?}").contains("LoanDependencyActive"),
            "{errors:?}"
        );
    }
}
