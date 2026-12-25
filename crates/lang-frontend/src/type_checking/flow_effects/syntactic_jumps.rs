//! Prove a missing normal successor without type facts or constant evaluation.

use std::collections::BTreeMap;

use super::{
    SyntacticBooleanOutcomes,
    when_prefix::{visit_when_prefix, when_operand},
    when_prefix_jumps_kernel::{
        CallCalleeShape, CallEvalScope, call_callee_eval_scope, if_stops, sequence_stops_by,
        when_stops,
    },
};
use crate::{
    ast::{AstError, ExpressionId, StatementId},
    parser::{BinaryOperator, Expression, Item, Statement, StringPart, WhenEntry},
};

#[derive(Clone, Copy)]
enum Node {
    Expression(ExpressionId),
    Statement(StatementId),
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum NodeKey {
    Expression(usize),
    Statement(usize),
}

impl Node {
    fn key(self) -> NodeKey {
        match self {
            Self::Expression(id) => NodeKey::Expression(id.index()),
            Self::Statement(id) => NodeKey::Statement(id.index()),
        }
    }
}

enum Rule<'a> {
    Known(bool),
    Sequence(Vec<Node>),
    If {
        condition: Node,
        then_branch: Node,
        else_branch: Option<Node>,
    },
    When {
        subject: Option<ExpressionId>,
        entries: &'a [WhenEntry],
    },
}

enum Work<'a> {
    Visit(Node),
    Finish(Node, Rule<'a>),
}

pub(super) struct SyntacticJumps<'a, 'b> {
    outcomes: &'b SyntacticBooleanOutcomes<'a>,
    stops: BTreeMap<NodeKey, bool>,
}

impl<'a, 'b> SyntacticJumps<'a, 'b> {
    pub(super) fn new(outcomes: &'b SyntacticBooleanOutcomes<'a>) -> Self {
        Self {
            outcomes,
            stops: BTreeMap::new(),
        }
    }

    pub(super) fn expression_stops(&mut self, id: ExpressionId) -> Result<bool, AstError> {
        self.prove(Node::Expression(id))
    }

    pub(super) fn statement_stops(&mut self, id: StatementId) -> Result<bool, AstError> {
        self.prove(Node::Statement(id))
    }

    fn prove(&mut self, root: Node) -> Result<bool, AstError> {
        if let Some(&stops) = self.stops.get(&root.key()) {
            return Ok(stops);
        }
        let mut pending = vec![Work::Visit(root)];
        while let Some(work) = pending.pop() {
            match work {
                Work::Visit(node) if !self.stops.contains_key(&node.key()) => {
                    let rule = self.rule(node)?;
                    let children = pending.len();
                    match &rule {
                        Rule::Known(value) => {
                            self.stops.insert(node.key(), *value);
                            continue;
                        }
                        Rule::Sequence(nodes) => {
                            pending.extend(nodes.iter().rev().copied().map(Work::Visit));
                        }
                        Rule::If {
                            condition,
                            then_branch,
                            else_branch,
                        } => {
                            pending.extend(else_branch.iter().copied().map(Work::Visit));
                            pending.push(Work::Visit(*then_branch));
                            pending.push(Work::Visit(*condition));
                        }
                        Rule::When { subject, entries } => {
                            for entry in entries.iter().rev() {
                                pending.push(Work::Visit(Node::Statement(entry.body)));
                                pending.extend(
                                    entry
                                        .conditions
                                        .iter()
                                        .rev()
                                        .filter_map(when_operand)
                                        .map(|operand| Work::Visit(Node::Expression(operand))),
                                );
                            }
                            pending.extend(
                                subject.iter().map(|id| Work::Visit(Node::Expression(*id))),
                            );
                        }
                    }
                    // The stack visits children before publishing the parent proof.
                    pending.insert(children, Work::Finish(node, rule));
                }
                Work::Visit(_) => {}
                Work::Finish(node, rule) => {
                    let stops = |child: Node| self.stops[&child.key()];
                    let result = match rule {
                        Rule::Known(value) => value,
                        Rule::Sequence(nodes) => sequence_stops_by(&nodes, |&child| stops(child)),
                        Rule::If {
                            condition,
                            then_branch,
                            else_branch,
                        } => {
                            if stops(condition) {
                                if_stops(true, false, None)
                            } else if !stops(then_branch) {
                                if_stops(false, false, None)
                            } else {
                                if_stops(false, true, else_branch.map(stops))
                            }
                        }
                        Rule::When { subject, entries } => {
                            let subject_stops =
                                subject.is_some_and(|id| stops(Node::Expression(id)));
                            if subject_stops {
                                when_stops(true, true, true)
                            } else {
                                let mut may_complete = false;
                                let may_miss = visit_when_prefix(
                                    entries,
                                    subject.is_some(),
                                    |id| Ok(stops(Node::Expression(id))),
                                    |id| self.outcomes.possible_results(id),
                                    |entry, _, may_match| {
                                        may_complete |=
                                            may_match && !stops(Node::Statement(entry.body));
                                    },
                                )?;
                                when_stops(false, may_miss, may_complete)
                            }
                        }
                    };
                    self.stops.insert(node.key(), result);
                }
            }
        }
        Ok(self.stops[&root.key()])
    }

