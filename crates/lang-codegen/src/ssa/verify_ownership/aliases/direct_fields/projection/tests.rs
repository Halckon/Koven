//! SPEC-1520：派生借用沿用所属字段路径后，兄弟字段可共存，重叠的借用仍被拒绝。
//! 节点类型自递归，按「类型 + 字段」单独比较时父子位置会被误判为不相交。
use lang_frontend::source::SourceMap;

use super::super::super::AliasRoots;
use super::*;
use crate::ssa::{
    model::{
        Edge, EntityType, FunctionId, ModuleId, Origin, Program, SequentialContainerKind,
        SsaTypeKind,
    },
    verify::verify_program,
};

const CHILD: usize = 0;
const OTHER: usize = 1;
const MAYBE: usize = 2;
const KIDS: usize = 3;
const COUNT: usize = 4;

/// `class Node(child: Node, other: Node, maybe: Node?, kids: MutableList<Node>, count: Int)`，
/// 函数形参依次为 `inout Node`、自有 `Node`、`Boolean`、下标 `Int` 与另一个自有 `Node`。
struct Graph {
    program: Program,
    module: ModuleId,
    function: FunctionId,
    block: BlockId,
    node: SsaTypeId,
    payload: SsaTypeId,
    fields: [SsaTypeId; 5],
    origin: Origin,
}

fn as_loan(entity: EntityId) -> LoanId {
    let EntityId::Loan(loan) = entity else {
        panic!("loan")
    };
    loan
}

fn as_place(entity: EntityId) -> PlaceId {
    let EntityId::Place(place) = entity else {
        panic!("place")
    };
    place
}

fn as_value(entity: EntityId) -> ValueId {
    let EntityId::Value(value) = entity else {
        panic!("value")
    };
    value
}

fn lend(kind: LoanKind, target: SsaTypeId) -> EntityType {
    EntityType::Loan { kind, target }
}

impl Graph {
    fn new() -> Self {
        let mut sources = SourceMap::default();
        let source = sources.add_source("paths.ko", "paths").unwrap();
        let origin = Origin::Source(sources.span(source, 0, 5).unwrap());
        let mut program = Program::default();
        let module = program.add_module("paths");
        let m = program.module_mut(module).unwrap();
        let count = m.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let flag = m.intern_type(SsaTypeKind::Boolean);
        let node = m.declare_heap_owner("Node").unwrap();
        let maybe = m.intern_type(SsaTypeKind::NullableHandle { inner: node });
        let kids = m
            .add_sequential_container_type(SequentialContainerKind::MutableList, node)
            .unwrap();
        let fields = [node, node, maybe, kids, count];
        let payload = m
            .add_aggregate_type("Node.payload", fields.to_vec())
            .unwrap();
        m.define_heap_owner(node, payload).unwrap();
        let function = m.add_function("paths", vec![], origin.clone()).unwrap();
        let block = m
            .function_mut(function)
            .unwrap()
            .add_block(
                vec![
                    lend(LoanKind::Exclusive, node),
                    EntityType::Value(node),
                    EntityType::Value(flag),
                    EntityType::Value(count),
                    EntityType::Value(node),
                ],
                origin.clone(),
            )
            .unwrap();
        Self {
            program,
            module,
            function,
            block,
            node,
            payload,
            fields,
            origin,
        }
    }

    fn function(&self) -> &Function {
        let module = self.program.module(self.module).unwrap();
        module.function(self.function).unwrap()
    }

    fn function_mut(&mut self) -> &mut Function {
        let module = self.program.module_mut(self.module).unwrap();
        module.function_mut(self.function).unwrap()
    }

    fn parameter(&self, index: usize) -> EntityId {
        self.function().blocks[0].parameters[index]
    }

    fn receiver(&self) -> LoanId {
        as_loan(self.parameter(0))
    }

    fn append(&mut self, operation: Operation, ty: EntityType) -> EntityId {
        let (block, origin) = (self.block, self.origin.clone());
        self.function_mut()
            .append_instruction(block, operation, vec![ty], origin)
            .unwrap()
            .1[0]
    }

    fn end(&mut self, loan: LoanId) {
        let (block, origin) = (self.block, self.origin.clone());
        self.function_mut()
            .append_instruction(block, Operation::BorrowEnd { loan }, vec![], origin)
            .unwrap();
    }

