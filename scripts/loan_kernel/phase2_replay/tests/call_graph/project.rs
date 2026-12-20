//! 候选侧按 AST 子节点顺序降低。仅给出执行顺序、分支和调用合同，不作所有权判定。
use super::{Argument, Block, Body, Call, Graph, Guard, Kind, Source, Step};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    parser::{BinaryOperator, CallArgument, Expression, FunctionBody, Item, Statement, StringPart},
    type_checking::{
        BuiltinType, UnitCallTarget, UnitElementPlaceDescriptor, UnitExpressionId, UnitTypeKind,
    },
};
use lang_frontend_kernel::input::{BlockId, Edge};
use std::collections::BTreeMap;

pub(super) fn build<'a>(body: &Body<'a>) -> Result<Graph<'a>, String> {
    let mut b = Builder {
        f: body.facts,
        indexed: body.indexed_arguments()?,
        blocks: vec![],
        current: None,
    };
    let entry = b.open();
    match body.body {
        FunctionBody::Block(id) => b.statement(id)?,
        FunctionBody::Expression { expression, .. } => b.expression(expression)?,
        FunctionBody::Absent => return Err("missing callable body".into()),
    }
    Ok(Graph {
        typed: body.facts.typed,
        caller: body.signature.target(),
        span: body.span,
        entry,
        blocks: b.blocks,
    })
}

struct Builder<'a> {
    f: &'a Source<'a>,
    indexed: BTreeMap<UnitExpressionId, UnitElementPlaceDescriptor>,
    blocks: Vec<Block>,
    current: Option<BlockId>,
}

