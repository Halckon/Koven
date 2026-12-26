//! 手工 SSA 夹具（SPEC-1381）：`List { head: Node?, count: Int, spare: Node? }`、`Node { value: Int, next: Node? }`。
use super::model::*;
use lang_frontend::source::SourceMap;

pub(super) const HEAD: usize = 0;
pub(super) const COUNT: usize = 1;
pub(super) const SPARE: usize = 2;
pub(super) const VALUE: usize = 0;
pub(super) const NEXT: usize = 1;

#[derive(Clone, Copy)]
pub(super) struct Types {
    pub(super) int: SsaTypeId,
    pub(super) boolean: SsaTypeId,
    pub(super) node_payload: SsaTypeId,
    pub(super) node: SsaTypeId,
    pub(super) node_opt: SsaTypeId,
    pub(super) list_payload: SsaTypeId,
    pub(super) list: SsaTypeId,
}

pub(super) struct Fixture {
    pub(super) program: Program,
    pub(super) module: ModuleId,
    pub(super) types: Types,
    pub(super) origin: Origin,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let mut sources = SourceMap::default();
        let source = sources.add_source("cursor.ko", "fixture").unwrap();
        let origin = Origin::Source(sources.span(source, 0, 7).unwrap());
        let mut program = Program::default();
        let id = program.add_module("cursor");
        let module = program.module_mut(id).unwrap();
        let int = module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let boolean = module.intern_type(SsaTypeKind::Boolean);
        let node = module.declare_heap_owner("Node").unwrap();
        let node_opt = module.add_nullable_handle_type(node).unwrap();
        let node_payload = module
            .add_aggregate_type("Node.payload", vec![int, node_opt])
            .unwrap();
        module.define_heap_owner(node, node_payload).unwrap();
        let list_payload = module
            .add_aggregate_type("List.payload", vec![node_opt, int, node_opt])
            .unwrap();
        let list = module.declare_heap_owner("List").unwrap();
        module.define_heap_owner(list, list_payload).unwrap();
        Self {
            program,
            module: id,
            types: Types {
                int,
                boolean,
                node_payload,
                node,
                node_opt,
                list_payload,
                list,
            },
            origin,
        }
    }

    /// 新增函数；`build` 得到构造器、入口块与入口参数。
    pub(super) fn function(
        &mut self,
        name: &str,
        returns: Vec<SsaTypeId>,
        parameters: Vec<EntityType>,
        build: impl FnOnce(&mut Build<'_>, BlockId, Vec<EntityId>),
    ) -> FunctionId {
        let module = self.program.module_mut(self.module).unwrap();
        let id = module
            .add_function(name, returns, self.origin.clone())
            .unwrap();
        let mut builder = Build {
            function: module.function_mut(id).unwrap(),
            types: self.types,
            origin: self.origin.clone(),
        };
        let (entry, parameters) = builder.block(parameters);
        build(&mut builder, entry, parameters);
        id
    }
}

pub(super) fn shared(target: SsaTypeId) -> EntityType {
    EntityType::Loan {
        kind: LoanKind::Shared,
        target,
    }
}

pub(super) fn exclusive(target: SsaTypeId) -> EntityType {
    EntityType::Loan {
        kind: LoanKind::Exclusive,
        target,
    }
}

pub(super) fn value(entity: EntityId) -> ValueId {
    let EntityId::Value(id) = entity else {
        panic!("value: {entity:?}")
    };
    id
}

pub(super) fn loan(entity: EntityId) -> LoanId {
    let EntityId::Loan(id) = entity else {
        panic!("loan: {entity:?}")
    };
    id
}

fn place(entity: EntityId) -> PlaceId {
    let EntityId::Place(id) = entity else {
        panic!("place: {entity:?}")
    };
    id
}

pub(super) type Target<'a> = (BlockId, &'a [EntityId]);

fn edge((target, arguments): Target<'_>) -> Edge {
    Edge {
        target,
        arguments: arguments.to_vec(),
    }
}

pub(super) struct Build<'a> {
    pub(super) function: &'a mut Function,
    pub(super) types: Types,
    origin: Origin,
}