    fn field(&mut self, base: LoanId, field: usize, kind: LoanKind) -> LoanId {
        let operation = match kind {
            LoanKind::Exclusive => Operation::ExclusiveHeapFieldLoan { base, field },
            LoanKind::Shared => Operation::SharedHeapFieldLoan { base, field },
        };
        let ty = lend(kind, self.fields[field]);
        as_loan(self.append(operation, ty))
    }

    fn begin(&mut self, place: PlaceId, kind: LoanKind, target: SsaTypeId) -> LoanId {
        as_loan(self.append(Operation::BorrowBegin { place, kind }, lend(kind, target)))
    }

    /// 自有局部对象字段的借用。
    fn owned_field(&mut self, field: usize, kind: LoanKind) -> LoanId {
        self.field_of(as_value(self.parameter(1)), field, kind)
    }

    fn field_of(&mut self, owner: ValueId, field: usize, kind: LoanKind) -> LoanId {
        let base = as_place(self.append(
            Operation::HeapPayloadPlace { owner },
            EntityType::Place(self.payload),
        ));
        let ty = self.fields[field];
        let place =
            as_place(self.append(Operation::FieldPlace { base, field }, EntityType::Place(ty)));
        self.begin(place, kind, ty)
    }

    fn element(&mut self, kids: LoanId, kind: LoanKind) -> LoanId {
        let operation = Operation::ContainerElementPlace {
            owner: EntityId::Loan(kids),
            index: as_value(self.parameter(3)),
        };
        let place = as_place(self.append(operation, EntityType::Place(self.node)));
        self.begin(place, kind, self.node)
    }

    /// 本测试不经过分支转交自有对象，先行析构。
    fn drop_owner(&mut self) {
        for index in [1, 4] {
            self.drop_value(as_value(self.parameter(index)));
        }
    }

    fn drop_value(&mut self, owner: ValueId) {
        let (block, origin) = (self.block, self.origin.clone());
        self.function_mut()
            .append_instruction(block, Operation::Drop { owner }, vec![], origin)
            .unwrap();
    }

    fn slot(&self, block: BlockId, index: usize) -> EntityId {
        self.function().block(block).unwrap().parameters[index]
    }

    fn terminate(&mut self, kind: TerminatorKind) {
        let (block, origin) = (self.block, self.origin.clone());
        self.function_mut()
            .set_terminator(block, kind, origin)
            .unwrap();
    }

    fn add_block(&mut self, parameters: Vec<EntityType>) -> BlockId {
        let origin = self.origin.clone();
        self.function_mut().add_block(parameters, origin).unwrap()
    }

    /// 结束函数，返回两个借用是否被证明不相交，以及整个程序的校验错误。
    fn finish(mut self, left: LoanId, right: LoanId) -> (bool, String) {
        self.terminate(TerminatorKind::Abort);
        let module = self.program.module(self.module).unwrap();
        let aliases = AliasRoots::for_verifier(module, self.function());
        let disjoint = aliases
            .direct_fields
            .disjoint(EntityId::Loan(left), EntityId::Loan(right));
        let errors = verify_program(&self.program).err();
        (
            disjoint,
            errors.map_or(String::new(), |errors| format!("{errors:?}")),
        )
    }

    #[track_caller]
    fn accepts(self, left: LoanId, right: LoanId) {
        let (disjoint, errors) = self.finish(left, right);
        assert!(disjoint, "sibling fields must stay disjoint");
        assert_eq!(errors, "");
    }

    #[track_caller]
    fn rejects(self, left: LoanId, right: LoanId) {
        let (disjoint, errors) = self.finish(left, right);
        assert!(!disjoint, "overlapping storage proved disjoint");
        assert!(errors.contains("LoanDependencyActive"), "{errors}");
    }
}

const KINDS: [LoanKind; 2] = [LoanKind::Shared, LoanKind::Exclusive];

#[test]
fn one_field_cannot_be_borrowed_exclusively_twice() {
    for owned in [false, true] {
        for second in [CHILD, OTHER] {
            let mut g = Graph::new();
            let (first, second_loan) = if owned {
                let first = g.owned_field(CHILD, LoanKind::Exclusive);
                (first, g.owned_field(second, LoanKind::Exclusive))
            } else {
                let receiver = g.receiver();
                let first = g.field(receiver, CHILD, LoanKind::Exclusive);
                (first, g.field(receiver, second, LoanKind::Exclusive))
            };
            if second != CHILD {
                g.accepts(first, second_loan);
            } else if owned {
                let (disjoint, errors) = g.finish(first, second_loan);
                assert!(!disjoint);
                assert!(errors.contains("BorrowConflict"), "{errors}");
            } else {
                g.rejects(first, second_loan);
            }
        }
    }
}

