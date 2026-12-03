//! 单个 Boolean 分支提前返回时，只关闭该源码位置之前已进入的词法槽。
use super::roots::Initializer;
use super::{Block, Edge, Input, Op, Slots, Source, Span, Step, at_end, bytes, with_guarded_body};
use koven_offline_kernel::cleanup::ResourceId;
use lang_frontend::{
    ast::StatementId,
    name_resolution::UnitSymbolId,
    parser::{Expression, Statement},
};
use std::collections::BTreeMap;

mod entry;
use super::output::Outputs;
pub(super) use entry::main_output;
pub(in super::super) use entry::scoped_main_output_literals;

pub(in super::super) fn scoped_from_source(source: &str, target: &str) -> Result<Input, String> {
    Ok(project(source, target)?.0)
}

pub(in super::super) fn scoped_output_literals(
    source: &str,
    target: &str,
) -> Result<BTreeMap<bool, Vec<Span>>, String> {
    let (input, outputs) = project(source, target)?;
    outputs.by_branch(&input)
}

fn project(source: &str, target: &str) -> Result<(Input, Outputs), String> {
    with_guarded_body(source, None, target, |facts, _, guard, body| {
        project_body(facts, guard, body, source.len())
    })
}

fn project_body(
    facts: &Source<'_>,
    guard: UnitSymbolId,
    body: StatementId,
    source_len: usize,
) -> Result<(Input, Outputs), String> {
    let mut graph = ScopedGraph {
        guard,
        slots: Slots::default(),
        outputs: Outputs::default(),
        active: Vec::new(),
        steps: Vec::new(),
        blocks: Vec::new(),
    };
    if graph.scope(facts, body, true)? || graph.blocks.is_empty() {
        return Err("requires one guarded early return and a normal fallthrough".into());
    }
    graph.finish(Edge::Return, at_end(bytes(facts.statement(body)?.span())));
    Ok((
        graph.slots.into_input(source_len, graph.blocks),
        graph.outputs,
    ))
}

struct ScopedGraph {
    guard: UnitSymbolId,
    slots: Slots,
    outputs: Outputs,
    /// 活跃词法槽按声明顺序入栈，根槽留给内核的 Return 清理。
    active: Vec<usize>,
    steps: Vec<Step>,
    blocks: Vec<Block>,
}

impl ScopedGraph {
    fn finish(&mut self, edge: Edge, span: Span) -> usize {
        let id = self.blocks.len();
        self.blocks.push(Block {
            statements: std::mem::take(&mut self.steps),
            edge,
            span,
        });
        id
    }

    fn close_since(&mut self, mark: usize, span: Span) {
        self.steps
            .extend(self.active[mark..].iter().rev().map(|&slot| Step {
                op: Op::StorageDead(slot),
                span,
            }));
    }

    /// 返回 true 表示当前源码路径已终止，调用方不再发出该域的正常关闭。
    fn scope(&mut self, facts: &Source<'_>, id: StatementId, root: bool) -> Result<bool, String> {
        let node = facts.statement(id)?;
        let ids = match node.payload() {
            Statement::Block { elements } | Statement::ControlBody { elements } => {
                elements.as_slice()
            }
            _ => std::slice::from_ref(&id), // 单语句 if 分支。
        };
        let mark = self.active.len();
        let mut returned = false;
        for &id in ids {
            if returned {
                return Err("unreachable statement after the modeled return".into());
            }
            let node = facts.statement(id)?;
            let span = bytes(node.span());
            match node.payload() {
                Statement::Block { .. } => returned = self.scope(facts, id, false)?,
                Statement::LocalVariable { declaration } => {
                    let (slot, initializer) =
                        facts.declare(*declaration, !root, &mut self.slots)?;
                    if !root {
                        self.active.push(slot);
                        self.steps.push(Step {
                            op: Op::StorageLive(slot),
                            span,
                        });
                    }
                    let step = match initializer {
                        Initializer::Construct { literal } => {
                            self.outputs.constructors.insert(
                                ResourceId {
                                    block: self.blocks.len(),
                                    init_index: self.steps.len(),
                                },
                                literal,
                            );
                            Step {
                                op: Op::Init(slot),
                                span,
                            }
                        }
                        Initializer::Transfer(source) => Step {
                            op: Op::Transfer {
                                from: source.local,
                                to: slot,
                            },
                            span: source.span,
                        },
                    };
                    self.steps.push(step);
                }
                Statement::Expression { expression } => {
                    match facts.expression(*expression)?.payload() {
                        Expression::If {
                            condition,
                            then_branch,
                            else_branch: None,
                            ..
                        } if self.blocks.is_empty()
                            && facts.is_guard(*condition, self.guard)? =>
                        {
                            let branch = self
                                .finish(Edge::Return, bytes(facts.expression(*condition)?.span()));
                            let arm = self.blocks.len();
                            if !self.scope(facts, *then_branch, false)? {
                                return Err("the selected if arm must return".into());
                            }
                            self.blocks[branch].edge = Edge::Branch(arm, self.blocks.len());
                        }
                        Expression::Return { value: None, .. } => {
                            self.close_since(0, span);
                            self.finish(Edge::Return, span);
                            returned = true;
                        }
                        Expression::Call { .. } => {
                            let literal = facts.literal_text(facts.print_operand(*expression)?)?;
                            self.outputs
                                .prints
                                .entry(self.blocks.len())
                                .or_default()
                                .push((self.steps.len(), literal));
                        }
                        _ => return Err("unsupported expression in scoped cleanup".into()),
                    }
                }
                _ => return Err("unsupported statement in scoped cleanup".into()),
            }
        }
        if !returned {
            self.close_since(mark, at_end(bytes(node.span())));
        }
        self.active.truncate(mark);
        Ok(returned)
    }
}
