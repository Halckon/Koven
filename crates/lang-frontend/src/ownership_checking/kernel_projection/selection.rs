//! 二选一的共享捕获（SPEC-1080）。先沿每条路径保留实际交出的环境，直到最后的同步消费
//! 或被拒绝的返回。两条路径在结束后才合流，避免把有条件的两个借用当成同时持有。
mod callback;
mod origin;
#[cfg(test)]
mod tests;

use super::{Builder, source::bytes};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitDeclaration, UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{BuiltinType, UnitStatementId, UnitTypeKind},
};
use lang_frontend_kernel::input::{BorrowId, BorrowKind, Edge, Op, Span};

const UNPROVEN: &str = "general: unproven selected closure path";

#[derive(Clone, Copy)]
pub(super) struct Selection {
    statement: StatementId,
    condition: ExpressionId,
    pub(super) leaves: [ExpressionId; 2],
    holders: [UnitSymbolId; 2],
    selected: UnitSymbolId,
    pub(super) escape: Option<(Span, Span)>,
    pub(super) conflict: Option<origin::Site>,
    unproven_formation: [Option<Span>; 2],
}

enum Consumer {
    Return(ExpressionId),
    Borrow {
        argument: Span,
        sites: Vec<callback::Site>,
    },
}

impl Builder<'_> {
    /// 只预留顶层不可变局部的两次直接引用。未涉及跟踪捕获时仍用普通投影。
    pub(super) fn find_selection(
        &self,
        elements: &[StatementId],
        owner: &UnitDeclaration,
    ) -> Result<Option<Selection>, String> {
        for &statement in elements {
            let Statement::LocalVariable { declaration } =
                *self.src.statement(statement)?.payload()
            else {
                continue;
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: NameMarker::Present(name),
                initializer,
                ..
            } = self.src.item(declaration)?
            else {
                continue;
            };
            let Expression::If {
                condition,
                then_branch,
                else_branch: Some(other),
                ..
            } = *self.src.expression(*initializer)?.payload()
            else {
                continue;
            };
            let typed = self.src.typed;
            let Some(ty) = typed.expression_type(self.src.id(*initializer)) else {
                continue;
            };
            let Some(UnitTypeKind::Function {
                move_only: false,
                parameters,
                return_type,
            }) = typed.types().get(ty)
            else {
                continue;
            };
            if !parameters.is_empty()
                || *return_type != self.src.builtin(BuiltinType::Unit)?
                || self.symbol_of(condition)?.is_none()
                || self.condition_outcomes(Some(condition)) != (true, true)
            {
                continue;
            }
            let (
                Statement::Expression { expression: left },
                Statement::Expression { expression: right },
            ) = (
                self.src.statement(then_branch)?.payload(),
                self.src.statement(other)?.payload(),
            )
            else {
                continue;
            };
            let (left, right) = (*left, *right);
            let (Some(a), Some(b)) = (self.symbol_of(left)?, self.symbol_of(right)?) else {
                continue;
            };
            let selected = self.src.symbol_at(*name, SymbolKind::Variable)?;
            if a != b
                && [a, b, selected]
                    .iter()
                    .all(|&s| typed.symbol_type(s) == Some(ty))
            {
                // 不同 SourceMap 会复用局部下标。签名、声明和选臂必须指向同一份源码。
                let signature = typed
                    .signatures()
                    .declaration(owner.id())
                    .and_then(|s| s.callable())
                    .ok_or(UNPROVEN)?;
                if !typed.signatures().is_compatible_with_names(self.src.names)
                    || signature.name_span() != owner.name_span()
                    || owner.name_span().source_id() != self.src.ast.source_id()
                {
                    return Err(UNPROVEN.into());
                }
                return Ok(Some(Selection {
                    statement,
                    condition,
                    leaves: [left, right],
                    holders: [a, b],
                    selected,
                    escape: None,
                    conflict: None,
                    unproven_formation: [None; 2],
                }));
            }
        }
        Ok(None)
    }

    pub(super) fn active_selection(&self, statement: StatementId) -> Option<Selection> {
        self.selection.filter(|choice| {
            choice.statement == statement
                && choice.holders.iter().any(|holder| {
                    self.loan_of(holder)
                        .is_some_and(|id| self.loans[id].closure.is_some())
                })
        })
    }

    fn only_use(&self, symbol: UnitSymbolId) -> Result<Span, String> {
        let mut uses = self.src.names.references().iter().filter(|r| {
            r.source_unit() == self.src.unit && r.target() == &UnitReferenceTarget::Symbol(symbol)
        });
        let first = uses.next().ok_or(UNPROVEN)?;
        if uses.next().is_some() {
            return Err(UNPROVEN.into());
        }
        Ok(bytes(first.span()))
    }

    /// 两组同型捕获互换 holder 后仍可能各自完整。按真正的 val 声明核对形成位置和 lambda。
    fn selected_declaration(
        &self,
        holder: UnitSymbolId,
        done: &[StatementId],
    ) -> Result<(usize, ExpressionId), String> {
        for &id in done.iter().rev() {
            let statement = self.src.statement(id)?;
            if let Statement::LocalVariable { declaration } = *statement.payload()
                && let Item::Variable {
                    kind: VariableKind::Val,
                    name: NameMarker::Present(name),
                    initializer,
                    ..
                } = self.src.item(declaration)?
                && self.src.symbol_at(*name, SymbolKind::Variable)? == holder
            {
                return Ok((statement.span().start(), self.ungroup(*initializer)?));
            }
        }
        Err(UNPROVEN.into())
    }

    /// 声明时按首次引用次序逐根开启借用。按 holder 取全组，不能把第一笔当作整个环境。
    fn selected_hold(
        &self,
        holder: UnitSymbolId,
        leaf: ExpressionId,
        done: &[StatementId],
    ) -> Result<(Vec<BorrowId>, ExpressionId), String> {
        let ids: Vec<_> = self
            .loans
            .iter()
            .enumerate()
            .filter_map(|(id, loan)| (loan.symbol == Some(holder)).then_some(id))
            .collect();
        let first = *ids.first().ok_or(UNPROVEN)?;
        let hold = self.loans[first].closure.as_ref().ok_or(UNPROVEN)?;
        if ids.len() != hold.roots.len()
            || self.selected_declaration(holder, done)? != (hold.declared, hold.lambda)
            || self.captures_except(hold.lambda, &hold.roots)?
            || self.only_use(holder)? != bytes(self.src.expression(leaf)?.span())
        {
            return Err(UNPROVEN.into());
        }
        for (&id, &root) in ids.iter().zip(&hold.roots) {
            let loan = &self.loans[id];
            let actual = loan.closure.as_ref().ok_or(UNPROVEN)?;
            if !loan.open
                || loan.scope + 1 != self.scopes.len()
                || loan.parent.is_some()
                || loan.field.is_some()
                || loan.deep.is_some()
                || actual.exclusive
                || actual.lambda != hold.lambda
                || actual.declared != hold.declared
                || actual.roots != hold.roots
                || !self.symbols.contains(&(root, loan.root))
            {
                return Err(UNPROVEN.into());
            }
        }
        // 提前退出可能在选择前就结束捕获，沿用普通闭包对这类路径的限制。
        self.check_closure_close(hold, done)?;
        Ok((ids, hold.lambda))
    }

    /// 两臂只展开放在同一块中的直线调用及最终消费者。中间调用仍走普通实参投影。
    fn selection_consumer(
        &self,
        selected: UnitSymbolId,
        rest: &[StatementId],
    ) -> Result<(usize, Consumer, Span), String> {
        let usage = self.only_use(selected)?;
        for (index, &id) in rest.iter().enumerate() {
            let Statement::Expression { expression } = *self.src.statement(id)?.payload() else {
                return Err(UNPROVEN.into());
            };
            let node = self.src.expression(expression)?;
            let at = bytes(node.span());
            if let Expression::Return {
                value: Some(value), ..
            } = *node.payload()
                && self.symbol_of(value)? == Some(selected)
                && self.borrow_return.is_none()
                && index + 1 == rest.len()
            {
                return Ok((index, Consumer::Return(value), at));
            }
            if !matches!(node.payload(), Expression::Call { .. })
                || self.has_jump(expression)?
                || self.has_nothing(expression)?
                || self.has_lambda(expression)?
            {
                return Err(UNPROVEN.into());
            }
            if at.start <= usage.start && usage.end <= at.end {
                let sites = self.callback_sites(expression, selected)?;
                return Ok((
                    index,
                    Consumer::Borrow {
                        argument: usage,
                        sites,
                    },
                    at,
                ));
            }
        }
        Err(UNPROVEN.into())
    }

    /// 普通图可能为已经没有正常出口的 when 保留失配边。只检查必须经过的整条语句，
    /// 不能用某个分支或循环体的提前退出否定外层仍可到达的选择。
    fn selection_prefix_falls_through(&self, statements: &[StatementId]) -> Result<bool, String> {
        let typed = self.src.typed;
        let resumes = |expr| typed.expression_falls_through(self.src.id(expr)) == Some(true);
        for &id in statements {
            let completes = match self.src.statement(id)?.payload() {
                Statement::Expression { expression } => resumes(*expression),
                Statement::LocalVariable { declaration } => matches!(
                    self.src.item(*declaration)?,
                    Item::Variable { initializer, .. } if resumes(*initializer)
                ),
                Statement::LocalDestructuring { initializer, .. } => resumes(*initializer),
                Statement::For { source, .. } => resumes(*source),
                Statement::Loop { .. } | Statement::While { .. } => {
                    typed.loop_falls_through(UnitStatementId::new(self.src.unit, id)) == Some(true)
                }
                Statement::Block { elements } => self.selection_prefix_falls_through(elements)?,
                _ => false,
            };
            if !completes {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn project_selection(
        &mut self,
        mut choice: Selection,
        elements: &[StatementId],
        index: usize,
    ) -> Result<usize, String> {
        // 捕获根的访问与提前退出可以分属两条语句。不可达的选臂不能延长持有。
        if !super::reachable_blocks(&self.blocks)[self.current]
            || !self.selection_prefix_falls_through(&elements[..index])?
        {
            return Err(UNPROVEN.into());
        }
        let (done, rest) = elements.split_at(index + 1);
        let [a, b] = choice.holders;
        let [left, right] = choice.leaves;
        let (first, x) = self.selected_hold(a, left, done)?;
        let (second, y) = self.selected_hold(b, right, done)?;
        // 通用闭包把内层捕获并入外层。多根选择只核对两个直接环境，无法据此推导嵌套转交。
        if first.len() > 1 || second.len() > 1 {
            for lambda in [x, y] {
                let outer = self.src.expression(lambda)?.span();
                if self.src.ast.expressions().iter().any(|(_, node)| {
                    matches!(node.payload(), Expression::Lambda { .. })
                        && outer.start() < node.span().start()
                        && node.span().end() < outer.end()
                }) {
                    return Err(UNPROVEN.into());
                }
            }
        }
        let (count, consumer, end) = self.selection_consumer(choice.selected, rest)?;
        // 合流时假臂独有的借用排在真臂保留的借用之后。若同根还有稍后形成的持有，
        // 非共享访问需另证两条路径上的同一冲突，不能仅按来源的字节位置排序。
        let reordered: Vec<_> = second
            .iter()
            .filter_map(|&id| {
                let root = self.loans[id].root;
                self.loans[id + 1..]
                    .iter()
                    .any(|loan| loan.open && loan.root == root)
                    .then_some(root)
            })
            .collect();
        // 回调含中止路径时，不能为该路径推导下一次调用和正常归还。
        if let Consumer::Borrow { sites, .. } = &consumer
            && !sites.is_empty()
            && (self.has_nothing(x)?
                || self.has_nothing(y)?
                || self.has_nonreturning_loop(self.src.expression(x)?.span())
                || self.has_nonreturning_loop(self.src.expression(y)?.span()))
        {
            return Err(UNPROVEN.into());
        }
        // 其他闭包在展开段中可能另有最后使用点，未给出逐路径证明前不延长它们的持有。
        if self.loans.iter().any(|loan| {
            loan.open
                && loan.closure.is_some()
                && !loan.symbol.is_some_and(|s| choice.holders.contains(&s))
        }) {
            return Err(UNPROVEN.into());
        }
        if let Consumer::Return(value) = consumer {
            // 直接共享捕获的两个来源按同源表达式身份逆序选取诊断见证，与臂的排列无关。
            let origin = self.src.id(x).max(self.src.id(y));
            choice.escape = Some((
                bytes(self.src.expression(value)?.span()),
                bytes(self.src.expression(origin.expression())?.span()),
            ));
        }
        self.read_expr(choice.condition)?;
        let class = self.move_only(choice.selected)?.ok_or(UNPROVEN)?;
        let selected = self.local(choice.selected, class, false, true);
        self.borrowed_closures.push(choice.selected);
        let (yes, no, join) = (self.block(), self.block(), self.block());
        let split = self.current;
        self.finish(Edge::Branch(yes, no));
        for (entry, leaf, kept, skipped) in
            [(yes, left, &first, &second), (no, right, &second, &first)]
        {
            self.current = entry;
            let at = bytes(self.src.expression(leaf)?.span());
            for &id in skipped.iter().rev() {
                self.push(Op::BorrowClose(id), at);
            }
            self.use_captures(kept, at);
            self.push(Op::StorageLive(selected), at);
            self.push(Op::Init(selected), at);
            let mut conflict = None;
            for &id in &rest[..count] {
                let start = self.blocks[entry].statements.len();
                let before = (self.current, self.locals.len());
                self.statement(id)?;
                if before != (self.current, self.locals.len()) {
                    return Err(UNPROVEN.into());
                }
                let steps = &self.blocks[entry].statements[start..];
                if !reordered.is_empty()
                    && steps
                        .iter()
                        .any(|step| self.exceeds_shared_use(&step.op, &reordered))
                {
                    if split != 0 {
                        return Err(UNPROVEN.into());
                    }
                    let site =
                        self.selected_conflict_site(id, steps, &reordered, [&first, &second])?;
                    conflict.get_or_insert(site);
                }
            }
            if entry == yes {
                choice.conflict = conflict;
            } else if choice.conflict != conflict {
                return Err(UNPROVEN.into());
            }
            match &consumer {
                Consumer::Return(value) => {
                    self.use_captures(kept, bytes(self.src.expression(*value)?.span()));
                    self.escape(*value, false)?;
                }
                Consumer::Borrow { argument, sites } => {
                    let actual = super::escape::whole(selected, *argument);
                    let call = self.open_reserved(actual, BorrowKind::Shared, None)?;
                    self.callback_paths(sites, call, kept);
                    self.push(Op::BorrowClose(call), end);
                    self.loans[call].open = false;
                }
            }
            for &id in kept.iter().rev() {
                self.push(Op::BorrowClose(id), end);
            }
            self.push(Op::StorageDead(selected), end);
            self.finish(Edge::Goto(join));
        }
        // 借用结果调用可能使整个环境形成失败。重排需要两臂均可信；普通选择只在
        // 最终首错实际引用该环境的捕获时退出，保留其他来源与更早的体内错误。
        let bound = self.bound_borrow_calls.as_deref().unwrap_or_default();
        for (arm, lambda) in [x, y].into_iter().enumerate() {
            if self.has_unproven_borrow_call(lambda, bound)? {
                if choice.conflict.is_some() {
                    return Err(UNPROVEN.into());
                }
                choice.unproven_formation[arm] = Some(bytes(self.src.expression(lambda)?.span()));
            }
        }
        for id in first.into_iter().chain(second) {
            self.loans[id].open = false;
        }
        self.selection = Some(choice);
        self.current = join;
        Ok(count + 1)
    }

    fn use_captures(&mut self, captures: &[BorrowId], span: Span) {
        for &id in captures {
            self.push(Op::BorrowUse(id), span);
        }
    }
}