/// `node.child.other` 位于 `node.child` 之内、`node.other` 之外；类型与字段号都与后者相同。
#[test]
fn nested_fields_belong_to_their_outer_field() {
    for owned in [false, true] {
        for nested_kind in KINDS {
            let nested = |g: &mut Graph| {
                let parent = if owned {
                    g.owned_field(CHILD, LoanKind::Exclusive)
                } else {
                    g.field(g.receiver(), CHILD, LoanKind::Exclusive)
                };
                (parent, g.field(parent, OTHER, nested_kind))
            };
            let mut g = Graph::new();
            let (parent, inner) = nested(&mut g);
            let (disjoint, _) = g.finish(parent, inner);
            assert!(!disjoint, "a parent contains its nested field");

            for outer in [CHILD, OTHER] {
                let mut g = Graph::new();
                let (_, inner) = nested(&mut g);
                let direct = if owned {
                    g.owned_field(outer, LoanKind::Exclusive)
                } else {
                    g.field(g.receiver(), outer, LoanKind::Exclusive)
                };
                if outer == OTHER {
                    g.accepts(inner, direct);
                } else {
                    let (disjoint, errors) = g.finish(inner, direct);
                    assert!(!disjoint, "owned={owned} {nested_kind:?}");
                    assert_ne!(errors, "", "owned={owned} {nested_kind:?}");
                }
            }
        }
    }
}

#[test]
fn a_nullable_view_stays_inside_the_tested_field() {
    for second in [MAYBE, COUNT] {
        let mut g = Graph::new();
        let receiver = g.receiver();
        g.drop_owner();
        let source = g.field(receiver, MAYBE, LoanKind::Shared);
        let target = lend(LoanKind::Shared, g.fields[MAYBE]);
        let absent = g.add_block(vec![target]);
        let present = g.add_block(vec![target, lend(LoanKind::Shared, g.node)]);
        let view = as_loan(
            *g.function()
                .block(present)
                .unwrap()
                .parameters
                .last()
                .unwrap(),
        );
        let edge = |target| Edge {
            target,
            arguments: vec![EntityId::Loan(source)],
        };
        g.terminate(TerminatorKind::NullableLoanBranch {
            source,
            when_null: edge(absent),
            when_non_null: edge(present),
            view,
        });
        g.block = absent;
        let loan = as_loan(g.function().block(absent).unwrap().parameters[0]);
        g.end(loan);
        g.terminate(TerminatorKind::Abort);
        g.block = present;
        let direct = g.field(receiver, second, LoanKind::Exclusive);
        if second == MAYBE {
            g.rejects(view, direct);
        } else {
            g.accepts(view, direct);
        }
    }
}

/// 循环头参数由入口与回边共同决定：只要有一条边带来别的字段，就不再有不相交证明。
#[test]
fn loop_parameters_keep_a_path_only_when_every_edge_agrees() {
    for (carried, borrowed, accepted) in [
        (CHILD, OTHER, true),
        (CHILD, CHILD, false),
        (OTHER, CHILD, false),
        (OTHER, OTHER, false),
    ] {
        let mut g = Graph::new();
        let receiver = g.receiver();
        g.drop_owner();
        let flag = as_value(g.parameter(2));
        let entry = g.field(receiver, CHILD, LoanKind::Shared);
        let shared = lend(LoanKind::Shared, g.node);
        let header = g.add_block(vec![shared]);
        let body = g.add_block(vec![shared]);
        let exit = g.add_block(vec![shared]);
        let edge = |target, loan| Edge {
            target,
            arguments: vec![EntityId::Loan(loan)],
        };
        g.terminate(TerminatorKind::Branch(edge(header, entry)));
        let slot = |g: &Graph, block| as_loan(g.function().block(block).unwrap().parameters[0]);
        g.block = header;
        let current = slot(&g, header);
        g.terminate(TerminatorKind::Conditional {
            condition: flag,
            when_true: edge(body, current),
            when_false: edge(exit, current),
        });
        g.block = body;
        let current = slot(&g, body);
        g.end(current);
        let next = g.field(receiver, carried, LoanKind::Shared);
        g.terminate(TerminatorKind::Branch(edge(header, next)));
        g.block = exit;
        let joined = slot(&g, exit);
        let direct = g.field(receiver, borrowed, LoanKind::Exclusive);
        if accepted {
            g.accepts(joined, direct);
        } else {
            g.rejects(joined, direct);
        }
    }
}

