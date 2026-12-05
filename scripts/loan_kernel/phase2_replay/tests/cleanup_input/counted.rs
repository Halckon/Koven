//! 只消去已核实的 Int 计数器。保留真实回边，由整图检查决定资源操作是否合法。
use super::{
    Block, Edge, Input, Op, Slots, Source, Step, at_end, bytes, roots::close_slots, with_unary_body,
};
use koven_offline_kernel::{
    Failure,
    cleanup::trace::Replay,
    input::{BlockId, Span},
    ownership::{common_prior_move, unique_prior_move},
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitSymbolId},
    parser::{
        AssignmentOperator, BinaryOperator, Expression, Item, LiteralKind, NameMarker, Statement,
        VariableKind,
    },
    type_checking::BuiltinType,
};

pub(in super::super) fn counted_from_source(source: &str, target: &str) -> Result<Input, String> {
    Ok(project_counted(source, target)?.input)
}

pub(in super::super) struct Counted {
    input: Input,
    tail: BlockId,
    body: Span,
}

#[derive(Debug)]
pub(in super::super) struct MoveDiagnostic {
    pub(in super::super) failure: Failure,
    pub(in super::super) prior: Result<Option<Span>, Failure>,
}

impl Counted {
    /// 整图先决定是否拒绝。仅在选取移动诊断时，区分本轮错误与回边派生错误。
    /// 消费私有投影，避免把截断后的图交给清理或路径重放。
    pub(in super::super) fn move_diagnostic(mut self) -> Result<Option<MoveDiagnostic>, Failure> {
        let Some(mut failure) = move_failure(&self.input)? else {
            return Ok(None);
        };
        let backedge = std::mem::replace(&mut self.input.blocks[self.tail].edge, Edge::Return);
        let prior = match move_failure(&self.input)? {
            Some(first @ Failure::Reject { span, .. })
                if self.body.start <= span.start && span.end <= self.body.end =>
            {
                failure = first;
                unique_prior_move(&self.input)
            }
            // 入口错误不抑制回边检查，也不能与其他失败合并。
            Some(_) => {
                self.input.blocks[self.tail].edge = backedge;
                unique_prior_move(&self.input)
            }
            None => {
                self.input.blocks[self.tail].edge = backedge;
                // 首轮合法时，下一轮的不同读取可能都源自同一次消费。
                // 只在整图证实共同来源后才用它定位回边诊断。
                let prior = common_prior_move(&self.input);
                if let (Ok(Some(origin)), Failure::Reject { span, .. }) = (&prior, &mut failure) {
                    *span = *origin;
                }
                prior
            }
        };
        Ok(Some(MoveDiagnostic { failure, prior }))
    }
}

fn move_failure(input: &Input) -> Result<Option<Failure>, Failure> {
    match Replay::new(input) {
        Ok(_) => Ok(None),
        Err(
            error @ Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                ..
            },
        ) => Ok(Some(error)),
        Err(error) => Err(error),
    }
}

pub(in super::super) fn project_counted(source: &str, target: &str) -> Result<Counted, String> {
    with_unary_body(
        source,
        None,
        target,
        BuiltinType::Int,
        |facts, _, limit, body| project_body(facts, source, limit, body),
    )
}

