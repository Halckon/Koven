//! 二选一的共享捕获（SPEC-1080）。先沿每条路径保留实际交出的环境，直到最后的同步消费
//! 或被拒绝的返回。两条路径在结束后才合流，避免把有条件的两个借用当成同时持有。
mod callback;
#[cfg(test)]
mod tests;

use super::{Builder, source::bytes};
use crate::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitDeclaration, UnitReferenceTarget, UnitSymbolId},
    parser::{Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{BuiltinType, UnitTypeKind},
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

    /// 按符号取实际声明时开启的捕获，拒绝别名、多根、已关闭和独占的环境。
    fn selected_hold(
        &self,
        holder: UnitSymbolId,
        leaf: ExpressionId,
        done: &[StatementId],
    ) -> Result<(BorrowId, ExpressionId), String> {
        let id = self.loan_of(&holder).ok_or(UNPROVEN)?;
        let loan = &self.loans[id];
        let hold = loan.closure.as_ref().ok_or(UNPROVEN)?;
        if !loan.open
            || hold.exclusive
            || hold.roots.len() != 1
            || self.captures_except(hold.lambda, &hold.roots)?
            || self.only_use(holder)? != bytes(self.src.expression(leaf)?.span())
        {
            return Err(UNPROVEN.into());
        }
        // 提前退出可能在选择前就结束捕获，沿用普通闭包对这类路径的限制。
        self.check_closure_close(hold, done)?;
        Ok((id, hold.lambda))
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

    pub(super) fn project_selection(
        &mut self,
        mut choice: Selection,
        elements: &[StatementId],
        index: usize,
    ) -> Result<usize, String> {
        // 捕获根的访问与提前退出可以分属两条语句。不可达的选臂不能延长持有。
        if !super::reachable_blocks(&self.blocks)[self.current] {
            return Err(UNPROVEN.into());
        }
        let (done, rest) = elements.split_at(index + 1);
        let [a, b] = choice.holders;
        let [left, right] = choice.leaves;
        let (first, x) = self.selected_hold(a, left, done)?;
        let (second, y) = self.selected_hold(b, right, done)?;
        let (count, consumer, end) = self.selection_consumer(choice.selected, rest)?;
        // 合流时假臂独有的借用排在真臂保留的借用之后。若同根还有稍后形成的持有，
        // 逐路径得到的最早源码位置不能证明合流冲突来源。仅限制两者存续期间的非共享访问。
        let alternate = self.loans[second].root;
        let reordered = self.loans[second + 1..]
            .iter()
            .any(|loan| loan.open && loan.root == alternate);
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
        if self
            .loans
            .iter()
            .enumerate()
            .any(|(id, loan)| loan.open && loan.closure.is_some() && id != first && id != second)
        {
            return Err(UNPROVEN.into());
        }
        if let Consumer::Return(value) = consumer {
            // 直接共享捕获的两个来源按同源表达式身份逆序选取诊断见证，与臂的排列无关。
            let origin = self.src.id(x).max(self.src.id(y));
            choice.escape = Some((
                bytes(self.src.expression(value)?.span()),
                bytes(self.src.expression(origin.expression())?.span()),
            ));
            self.selection = Some(choice);
        }
        self.read_expr(choice.condition)?;
        let class = self.move_only(choice.selected)?.ok_or(UNPROVEN)?;
        let selected = self.local(choice.selected, class, false, true);
        self.borrowed_closures.push(choice.selected);
        let (yes, no, join) = (self.block(), self.block(), self.block());
        self.finish(Edge::Branch(yes, no));
        for (entry, leaf, kept, skipped) in [(yes, left, first, second), (no, right, second, first)]
        {
            self.current = entry;
            let at = bytes(self.src.expression(leaf)?.span());
            self.push(Op::BorrowClose(skipped), at);
            self.push(Op::BorrowUse(kept), at);
            self.push(Op::StorageLive(selected), at);
            self.push(Op::Init(selected), at);
            let start = self.blocks[entry].statements.len();
            for &id in &rest[..count] {
                let before = (self.current, self.locals.len());
                self.statement(id)?;
                if before != (self.current, self.locals.len()) {
                    return Err(UNPROVEN.into());
                }
            }
            if reordered
                && self.blocks[entry].statements[start..]
                    .iter()
                    .any(|step| self.exceeds_shared_use(&step.op, &[alternate]))
            {
                return Err(UNPROVEN.into());
            }
            match &consumer {
                Consumer::Return(value) => {
                    self.push(
                        Op::BorrowUse(kept),
                        bytes(self.src.expression(*value)?.span()),
                    );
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
            self.push(Op::BorrowClose(kept), end);
            self.push(Op::StorageDead(selected), end);
            self.finish(Edge::Goto(join));
        }
        self.loans[first].open = false;
        self.loans[second].open = false;
        self.current = join;
        Ok(count + 1)
    }
}