/// 元素及其内部字段沿用容器所在的字段，独占与共享都如此：与兄弟字段不相交，与容器自身相交。
#[test]
fn element_fields_never_escape_their_container_field() {
    for second in [KIDS, COUNT] {
        let mut g = Graph::new();
        let receiver = g.receiver();
        let kids = g.field(receiver, KIDS, LoanKind::Shared);
        let source = as_loan(g.append(
            Operation::SharedReborrow { source: kids },
            lend(LoanKind::Shared, g.fields[KIDS]),
        ));
        let element = g.element(source, LoanKind::Shared);
        let inner = g.field(element, COUNT, LoanKind::Shared);
        let direct = g.field(receiver, second, LoanKind::Exclusive);
        if second == KIDS {
            g.rejects(inner, direct);
        } else {
            g.accepts(inner, direct);
        }
    }
    for second in [CHILD, KIDS, COUNT] {
        let mut g = Graph::new();
        let receiver = g.receiver();
        let kids = g.field(receiver, KIDS, LoanKind::Exclusive);
        let element = g.element(kids, LoanKind::Exclusive);
        let inner = g.field(element, COUNT, LoanKind::Exclusive);
        let direct = g.field(receiver, second, LoanKind::Exclusive);
        if second == KIDS {
            g.rejects(inner, direct);
        } else {
            g.accepts(inner, direct);
        }
    }
}

/// 自有对象的直接字段借用也能提供独占元素；元素与兄弟字段的借用可以同时存在，
/// 与同一字段的借用不可以。
#[test]
fn an_owned_field_loan_lends_its_elements_beside_a_sibling() {
    for (borrowed, accepted) in [(CHILD, true), (OTHER, true), (KIDS, false)] {
        for sibling_first in [false, true] {
            let mut g = Graph::new();
            let owner = as_value(g.parameter(1));
            let sibling = sibling_first.then(|| g.field_of(owner, borrowed, LoanKind::Shared));
            let kids = g.field_of(owner, KIDS, LoanKind::Exclusive);
            let element = g.element(kids, LoanKind::Exclusive);
            let sibling = sibling.unwrap_or_else(|| g.field_of(owner, borrowed, LoanKind::Shared));
            let (disjoint, errors) = g.finish(element, sibling);
            assert_eq!(disjoint, accepted, "field {borrowed}");
            assert_eq!(errors.is_empty(), accepted, "field {borrowed}: {errors}");
        }
    }
}

/// 合流点的参数就是遍历期间的唯一对象：循环头与循环体的参数归一到它，兄弟字段可写。
/// 回边若换来另一个对象，循环内的参数便不再是被借用的那个，不得给出不相交证明。
#[test]
fn a_merged_owner_keeps_one_identity_until_the_loop_rebinds_it() {
    for (swapped, written, accepted) in [
        (false, OTHER, true),
        (false, CHILD, false),
        (true, OTHER, false),
        (true, CHILD, false),
    ] {
        let mut g = Graph::new();
        let flag = as_value(g.parameter(2));
        let owned = EntityType::Value(g.node);
        let owners = [g.parameter(1), g.parameter(4)];
        let shared = lend(LoanKind::Shared, g.node);
        let join = g.add_block(vec![owned, owned]);
        let header = g.add_block(vec![owned, owned, shared]);
        let body = g.add_block(vec![owned, owned, shared]);
        let exit = g.add_block(vec![owned, owned, shared]);
        let edge = |target, arguments| Edge { target, arguments };
        // 两条入边交换两个对象，`join` 的每个参数都有两个可能的来源。
        g.terminate(TerminatorKind::Conditional {
            condition: flag,
            when_true: edge(join, owners.to_vec()),
            when_false: edge(join, vec![owners[1], owners[0]]),
        });
        g.block = join;
        let first = g.slot(join, 0);
        let source = g.field_of(as_value(first), CHILD, LoanKind::Shared);
        let entry = vec![first, g.slot(join, 1), EntityId::Loan(source)];
        g.terminate(TerminatorKind::Branch(edge(header, entry)));
        let carried = |g: &Graph, block| (0..3).map(|i| g.slot(block, i)).collect::<Vec<_>>();
        g.block = header;
        let current = carried(&g, header);
        g.terminate(TerminatorKind::Conditional {
            condition: flag,
            when_true: edge(body, current.clone()),
            when_false: edge(exit, current),
        });
        g.block = body;
        let mut next = carried(&g, body);
        let direct = g.field_of(as_value(next[0]), written, LoanKind::Exclusive);
        g.end(direct);
        let loan = as_loan(next[2]);
        if swapped {
            next.swap(0, 1);
        }
        g.terminate(TerminatorKind::Branch(edge(header, next)));
        g.block = exit;
        let (disjoint, errors) = g.finish(loan, direct);
        assert_eq!(disjoint, accepted, "swapped={swapped} field {written}");
        assert_eq!(
            errors.is_empty(),
            accepted,
            "swapped={swapped} field {written}: {errors}"
        );
    }
}

