//! Independent future uses for closed straight-line borrow-result scopes.
//! This does not use owned-value ASAP liveness or shorten call-scoped loans.
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ast::{ExpressionId, StatementId},
    parser::{BinaryOperator, Expression, Item, ParsedFile, Statement, StringPart, VariableKind},
};

use super::{
    OwnershipCheckingError,
    borrow_last_use_kernel::{
        compute_dead_bindings, is_supported_straight_line_binary_op, should_record_after_statement,
    },
};

pub(crate) struct StraightLineBorrowUses<S> {
    after: BTreeMap<usize, BTreeSet<S>>,
}

impl<S: Copy + Ord> StraightLineBorrowUses<S> {
    /// Opaque control flow/capture makes the entire sequence conservative.
    #[cfg(test)]
    pub(crate) fn build(
        parsed: &ParsedFile,
        elements: &[StatementId],
        root: impl FnMut(ExpressionId) -> Result<Option<S>, OwnershipCheckingError>,
    ) -> Result<Option<Self>, OwnershipCheckingError> {
        Self::build_with_closed_control(
            parsed,
            elements,
            root,
            None,
            |_, _| false,
            |_, _, _| false,
            |_| false,
        )
    }

    pub(crate) fn build_with_closed_control(
        parsed: &ParsedFile,
        elements: &[StatementId],
        mut root: impl FnMut(ExpressionId) -> Result<Option<S>, OwnershipCheckingError>,
        closed_control: Option<(StatementId, ExpressionId, &[StatementId])>,
        ordinary_destructuring: impl Fn(StatementId, ExpressionId) -> bool,
        copyable_elvis: impl Fn(ExpressionId, ExpressionId, ExpressionId) -> bool,
        independent_lambda: impl Fn(ExpressionId) -> bool,
    ) -> Result<Option<Self>, OwnershipCheckingError> {
        let (mut declares_borrow, mut declares_cursor) = (false, false);
        for &statement in elements {
            if let Statement::LocalVariable { declaration } =
                parsed.ast().statements().get(statement)?.payload()
                && let Item::Variable { kind, .. } =
                    parsed.ast().items().get(*declaration)?.payload()
            {
                declares_borrow |= matches!(kind, VariableKind::BorrowVal(_));
                declares_cursor |= matches!(kind, VariableKind::BorrowVar(_));
            }
        }
        if declares_cursor {
            // 已证明的 Range 闭合控制沿用下方规则；两者同现时保守持有到作用域退出。
            return if closed_control.is_none() {
                Self::build_cursor_scope(parsed, elements, root)
            } else {
                Ok(None)
            };
        }
        if !declares_borrow {
            return Ok(None);
        }
        let mut after = BTreeMap::new();
        let mut future = BTreeSet::new();
        for &statement in elements.iter().rev() {
            let expression = match parsed.ast().statements().get(statement)?.payload() {
                Statement::Expression { expression } => *expression,
                Statement::LocalVariable { declaration } => {
                    let Item::Variable { initializer, .. } =
                        parsed.ast().items().get(*declaration)?.payload()
                    else {
                        return Ok(None);
                    };
                    *initializer
                }
                Statement::LocalDestructuring { initializer, .. }
                    if ordinary_destructuring(statement, *initializer) =>
                {
                    *initializer
                }
                Statement::For { source, .. }
                    if closed_control.is_some_and(|(control, source_operand, _)| {
                        control == statement && source_operand == *source
                    }) =>
                {
                    *source
                }
                _ => return Ok(None),
            };
            if closed_control.is_none_or(|(_, _, last_reads)| {
                last_reads
                    .iter()
                    .any(|&last_read| should_record_after_statement(Some(last_read), statement))
            }) {
                after.insert(statement.index(), future.clone());
            }
            let expression = match closed_control {
                Some((choice, condition, _)) if choice == statement => condition,
                _ => expression,
            };
            let Some(uses) = expression_uses(
                parsed,
                expression,
                &mut root,
                &copyable_elvis,
                &independent_lambda,
            )?
            else {
                return Ok(None);
            };
            future.extend(uses);
        }
        Ok(Some(Self { after }))
    }

