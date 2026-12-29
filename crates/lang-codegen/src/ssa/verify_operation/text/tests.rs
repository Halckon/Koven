use super::*;
use crate::ssa::model::{MapContainerKind, Origin, Program, SequentialContainerKind};

/// 对 `target` 的两个共享借用是否满足 `StructuralEqual` 合同。
fn admits(module: &mut Module, target: SsaTypeId) -> bool {
    let mut sources = lang_frontend::source::SourceMap::new();
    let source = sources.add_source("equal.ko", "x").unwrap();
    let origin = Origin::Source(sources.span(source, 0, 1).unwrap());
    let boolean = module.intern_type(SsaTypeKind::Boolean);
    let id = module
        .add_function(
            format!("equal{}", target.index()),
            vec![boolean],
            origin.clone(),
        )
        .unwrap();
    let loan = EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    };
    let function = module.function_mut(id).unwrap();
    function.add_block(vec![loan, loan], origin).unwrap();
    let loans = [0, 1].map(|index| match function.blocks[0].parameters[index] {
        EntityId::Loan(loan) => loan,
        other => panic!("expected a loan parameter: {other:?}"),
    });
    let function = module.function(id).unwrap();
    structural_equal_contract(module, function, loans, &[EntityType::Value(boolean)])
}

fn list(module: &mut Module, element: SsaTypeId) -> SsaTypeId {
    module
        .add_sequential_container_type(SequentialContainerKind::List, element)
        .unwrap()
}

/// 没有判等的存储类型必须在验证器拒绝，不能推迟到 LLVM；嵌套在成员里也一样。
#[test]
fn elements_without_equality_are_rejected_at_any_depth() {
    let mut program = Program::default();
    let id = program.add_module("equal");
    let module = program.module_mut(id).unwrap();
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let class = module.declare_heap_owner("Plain").unwrap();
    let payload = module
        .add_aggregate_type("PlainPayload", vec![int])
        .unwrap();
    module.define_heap_owner(class, payload).unwrap();
    let map = module
        .add_map_container_type(MapContainerKind::Map, int, int)
        .unwrap();
    for bad in [class, map] {
        let nested = module
            .add_aggregate_type(format!("Holds{}", bad.index()), vec![int, bad])
            .unwrap();
        for element in [bad, nested] {
            let one = list(module, element);
            let two = list(module, one);
            assert!(!admits(module, one));
            assert!(!admits(module, two));
        }
    }
    let nullable = module.add_nullable_handle_type(class).unwrap();
    let nullable = list(module, nullable);
    assert!(!admits(module, nullable));
}

/// 可判等的叶子与经容器递归的枚举都可接受，递归检查会终止；递归中混入 Map 仍拒绝。
#[test]
fn recursive_elements_are_checked_once_and_keep_their_members_contract() {
    for with_map in [false, true] {
        let mut program = Program::default();
        let id = program.add_module("equal");
        let module = program.module_mut(id).unwrap();
        let string = module.add_string_owner_type();
        let float = module.intern_type(SsaTypeKind::Float64);
        let tree = module.declare_recursive_inline_type("Tree", true).unwrap();
        let children = list(module, tree);
        let node = module.add_aggregate_type("Node", vec![children]).unwrap();
        let mut leaf = vec![string, float];
        if with_map {
            leaf.push(
                module
                    .add_map_container_type(MapContainerKind::Map, string, float)
                    .unwrap(),
            );
        }
        let leaf = module.add_aggregate_type("Leaf", leaf).unwrap();
        module
            .define_recursive_inline_type(tree, vec![leaf, node])
            .unwrap();
        assert_eq!(admits(module, children), !with_map);
    }
}