impl Graph {
    /// 自有的 `MutableList<Node>`。
    fn owned_kids(&mut self) -> ValueId {
        let container = self.fields[KIDS];
        let elements = vec![];
        as_value(self.append(
            Operation::ContainerConstruct {
                container,
                elements,
            },
            EntityType::Value(container),
        ))
    }

    /// `owner[index]` 的借用；`None` 为运行期下标。
    fn indexed(&mut self, owner: EntityId, index: Option<i64>, kind: LoanKind) -> LoanId {
        let index = match index {
            Some(index) => as_value(self.append(
                Operation::Constant(ScalarConstant::Integer(index.into())),
                EntityType::Value(self.fields[COUNT]),
            )),
            None => as_value(self.parameter(3)),
        };
        let place = as_place(self.append(
            Operation::ContainerElementPlace { owner, index },
            EntityType::Place(self.node),
        ));
        self.begin(place, kind, self.node)
    }
}

/// SPEC-1563：遍历 `kids[held]` 内部时可独占 `kids[target]`，当且仅当两个外层常量下标不同。
/// 内层 `kids[held].kids[inner]` 与外层同类型，它自己的下标不得参与比较。
#[test]
fn storage_inside_one_element_is_disjoint_from_another_element_only() {
    for (held, inner, target, accepted) in [
        (Some(0), 0, Some(1), true),
        (Some(0), 1, Some(1), true),
        (Some(0), 0, Some(0), false),
        (Some(0), 1, Some(0), false),
        (None, 0, Some(1), false),
        (Some(0), 0, None, false),
    ] {
        for depth in 0..4 {
            let mut g = Graph::new();
            let owner = EntityId::Value(g.owned_kids());
            let mut loan = g.indexed(owner, held, LoanKind::Shared);
            if depth > 0 {
                loan = g.field(loan, KIDS, LoanKind::Shared);
            }
            if depth > 1 {
                loan = g.indexed(EntityId::Loan(loan), Some(inner), LoanKind::Shared);
            }
            if depth > 2 {
                loan = g.field(loan, COUNT, LoanKind::Shared);
            }
            let replaced = g.indexed(owner, target, LoanKind::Exclusive);
            let (disjoint, errors) = g.finish(loan, replaced);
            let case = format!("{held:?} {inner} {target:?} depth {depth}: {errors}");
            assert_eq!(disjoint, accepted, "{case}");
            assert_eq!(errors.is_empty(), accepted, "{case}");
        }
    }
}

/// 独占一侧在元素内部时同样只看最外层下标：`kids[0].kids[1]` 位于 `kids[0]` 之内，不因 `1 != 0` 而分离。
#[test]
fn an_exclusive_loan_inside_an_element_keeps_the_outer_index() {
    for (outer, inner, held, accepted) in [(0, 0, 1, true), (0, 1, 1, true), (0, 1, 0, false)] {
        let mut g = Graph::new();
        let owner = EntityId::Value(g.owned_kids());
        let element = g.indexed(owner, Some(outer), LoanKind::Exclusive);
        let kids = g.field(element, KIDS, LoanKind::Exclusive);
        let written = g.indexed(EntityId::Loan(kids), Some(inner), LoanKind::Exclusive);
        let shared = g.indexed(owner, Some(held), LoanKind::Shared);
        let (disjoint, errors) = g.finish(written, shared);
        let case = format!("{outer} {inner} {held}: {errors}");
        assert_eq!(disjoint, accepted, "{case}");
        assert_eq!(errors.is_empty(), accepted, "{case}");
    }
}