impl Builder<'_> {
    fn open(&mut self) -> BlockId {
        let id = self.blocks.len();
        self.blocks.push(Block {
            steps: vec![],
            guard: None,
            edge: Edge::Return,
        });
        self.current = Some(id);
        id
    }

    fn leave(&mut self) -> Result<BlockId, String> {
        self.current
            .take()
            .ok_or_else(|| "control after unconditional return".into())
    }

    fn step(&mut self, expression: ExpressionId, kind: Kind) -> Result<(), String> {
        let block = self.current.ok_or("unreachable expression after return")?;
        self.blocks[block].steps.push(Step {
            id: self.f.id(expression),
            span: self.f.expression(expression)?.span(),
            kind,
        });
        Ok(())
    }

    fn fork(
        &mut self,
        guard: Guard,
        yes: impl FnOnce(&mut Self) -> Result<(), String>,
        no: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let branch = self.leave()?;
        let first = self.open();
        yes(self)?;
        let left = self.current;
        let second = self.open();
        no(self)?;
        let right = self.current;
        self.blocks[branch].guard = Some(guard);
        self.blocks[branch].edge = Edge::Branch(first, second);
        if left.is_some() || right.is_some() {
            let join = self.open();
            for tail in [left, right].into_iter().flatten() {
                self.blocks[tail].edge = Edge::Goto(join);
            }
        }
        Ok(())
    }

    fn statement(&mut self, id: StatementId) -> Result<(), String> {
        match self.f.statement(id)?.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                for &element in elements {
                    self.statement(element)?;
                }
            }
            Statement::LocalVariable { declaration } => {
                let Item::Variable { initializer, .. } = self.f.item(*declaration)? else {
                    return Err("missing local initializer".into());
                };
                self.expression(*initializer)?;
            }
            Statement::Expression { expression } => self.expression(*expression)?,
            Statement::While {
                condition, body, ..
            } => {
                let before = self.leave()?;
                let header = self.open();
                self.blocks[before].edge = Edge::Goto(header);
                self.expression(*condition)?;
                let test = self.leave()?;
                let first = self.open();
                self.statement(*body)?;
                if let Some(tail) = self.current {
                    self.blocks[tail].edge = Edge::Goto(header);
                }
                let after = self.open();
                self.blocks[test].guard = Some(Guard::Truth(self.f.id(*condition)));
                self.blocks[test].edge = Edge::Branch(first, after);
            }
            _ => return Err("B04: unsupported statement".into()),
        }
        Ok(())
    }

    fn expression(&mut self, id: ExpressionId) -> Result<(), String> {
        let f = self.f;
        match *f.expression(id)?.payload() {
            Expression::Name | Expression::This | Expression::Literal(_) => {}
            Expression::String { ref parts } => {
                for part in parts {
                    if let StringPart::Interpolation { expression, .. } = part {
                        self.expression(*expression)?;
                    }
                }
            }
            Expression::Group { expression }
            | Expression::Prefix {
                operand: expression,
                ..
            } => {
                self.expression(expression)?;
            }
            Expression::Return { value, .. } => {
                if let Some(expr) = value {
                    self.expression(expr)?;
                }
                self.step(id, Kind::Eval)?;
                self.leave()?;
                return Ok(());
            }
            Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } => {
                self.expression(condition)?;
                self.fork(
                    Guard::Truth(f.id(condition)),
                    |b| b.statement(then_branch),
                    |b| else_branch.map_or(Ok(()), |other| b.statement(other)),
                )?;
                if self.current.is_none() {
                    return Ok(());
                }
            }
            Expression::Binary {
                left,
                right,
                operator: BinaryOperator::Elvis,
                ..
            } => {
                self.expression(left)?;
                self.fork(
                    Guard::NonNull(f.id(left)),
                    |_| Ok(()),
                    |b| b.expression(right),
                )?;
            }
            Expression::Binary {
                left,
                right,
                operator: op @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
                ..
            } => {
                self.expression(left)?;
                let guard = Guard::Truth(f.id(left));
                if op == BinaryOperator::LogicalAnd {
                    self.fork(guard, |b| b.expression(right), |_| Ok(()))?;
                } else {
                    self.fork(guard, |_| Ok(()), |b| b.expression(right))?;
                }
            }
            Expression::Binary {
                left,
                right,
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                ..
            } => {
                self.expression(left)?;
                self.expression(right)?;
            }
            Expression::Index { receiver, index } => {
                let place = self
                    .indexed
                    .get(&f.id(id))
                    .ok_or("B04: unsupported subscript")?;
                if place.receiver() != f.id(receiver) || place.index() != f.id(index) {
                    return Err("B04: different element operands".into());
                }
                self.expression(receiver)?;
                self.expression(index)?;
            }
            Expression::Assignment {
                target,
                value,
                operator: lang_frontend::parser::AssignmentOperator::Assign,
                ..
            } if matches!(f.expression(target)?.payload(), Expression::Name) => {
                self.expression(target)?;
                self.expression(value)?;
            }
            Expression::Call {
                callee,
                ref arguments,
                ..
            } => {
                match *f.expression(callee)?.payload() {
                    Expression::Name => {}
                    Expression::Member {
                        receiver,
                        safe: false,
                        ..
                    } if f.typed.construction(f.id(id)).is_none() => self.expression(receiver)?,
                    _ => return Err("B04: unsupported callee".into()),
                }
                for arg in arguments {
                    self.expression(arg.value)?;
                }
                if let Some(ctor) = f.typed.construction(f.id(id)) {
                    return self.step(id, Kind::Construct(ctor.target()));
                }
                return self.call(id, arguments);
            }
            Expression::Member { receiver, safe, .. } => {
                self.expression(receiver)?;
                if f.typed.call(f.id(id)).is_some() {
                    let ty = f
                        .typed
                        .expression_type(f.id(receiver))
                        .ok_or("missing receiver type")?;
                    if safe && matches!(f.typed.types().get(ty), Some(UnitTypeKind::Nullable(_))) {
                        return self.fork(
                            Guard::NonNull(f.id(receiver)),
                            |b| b.call(id, &[]),
                            |b| b.step(id, Kind::Null),
                        );
                    }
                    return self.call(id, &[]);
                }
                if safe {
                    return Err("B04: unsupported safe field".into());
                }
            }
            _ => return Err("B04: unsupported expression".into()),
        }
        self.step(id, Kind::Eval)
    }

    fn call(&mut self, id: ExpressionId, args: &[CallArgument]) -> Result<(), String> {
        let f = self.f;
        let selected = f.typed.call(f.id(id)).ok_or("B04: missing selected call")?;
        // 源码函数也可以返回 Nothing，不能按普通调用继续求值后面的实参。
        if selected.aborts() || selected.return_type() == f.builtin(BuiltinType::Nothing)? {
            return Err("B04: unsupported aborting call".into());
        }
        let arguments = args
            .iter()
            .zip(selected.arguments())
            .map(|(arg, &selected)| {
                Ok(Argument {
                    id: f.id(arg.value),
                    span: arg.span,
                    selected,
                    element: self.indexed.get(&f.id(f.ungroup(arg.value)?)).copied(),
                })
            })
            .collect::<Result<_, String>>()?;
        self.step(
            id,
            Kind::Call(Box::new(Call {
                target: selected.target(),
                target_span: match selected.target() {
                    UnitCallTarget::Declaration(id) => {
                        Some(f.names.index().declarations()[id.index()].name_span())
                    }
                    UnitCallTarget::Symbol(id) => Some(
                        f.names.source_units()[id.source_unit().index()]
                            .resolution()
                            .symbols()[id.symbol().index()]
                        .span(),
                    ),
                    UnitCallTarget::External(_) => None,
                    UnitCallTarget::FunctionValue => {
                        return Err("B04: unsupported indirect call".into());
                    }
                },
                type_arguments: selected.instance().type_arguments().to_vec(),
                receiver: selected.receiver(),
                arguments,
            })),
        )
    }
}