fn project_body(
    facts: &Source<'_>,
    source: &str,
    limit: UnitSymbolId,
    body: StatementId,
) -> Result<Counted, String> {
    let [prefix @ .., counter, tail] = facts.block(body)? else {
        return Err("expected a counter and a final while loop".into());
    };
    let Statement::While {
        condition,
        body: inner,
        ..
    } = *facts.statement(*tail)?.payload()
    else {
        return Err("expected a final while loop".into());
    };
    let [increment, effects @ ..] = facts.block(inner)? else {
        return Err("expected a counter increment".into());
    };
    let index = facts.counter(source, *counter)?;
    facts.check_bound(condition, index, limit)?;
    facts.increment(source, *increment, index)?;

    let mut slots = Slots::default();
    let mut entry = Vec::new();
    // 计数宿主不重放打印，块号仍按下方实际推入的块编号传入。
    let mut outputs = super::output::Outputs::default();
    for &id in prefix {
        reject_factory_replacement(facts, id)?;
        facts.project_statement(id, true, &mut slots, 0, &mut entry, &mut outputs)?;
    }
    let inner_span = bytes(facts.statement(inner)?.span());
    let mut blocks = vec![
        Block {
            statements: entry,
            edge: Edge::Goto(1),
            span: bytes(facts.statement(*counter)?.span()),
        },
        Block {
            statements: vec![],
            edge: Edge::Branch(2, 3),
            span: bytes(facts.expression(condition)?.span()),
        },
        Block {
            statements: vec![],
            edge: Edge::Goto(1),
            span: inner_span,
        },
        Block {
            statements: vec![],
            edge: Edge::Return,
            span: at_end(bytes(facts.statement(body)?.span())),
        },
    ];
    let mut active = Vec::new();
    let mut tail = 2;
    for (position, &id) in effects.iter().enumerate() {
        let node = facts.statement(id)?;
        if let Statement::Expression { expression } = node.payload()
            && let Expression::If {
                condition,
                then_branch,
                else_branch,
                ..
            } = facts.expression(*expression)?.payload()
        {
            facts.check_bound(*condition, index, limit)?;
            let yes = facts.control_arm(then_branch)?;
            let no = match else_branch {
                Some(id) => facts.control_arm(id)?,
                None => (
                    &[][..],
                    at_end(bytes(facts.expression(*expression)?.span())),
                ),
            };
            let first = blocks.len();
            tail = first + 2;
            blocks[2].edge = Edge::Branch(first, first + 1);
            blocks[2].span = bytes(facts.expression(*condition)?.span());
            let mut has_continuation = false;
            // 槽编号按声明身份共享，活跃寿命只属于实际进入的臂。
            for (ids, span) in [yes, no] {
                let (ids, returned) = facts.split_return(ids)?;
                let mut statements = Vec::new();
                let mut arm = Vec::new();
                for &id in ids {
                    let block = blocks.len();
                    facts.iteration_step(
                        id,
                        &mut slots,
                        block,
                        &mut arm,
                        &mut statements,
                        &mut outputs,
                    )?;
                }
                let (edge, span) = if let Some(exit) = returned {
                    // 返回绕过公共后缀。另一臂仍需本轮槽，不能清空 active。
                    close_slots(&arm, exit, &mut statements);
                    close_slots(&active, exit, &mut statements);
                    (Edge::Return, exit)
                } else {
                    has_continuation = true;
                    close_slots(&arm, at_end(span), &mut statements);
                    (Edge::Goto(tail), span)
                };
                blocks.push(Block {
                    statements,
                    edge,
                    span,
                });
            }
            if !has_continuation {
                return Err("expected at least one arm to continue the counted loop".into());
            }
            let mut statements = Vec::new();
            for &id in &effects[position + 1..] {
                reject_factory_replacement(facts, id)?;
                let block = blocks.len();
                facts.project_statement(
                    id,
                    false,
                    &mut slots,
                    block,
                    &mut statements,
                    &mut outputs,
                )?;
            }
            blocks.push(Block {
                statements,
                edge: Edge::Goto(1),
                span: inner_span,
            });
            break;
        }
        facts.iteration_step(
            id,
            &mut slots,
            2,
            &mut active,
            &mut blocks[2].statements,
            &mut outputs,
        )?;
    }
    close_slots(&active, at_end(inner_span), &mut blocks[tail].statements);
    Ok(Counted {
        input: slots.into_input(source.len(), blocks),
        tail,
        body: inner_span,
    })
}