impl Build<'_> {
    pub(super) fn block(&mut self, parameters: Vec<EntityType>) -> (BlockId, Vec<EntityId>) {
        let id = self
            .function
            .add_block(parameters, self.origin.clone())
            .unwrap();
        (id, self.function.block(id).unwrap().parameters.clone())
    }

    pub(super) fn op(&mut self, block: BlockId, operation: Operation, ty: EntityType) -> EntityId {
        self.function
            .append_instruction(block, operation, vec![ty], self.origin.clone())
            .unwrap()
            .1[0]
    }

    pub(super) fn effect(&mut self, block: BlockId, operation: Operation) {
        self.function
            .append_instruction(block, operation, vec![], self.origin.clone())
            .unwrap();
    }

    pub(super) fn end(&mut self, block: BlockId, ended: EntityId) {
        self.effect(block, Operation::BorrowEnd { loan: loan(ended) });
    }

    fn terminate(&mut self, block: BlockId, kind: TerminatorKind) {
        self.function
            .set_terminator(block, kind, self.origin.clone())
            .unwrap();
    }

    pub(super) fn goto(&mut self, block: BlockId, target: Target<'_>) {
        self.terminate(block, TerminatorKind::Branch(edge(target)));
    }

    pub(super) fn split(
        &mut self,
        block: BlockId,
        condition: EntityId,
        yes: Target<'_>,
        no: Target<'_>,
    ) {
        self.terminate(
            block,
            TerminatorKind::Conditional {
                condition: value(condition),
                when_true: edge(yes),
                when_false: edge(no),
            },
        );
    }

    /// `present` 的最后一个参数是非空视图。
    pub(super) fn presence(
        &mut self,
        block: BlockId,
        source: EntityId,
        absent: Target<'_>,
        present: Target<'_>,
    ) {
        let view = *self
            .function
            .block(present.0)
            .unwrap()
            .parameters
            .last()
            .unwrap();
        self.terminate(
            block,
            TerminatorKind::NullableLoanBranch {
                source: loan(source),
                when_null: edge(absent),
                when_non_null: edge(present),
                view: loan(view),
            },
        );
    }

    pub(super) fn ret(&mut self, block: BlockId, values: &[EntityId]) {
        let values = values.iter().copied().map(value).collect();
        self.terminate(block, TerminatorKind::Return { values });
    }

    pub(super) fn borrow_return(&mut self, block: BlockId, returned: EntityId) {
        let loan = loan(returned);
        self.terminate(block, TerminatorKind::BorrowReturn { loan });
    }

    pub(super) fn abort(&mut self, block: BlockId) {
        self.terminate(block, TerminatorKind::Abort);
    }

    pub(super) fn int(&mut self, block: BlockId, number: i128) -> EntityId {
        let ty = EntityType::Value(self.types.int);
        self.op(
            block,
            Operation::Constant(ScalarConstant::Integer(number)),
            ty,
        )
    }

    pub(super) fn add(&mut self, block: BlockId, left: EntityId, right: EntityId) -> EntityId {
        let ty = EntityType::Value(self.types.int);
        self.op(
            block,
            Operation::Binary {
                operator: BinaryOperator::Add,
                left: value(left),
                right: value(right),
            },
            ty,
        )
    }

    pub(super) fn equals(&mut self, block: BlockId, left: EntityId, number: i128) -> EntityId {
        let right = self.int(block, number);
        let ty = EntityType::Value(self.types.boolean);
        self.op(
            block,
            Operation::Compare {
                operator: ComparisonOperator::Equal,
                left: value(left),
                right: value(right),
            },
            ty,
        )
    }

    pub(super) fn field(&mut self, block: BlockId, base: EntityId, field: usize) -> EntityId {
        let ty = shared(self.types.node_opt);
        let base = loan(base);
        self.op(block, Operation::SharedHeapFieldLoan { base, field }, ty)
    }

    pub(super) fn read(&mut self, block: BlockId, receiver: EntityId, field: usize) -> EntityId {
        let ty = EntityType::Value(self.types.int);
        let receiver = loan(receiver);
        self.op(block, Operation::HeapFieldRead { receiver, field }, ty)
    }

    pub(super) fn rebase(&mut self, block: BlockId, root: EntityId, source: EntityId) -> EntityId {
        let ty = self.function.entity(source).unwrap().ty;
        let (root, source) = (loan(root), loan(source));
        self.op(block, Operation::SharedLoanRebase { root, source }, ty)
    }

    /// `cur = node.next`：投影、归根，再由子到父结束旧链。
    pub(super) fn advance(
        &mut self,
        block: BlockId,
        root: EntityId,
        cursor: EntityId,
        node: EntityId,
    ) -> EntityId {
        let next = self.field(block, node, NEXT);
        let advanced = self.rebase(block, root, next);
        for ended in [next, node, cursor] {
            self.end(block, ended);
        }
        advanced
    }

    pub(super) fn reborrow(&mut self, block: BlockId, source: EntityId) -> EntityId {
        let target = self.function.entity(source).unwrap().ty.semantic_type();
        let source = loan(source);
        self.op(block, Operation::SharedReborrow { source }, shared(target))
    }

    pub(super) fn borrow(&mut self, block: BlockId, owner: EntityId, kind: LoanKind) -> EntityId {
        let target = self.function.entity(owner).unwrap().ty.semantic_type();
        let owner = value(owner);
        let root = self.op(
            block,
            Operation::RootPlace { owner },
            EntityType::Place(target),
        );
        let place = place(root);
        self.op(
            block,
            Operation::BorrowBegin { place, kind },
            EntityType::Loan { kind, target },
        )
    }

    fn chain(&mut self, block: BlockId, values: &[i128]) -> EntityId {
        let t = self.types;
        let nullable = t.node_opt;
        let opt = EntityType::Value(nullable);
        let mut next = self.op(block, Operation::NullableNull { nullable }, opt);
        for number in values.iter().rev() {
            let number = self.int(block, *number);
            let payload = self.allocate(block, (t.node_payload, t.node), &[number, next]);
            let owner = value(payload);
            next = self.op(block, Operation::NullableWrap { nullable, owner }, opt);
        }
        next
    }

    fn allocate(
        &mut self,
        block: BlockId,
        (aggregate, owner): (SsaTypeId, SsaTypeId),
        fields: &[EntityId],
    ) -> EntityId {
        let fields = fields.iter().copied().map(value).collect();
        let payload = self.op(
            block,
            Operation::AggregateConstruct { aggregate, fields },
            EntityType::Value(aggregate),
        );
        let payload = value(payload);
        self.op(
            block,
            Operation::HeapAllocate { owner, payload },
            EntityType::Value(owner),
        )
    }

    /// 新建 `List`，`head` 为给定值的节点链，`count` 为 0，`spare` 为单节点链。
    pub(super) fn list(&mut self, block: BlockId, values: &[i128]) -> EntityId {
        let t = self.types;
        let head = self.chain(block, values);
        let count = self.int(block, 0);
        let spare = self.chain(block, &[1000]);
        self.allocate(block, (t.list_payload, t.list), &[head, count, spare])
    }
}
