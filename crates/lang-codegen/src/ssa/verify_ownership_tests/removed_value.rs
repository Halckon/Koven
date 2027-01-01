//! SPEC-1560：`remove` 交付的 `V?` 与程序其他位置使用同一布局。
use super::*;
use crate::ssa::model::{MapContainerKind, Module};

#[derive(Clone, Copy, Debug)]
enum Removed {
    /// 与 Map 值类型一致的内联可空。
    Inline,
    /// 载荷不是 Map 的值类型。
    OtherPayload,
    /// niche 与载荷的唯一选择不符。
    WrongNiche,
    /// Exactly the existing slot type (only a canonical nullable class may use this).
    SameSlot,
    OtherNullableClass,
}

/// `fun take(own m: MutableMap<Int, V>)`：移出一项，再析构结果与 Map。
fn program(payload: impl FnOnce(&mut Module) -> SsaTypeId, removed: Removed) -> Program {
    let origin = origin();
    let mut program = Program::default();
    let module_id = program.add_module("removed-value");
    let module = program.module_mut(module_id).unwrap();
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let value_type = payload(module);
    let map = module
        .add_map_container_type(MapContainerKind::MutableMap, int, value_type)
        .unwrap();
    let result = match removed {
        Removed::SameSlot => value_type,
        Removed::OtherNullableClass => {
            let body = module
                .add_aggregate_type("other.payload", vec![int])
                .unwrap();
            let other = module.declare_heap_owner("other").unwrap();
            module.define_heap_owner(other, body).unwrap();
            module.add_nullable_handle_type(other).unwrap()
        }
        Removed::Inline => module.add_inline_nullable_type(value_type).unwrap(),
        Removed::OtherPayload => {
            let other = module
                .add_aggregate_type("other", vec![value_type])
                .unwrap();
            module.add_inline_nullable_type(other).unwrap()
        }
        Removed::WrongNiche => {
            let (inner, niche) = {
                let ty = module.add_inline_nullable_type(value_type).unwrap();
                module.inline_nullable(ty).unwrap()
            };
            module.intern_type(SsaTypeKind::InlineNullable {
                inner,
                niche: !niche,
            })
        }
    };
    let owned = module.type_ownership(result) == Some(Ownership::MoveOnly);
    let id = module
        .add_function("take", Vec::new(), origin.clone())
        .unwrap();
    let function = module.function_mut(id).unwrap();
    let entry = function
        .add_block(
            vec![EntityType::Value(map), EntityType::Value(int)],
            origin.clone(),
        )
        .unwrap();
    let parameters = function.block(entry).unwrap().parameters.clone();
    let [EntityId::Value(owner), key] = parameters[..] else {
        panic!("Map 与键形参");
    };
    let (_, results) = function
        .append_instruction(
            entry,
            Operation::MapRemove { owner, key },
            vec![EntityType::Value(map), EntityType::Value(result)],
            origin.clone(),
        )
        .unwrap();
    for (index, drops) in [(1, owned), (0, true)] {
        let EntityId::Value(value) = results[index] else {
            panic!("remove 交付两个值");
        };
        if drops {
            function
                .append_instruction(
                    entry,
                    Operation::Drop { owner: value },
                    Vec::new(),
                    origin.clone(),
                )
                .unwrap();
        }
    }
    function
        .set_terminator(
            entry,
            TerminatorKind::Return { values: Vec::new() },
            origin.clone(),
        )
        .unwrap();
    program
}

fn tagged_union(module: &mut Module) -> SsaTypeId {
    let string = module.add_string_owner_type();
    let empty = module.add_aggregate_type("W.N", Vec::new()).unwrap();
    let text = module.add_aggregate_type("W.C", vec![string]).unwrap();
    module
        .add_tagged_union_type("W", vec![empty, text])
        .unwrap()
}

fn value_class(module: &mut Module) -> SsaTypeId {
    let string = module.add_string_owner_type();
    module.add_aggregate_type("V", vec![string]).unwrap()
}

fn list(module: &mut Module) -> SsaTypeId {
    let string = module.add_string_owner_type();
    module
        .add_sequential_container_type(crate::ssa::model::SequentialContainerKind::List, string)
        .unwrap()
}

fn copyable(module: &mut Module) -> SsaTypeId {
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    module.add_aggregate_type("Point", vec![int]).unwrap()
}

fn refused(program: &Program) -> bool {
    verify_program(program).is_err_and(|error| {
        error
            .errors
            .iter()
            .any(|issue| matches!(issue.kind, VerifyErrorKind::OperationContract { .. }))
    })
}

#[test]
fn a_removed_move_only_value_is_an_ordinary_inline_nullable() {
    for payload in [tagged_union, value_class, list] {
        verify_program(&program(payload, Removed::Inline)).expect("移出的值使用普通可空布局");
    }
}

/// 布局必须装着 Map 的值类型，并采用该载荷唯一的 niche；Copyable 查询仍只交付 Map 结果布局，
/// 其读取点按存在位加载荷取值。
#[test]
fn a_removed_value_refuses_every_other_inline_nullable() {
    for payload in [tagged_union, value_class, list] {
        for removed in [Removed::OtherPayload, Removed::WrongNiche] {
            assert!(refused(&program(payload, removed)), "{removed:?}");
        }
    }
    assert!(refused(&program(copyable, Removed::Inline)));
}

fn class_owner(module: &mut Module) -> SsaTypeId {
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let payload = module
        .add_aggregate_type("token.payload", vec![int])
        .unwrap();
    let owner = module.declare_heap_owner("token").unwrap();
    module.define_heap_owner(owner, payload).unwrap();
    owner
}

fn nullable_class(module: &mut Module) -> SsaTypeId {
    let owner = class_owner(module);
    module.add_nullable_handle_type(owner).unwrap()
}

fn nullable_string(module: &mut Module) -> SsaTypeId {
    let string = module.add_string_owner_type();
    module.add_inline_nullable_type(string).unwrap()
}

#[test]
fn only_canonical_nullable_class_remove_may_return_the_same_slot() {
    verify_program(&program(nullable_class, Removed::SameSlot))
        .expect("canonical flattened nullable result");
    assert!(refused(&program(
        nullable_class,
        Removed::OtherNullableClass
    )));
    assert!(refused(&program(class_owner, Removed::SameSlot)));
    assert!(refused(&program(nullable_string, Removed::SameSlot)));
    assert!(refused(&program(copyable, Removed::SameSlot)));
}