impl Source<'_> {
    fn iteration_step(
        &self,
        id: StatementId,
        slots: &mut Slots,
        block: BlockId,
        active: &mut Vec<usize>,
        iteration: &mut Vec<Step>,
        outputs: &mut super::output::Outputs,
    ) -> Result<(), String> {
        let node = self.statement(id)?;
        if let Statement::LocalVariable { declaration } = *node.payload() {
            if !matches!(
                self.item(declaration)?,
                Item::Variable {
                    kind: VariableKind::Val,
                    ..
                }
            ) {
                return Err("expected an immutable iteration local".into());
            }
            let (slot, initializer) = self.declare(declaration, true, slots)?;
            let span = bytes(node.span());
            active.push(slot);
            iteration.push(Step {
                op: Op::StorageLive(slot),
                span,
            });
            iteration.push(initializer.into_step(slot, span));
        } else {
            reject_factory_replacement(self, id)?;
            self.project_statement(id, false, slots, block, iteration, outputs)?;
        }
        Ok(())
    }

    fn check_bound(
        &self,
        condition: ExpressionId,
        index: UnitSymbolId,
        limit: UnitSymbolId,
    ) -> Result<(), String> {
        let (left, right) = self.binary(condition, BinaryOperator::Less)?;
        if self.named_symbol(left)? != index || self.named_symbol(right)? != limit {
            return Err("expected the counter below the selected limit".into());
        }
        Ok(())
    }

    fn counter(&self, source: &str, id: StatementId) -> Result<UnitSymbolId, String> {
        let Statement::LocalVariable { declaration } = *self.statement(id)?.payload() else {
            return Err("expected a local counter".into());
        };
        let Item::Variable {
            kind: VariableKind::Var,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = self.item(declaration)?
        else {
            return Err("expected a mutable counter".into());
        };
        let symbol = self.symbol_at(*name, SymbolKind::Variable)?;
        if self.typed.symbol_type(symbol) != Some(self.builtin(BuiltinType::Int)?) {
            return Err("expected an Int counter".into());
        }
        self.counter_literal(source, *initializer, "0")?;
        Ok(symbol)
    }

    fn counter_literal(
        &self,
        source: &str,
        expr: ExpressionId,
        expected: &str,
    ) -> Result<(), String> {
        let node = self.expression(expr)?;
        let span = bytes(node.span());
        if matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
            && source.get(span.start..span.end) == Some(expected)
        {
            return Ok(());
        }
        Err(format!("expected counter literal {expected}"))
    }

    fn binary(
        &self,
        expr: ExpressionId,
        expected: BinaryOperator,
    ) -> Result<(ExpressionId, ExpressionId), String> {
        if let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = *self.expression(expr)?.payload()
            && operator == expected
        {
            return Ok((left, right));
        }
        Err(format!("expected counter operation {expected:?}"))
    }

    fn increment(&self, source: &str, id: StatementId, index: UnitSymbolId) -> Result<(), String> {
        let expr = self.expr_statement(id)?;
        let Expression::Assignment {
            target,
            operator: AssignmentOperator::Assign,
            value,
            ..
        } = *self.expression(expr)?.payload()
        else {
            return Err("expected a direct counter assignment".into());
        };
        let assignment = self
            .typed
            .assignment(self.id(expr))
            .ok_or("missing counter assignment")?;
        let (left, right) = self.binary(value, BinaryOperator::Add)?;
        if self.named_symbol(target)? != index
            || self.named_symbol(left)? != index
            || assignment.target() != self.id(target)
            || assignment.value() != self.id(value)
            || assignment.operator() != AssignmentOperator::Assign
            || assignment.target_type() != self.builtin(BuiltinType::Int)?
            || !assignment.falls_through()
        {
            return Err("expected an increment of the selected counter".into());
        }
        self.counter_literal(source, right, "1")
    }
}

/// 共享投影会内联工厂函数体；计数宿主只接受根间移交和直接构造的替换。
fn reject_factory_replacement(facts: &Source<'_>, id: StatementId) -> Result<(), String> {
    let Statement::Expression { expression } = *facts.statement(id)?.payload() else {
        return Ok(());
    };
    let Expression::Assignment { value, .. } = *facts.expression(expression)?.payload() else {
        return Ok(());
    };
    if matches!(facts.expression(value)?.payload(), Expression::Name)
        || facts.typed.construction(facts.id(value)).is_some()
    {
        return Ok(());
    }
    Err("counted loops do not replay factory replacements".into())
}