    /// 声明了 `borrow var` 的作用域：循环等控制流语句整体算作一次使用（SPEC-1381）。
    ///
    /// 语句内出现的每个名称都计入，不区分是否可达，所以只会推迟结束点。借用局部不能被闭包捕获，
    /// 但闭包环境可能另有来源关系，出现 lambda 时整个作用域保守持有到退出。
    fn build_cursor_scope(
        parsed: &ParsedFile,
        elements: &[StatementId],
        mut root: impl FnMut(ExpressionId) -> Result<Option<S>, OwnershipCheckingError>,
    ) -> Result<Option<Self>, OwnershipCheckingError> {
        let ast = parsed.ast();
        let mut spans = Vec::with_capacity(elements.len());
        for &statement in elements {
            spans.push(ast.statements().get(statement)?.span());
        }
        let mut uses = vec![BTreeSet::new(); elements.len()];
        for (expression, node) in ast.expressions().iter() {
            // 块元素按源码顺序排列且互不重叠。
            let index = spans.partition_point(|span| span.end() < node.span().end());
            if spans
                .get(index)
                .is_none_or(|span| node.span().start() < span.start())
            {
                continue;
            }
            match node.payload() {
                Expression::Name => uses[index].extend(root(expression)?),
                Expression::Lambda { .. } | Expression::Error => return Ok(None),
                _ => {}
            }
        }
        let mut after = BTreeMap::new();
        let mut future = BTreeSet::new();
        for (statement, uses) in elements.iter().zip(uses).rev() {
            after.insert(statement.index(), future.clone());
            future.extend(uses);
        }
        Ok(Some(Self { after }))
    }

    pub(crate) fn after(&self, statement: StatementId) -> Option<&BTreeSet<S>> {
        self.after.get(&statement.index())
    }
}

/// A future child keeps every active parent alive; inherited bindings stay scoped.
pub(crate) fn dead_bindings<S: Copy + Ord>(
    active: &BTreeSet<S>,
    inherited: &BTreeSet<S>,
    future: &BTreeSet<S>,
    parent: impl FnMut(S) -> Option<S>,
) -> BTreeSet<S> {
    compute_dead_bindings(active, inherited, future, parent)
}

fn expression_uses<S: Copy + Ord>(
    parsed: &ParsedFile,
    expression: ExpressionId,
    root: &mut impl FnMut(ExpressionId) -> Result<Option<S>, OwnershipCheckingError>,
    copyable_elvis: &impl Fn(ExpressionId, ExpressionId, ExpressionId) -> bool,
    independent_lambda: &impl Fn(ExpressionId) -> bool,
) -> Result<Option<BTreeSet<S>>, OwnershipCheckingError> {
    let mut uses = BTreeSet::new();
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        match parsed.ast().expressions().get(expression)?.payload() {
            Expression::Name => {
                if let Some(symbol) = root(expression)? {
                    uses.insert(symbol);
                }
            }
            Expression::Literal(_) | Expression::This | Expression::SuperMember { .. } => {}
            Expression::Group { expression } | Expression::TypeTest { expression, .. } => {
                pending.push(*expression)
            }
            Expression::Prefix { operand, .. } | Expression::NonNullAssert { operand, .. } => {
                pending.push(*operand);
            }
            Expression::String { parts } => {
                for part in parts {
                    match part {
                        StringPart::Interpolation { expression, .. } => pending.push(*expression),
                        StringPart::Text(_) => {}
                        StringPart::Error(_) => return Ok(None),
                    }
                }
            }
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } if is_supported_straight_line_binary_op(*operator) => {
                pending.extend([*left, *right]);
            }
            Expression::Binary {
                left,
                operator: BinaryOperator::Elvis,
                right,
                ..
            } if copyable_elvis(expression, *left, *right) => {
                // Conservatively union uses of both arms. The same walker
                // still rejects captures, opaque blocks and control transfers.
                pending.extend([*left, *right]);
            }
            // Typed receiver-free references carry no local capture. A lambda is
            // opaque unless the caller proves its complete capture set independent.
            Expression::CallableReference { receiver: None, .. } => {}
            Expression::Lambda { .. } if independent_lambda(expression) => {}
            Expression::Assignment { target, value, .. } => pending.extend([*target, *value]),
            Expression::Member {
                receiver,
                safe: false,
                ..
            } => pending.push(*receiver),
            Expression::Call {
                callee, arguments, ..
            } => {
                pending.push(*callee);
                pending.extend(arguments.iter().map(|argument| argument.value));
            }
            Expression::Index { receiver, index } => pending.extend([*receiver, *index]),
            // Nested blocks, return/loop edges, conditional evaluation, captures and casts
            // have no independent proof here. Existing scope/return handling remains.
            _ => return Ok(None),
        }
    }
    Ok(Some(uses))
}