    fn rule(&self, node: Node) -> Result<Rule<'a>, AstError> {
        let ast = self.outcomes.ast;
        Ok(match node {
            Node::Expression(id) => match ast.expressions().get(id)?.payload() {
                Expression::Return { .. }
                | Expression::Break { .. }
                | Expression::Continue { .. } => Rule::Known(true),
                Expression::Group { expression }
                | Expression::Cast { expression, .. }
                | Expression::TypeTest { expression, .. }
                | Expression::Prefix {
                    operand: expression,
                    ..
                }
                | Expression::NonNullAssert {
                    operand: expression,
                    ..
                }
                | Expression::Propagate {
                    value: expression, ..
                }
                | Expression::CallableReference {
                    receiver: Some(expression),
                    ..
                } => Rule::Sequence(vec![Node::Expression(*expression)]),
                Expression::Index { receiver, index } => {
                    Rule::Sequence(vec![Node::Expression(*receiver), Node::Expression(*index)])
                }
                Expression::Assignment { target, value, .. } => {
                    Rule::Sequence(vec![Node::Expression(*target), Node::Expression(*value)])
                }
                Expression::Binary {
                    left,
                    operator,
                    right,
                    ..
                } => match operator {
                    BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr
                        if !self.outcomes.rhs_is_required(*left, *operator) =>
                    {
                        Rule::Sequence(vec![Node::Expression(*left)])
                    }
                    BinaryOperator::Elvis => Rule::Sequence(vec![Node::Expression(*left)]),
                    _ => Rule::Sequence(vec![Node::Expression(*left), Node::Expression(*right)]),
                },
                Expression::String { parts } => Rule::Sequence(
                    parts
                        .iter()
                        .filter_map(|part| match part {
                            StringPart::Interpolation { expression, .. } => {
                                Some(Node::Expression(*expression))
                            }
                            _ => None,
                        })
                        .collect(),
                ),
                Expression::Member { receiver, .. } => {
                    Rule::Sequence(vec![Node::Expression(*receiver)])
                }
                Expression::Call {
                    callee, arguments, ..
                } => {
                    let callee_payload = ast.expressions().get(*callee)?.payload();
                    let (shape, member_receiver) = match callee_payload {
                        Expression::Name | Expression::SuperMember { .. } => {
                            (CallCalleeShape::NameOrSuper, None)
                        }
                        Expression::Member {
                            receiver,
                            safe: false,
                            ..
                        } => (CallCalleeShape::DirectMember, Some(*receiver)),
                        // Only receiver evaluation is unconditional for a safe call.
                        Expression::Member {
                            receiver,
                            safe: true,
                            ..
                        } => (CallCalleeShape::SafeMember, Some(*receiver)),
                        _ => (CallCalleeShape::Other, None),
                    };
                    match call_callee_eval_scope(shape) {
                        CallEvalScope::ArgumentsOnly => Rule::Sequence(
                            arguments
                                .iter()
                                .map(|arg| Node::Expression(arg.value))
                                .collect(),
                        ),
                        CallEvalScope::ReceiverAndArguments => Rule::Sequence(
                            member_receiver
                                .into_iter()
                                .chain(arguments.iter().map(|arg| arg.value))
                                .map(Node::Expression)
                                .collect(),
                        ),
                        CallEvalScope::ReceiverOnly => Rule::Sequence(
                            member_receiver.into_iter().map(Node::Expression).collect(),
                        ),
                        // `(f)(x)`、`fs[i](x)` 等：先求值 callee 自身，再求值全部实参。
                        CallEvalScope::CalleeAndArguments => Rule::Sequence(
                            std::iter::once(*callee)
                                .chain(arguments.iter().map(|arg| arg.value))
                                .map(Node::Expression)
                                .collect(),
                        ),
                    }
                }
                Expression::If {
                    condition,
                    then_branch,
                    else_branch,
                    ..
                } => Rule::If {
                    condition: Node::Expression(*condition),
                    then_branch: Node::Statement(*then_branch),
                    else_branch: else_branch.map(Node::Statement),
                },
                Expression::When {
                    subject, entries, ..
                } => Rule::When {
                    subject: *subject,
                    entries,
                },
                _ => Rule::Known(false),
            },
            Node::Statement(id) => match ast.statements().get(id)?.payload() {
                Statement::Block { elements } | Statement::ControlBody { elements } => {
                    Rule::Sequence(elements.iter().copied().map(Node::Statement).collect())
                }
                Statement::Expression { expression } => {
                    Rule::Sequence(vec![Node::Expression(*expression)])
                }
                Statement::LocalDestructuring { initializer, .. } => {
                    Rule::Sequence(vec![Node::Expression(*initializer)])
                }
                Statement::LocalVariable { declaration } => {
                    match ast.items().get(*declaration)?.payload() {
                        Item::Variable { initializer, .. } => {
                            Rule::Sequence(vec![Node::Expression(*initializer)])
                        }
                        _ => Rule::Known(false),
                    }
                }
                // Loop headers are evaluated before entering the nested loop body.
                Statement::While { condition, .. } => {
                    Rule::Sequence(vec![Node::Expression(*condition)])
                }
                Statement::For { source, .. } => Rule::Sequence(vec![Node::Expression(*source)]),
                // A jump within a nested loop or callable does not prove that this node stops.
                _ => Rule::Known(false),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer::lex, parser::parse_file, source::SourceMap};

    #[test]
    fn a_safe_member_call_may_complete_without_evaluating_its_argument() {
        let mut sources = SourceMap::new();
        let source = sources
            .add_source(
                "safe-member.ko",
                "fun run(): Unit { loop { gate?.cond(break); gate(break)?.cond(0) } }",
            )
            .unwrap();
        let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
        assert!(parsed.diagnostics().is_empty());
        let ast = parsed.ast();
        let outcomes = SyntacticBooleanOutcomes::new(ast);
        let mut jumps = SyntacticJumps::new(&outcomes);
        for (source_text, stops) in [("gate?.cond(break)", false), ("gate(break)?.cond(0)", true)] {
            let (call, _) = ast
                .expressions()
                .iter()
                .find(|(_, node)| sources.slice(node.span()) == Ok(source_text))
                .expect("the original safe member call");
            assert_eq!(
                jumps.expression_stops(call).unwrap(),
                stops,
                "{source_text}"
            );
        }
    }

    #[test]
    fn parenthesized_function_value_call_matches_direct_call_in_while_condition() {
        use crate::{
            name_resolution::resolve_names,
            type_checking::{check_types, standard_environments},
        };

        let bare = "\
fun run(cond: (Int, Int) -> Boolean, seed: Int?): Int {
    var x: Int? = seed
    if (x == null) { return 0 }
    loop {
        while (cond(x, break)) {
            x = null
        }
        return x
    }
    return x
}
";
        let parenthesized = "\
fun run(cond: (Int, Int) -> Boolean, seed: Int?): Int {
    var x: Int? = seed
    if (x == null) { return 0 }
    loop {
        while ((cond)(x, break)) {
            x = null
        }
        return x
    }
    return x
}
";
        for (name, text) in [("bare.ko", bare), ("parenthesized.ko", parenthesized)] {
            let mut sources = SourceMap::new();
            let source = sources.add_source(name, text).unwrap();
            let parsed = parse_file(&sources, &lex(&sources, source).unwrap()).unwrap();
            assert!(
                parsed.diagnostics().is_empty(),
                "{name}: {:?}",
                parsed.diagnostics()
            );
            let (name_env, type_env) = standard_environments();
            let names = resolve_names(&sources, &parsed, &name_env).unwrap();
            assert!(
                names.diagnostics().is_empty(),
                "{name}: {:?}",
                names.diagnostics()
            );
            let typed = check_types(&sources, &parsed, &names, &type_env).unwrap();
            assert!(
                typed.diagnostics().is_empty(),
                "{name} should preserve non-null narrowing across unreachable while body: {:?}",
                typed.diagnostics()
            );
        }
    }
}
