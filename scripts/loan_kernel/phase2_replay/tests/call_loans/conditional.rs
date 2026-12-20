//! 只处理一次具名布尔分支。两臂各自从入口构造的根开始，E2 仍按静态调用点核销。
use super::{Body, Bytes, Edge, Effect, Evidence, Graph, Kind, State, Trace, host, source};
use crate::call_graph::{Guard, Unit};
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::CompilationUnitOwnership,
    parser::{BinaryOperator, Expression},
    type_checking::{BuiltinType, UnitCallTarget, UnitExpressionId},
};
use lang_frontend_kernel::input::BlockId;
use std::collections::BTreeSet;

pub(crate) struct Conditional<'a> {
    pub(crate) calls: Trace<'a>,
    pub(crate) slots: Vec<(UnitSymbolId, Bytes)>,
    /// 真臂在先。即便两臂预期资源事件完全一致，也不能交换条件边。
    pub(crate) paths: [Vec<BlockId>; 2],
    deferred: Option<UnitExpressionId>,
}

impl Conditional<'_> {
    pub(crate) fn verify(
        &self,
        unit: &Unit<'_>,
        owned: &CompilationUnitOwnership,
    ) -> Result<Evidence, String> {
        self.calls.verify_calls(unit, owned, self.deferred)
    }
}

pub(crate) fn reference<'a>(body: &Body<'a>, graph: &Graph<'_>) -> Result<Conditional<'a>, String> {
    body.verify(graph)?;
    let f = body.facts();
    let entry = &graph.blocks[graph.entry];
    let ([flag], Some(Guard::Truth(test)), Edge::Branch(yes, no)) =
        (body.signature().parameters(), entry.guard, entry.edge)
    else {
        return Err("B05: expected one named condition".into());
    };
    let symbol = f.named_symbol(test.expression())?;
    if flag.symbol() != Some(symbol)
        || flag.ty() != f.builtin(BuiltinType::Boolean)?
        || body.signature().return_type() != f.builtin(BuiltinType::Unit)?
    {
        return Err("B05: expected a Boolean parameter and Unit result".into());
    }
    let (branch, rhs) = f
        .ast
        .expressions()
        .iter()
        .find_map(|(id, node)| match *node.payload() {
            Expression::If { condition, .. } if f.id(condition) == test => Some((f.id(id), None)),
            Expression::Binary {
                operator: op @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
                left,
                right,
                ..
            } if f.id(left) == test => {
                let arm = if op == BinaryOperator::LogicalAnd {
                    yes
                } else {
                    no
                };
                Some((f.id(id), Some((arm, f.id(right)))))
            }
            _ => None,
        })
        .ok_or("B05: expected a direct if or short circuit on the selected guard")?;
    let mut roots = source::roots(body, Some(branch))?;
    roots.remove(&symbol);
    let mut slots = Vec::new();
    let mut arms = [Vec::new(), Vec::new()];
    for (block, b) in graph.blocks.iter().enumerate() {
        for (i, step) in b.steps.iter().enumerate() {
            let expr = step.id.expression();
            match &step.kind {
                Kind::Construct(_) if block == graph.entry => {
                    let (ty, _) = f.resource_constructor(expr, |v| f.literal_text(v))?;
                    let (&root, local) = roots
                        .iter()
                        .find(|(_, r)| {
                            r.ty == ty
                                && r.init.start() < step.span.start()
                                && r.init.end() == step.span.end()
                        })
                        .ok_or("B05: expected a direct local initialization")?;
                    slots.push((root, host::bytes(local.init)));
                }
                Kind::Call(c) if matches!(c.target, UnitCallTarget::External(_)) => {
                    f.literal_text(f.print_operand(expr)?)?;
                }
                Kind::Call(c)
                    if matches!(c.target, UnitCallTarget::Declaration(_))
                        && (block == yes || block == no) =>
                {
                    // 短路只能交付右操作数对应的那次调用，公共尾部不属于任何一臂。
                    let result = match rhs {
                        None => BuiltinType::Unit,
                        Some(site) if site == (block, step.id) => BuiltinType::Boolean,
                        Some(_) => return Err("B05: expected the direct RHS call".into()),
                    };
                    f.unary_call_returning(expr, result)?;
                    arms[usize::from(block == no)].push(step);
                }
                Kind::Eval
                    if step.id == test
                        || step.id == branch
                        || matches!(
                            f.expression(expr)?.payload(),
                            Expression::Return { value: None, .. }
                        ) => {}
                // 构造、打印和交付都只接受直接的一元实参，不能略去赋值或额外读取。
                Kind::Eval
                    if b.steps
                        .get(i + 1)
                        .is_some_and(|next| f.direct_operand(next.id.expression()) == Ok(expr)) => {
                }
                _ => return Err("B05: unsupported conditional effect".into()),
            }
        }
    }
    if slots.len() != roots.len() || arms.iter().all(Vec::is_empty) {
        return Err("B05: expected entry owners and an arm handoff".into());
    }
    let operands = source::operands(body, arms.iter().flatten().copied(), &roots)?;
    let mut calls = Trace {
        typed: f.typed,
        unit: f.unit,
        return_operand: None,
        calls: BTreeSet::new(),
        roots,
        operands,
        events: vec![],
        errors: vec![],
    };
    let mut paths = [vec![graph.entry, yes], vec![graph.entry, no]];
    let mut moved = [BTreeSet::new(), BTreeSet::new()];
    for ((path, steps), taken) in paths.iter_mut().zip(arms).zip(&mut moved) {
        let mut state = State::default();
        for step in steps {
            let Kind::Call(c) = &step.kind else {
                unreachable!()
            };
            let a = calls.operands[&c.arguments[0].id];
            if a.effect != Effect::Move {
                return Err("B05: expected a whole-root handoff".into());
            }
            calls.calls.insert(step.id);
            state.apply(a, &calls.roots)?;
        }
        calls.events.extend(state.events);
        calls.errors.extend(state.errors);
        taken.extend(state.moved.into_keys());
        match graph.blocks[path[1]].edge {
            Edge::Return => {}
            Edge::Goto(join) if matches!(graph.blocks[join].edge, Edge::Return) => path.push(join),
            _ => return Err("B05: unsupported conditional control flow".into()),
        }
    }
    // 提前返回的臂不参加合流，只有到达同一出口且持有根不同才会延后。
    let deferred =
        (calls.errors.is_empty() && paths[0].last() == paths[1].last() && moved[0] != moved[1])
            .then_some(branch);
    Ok(Conditional {
        calls,
        slots,
        paths,
        deferred,
    })
}
