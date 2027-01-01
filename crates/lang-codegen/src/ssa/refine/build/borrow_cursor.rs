//! 只读 `borrow var` 游标的 lowering（SPEC-1381）。
//!
//! 游标是一个可多次定义的共享 loan 槽，加上一个覆盖整个存活期的根 loan。每次声明或换绑先从来源投影，
//! 再归根到该根 loan，然后由子到父结束旧链，所以循环不会形成无界的父链。由游标直接取得的借用局部
//! 同样归根，否则换绑会先结束它的父级。不能归根的来源返回结构化的未支持诊断。
use std::collections::BTreeMap;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::BorrowRebindFact,
    parser::{Expression, Statement},
    source::Span,
    type_checking::{UnitAggregateProjectionReceiver, UnitExpressionId},
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, Slot},
};

/// 来源投影链的起点。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin {
    Receiver,
    Symbol(UnitSymbolId),
}

/// 一个借用局部所属的根 loan。
#[derive(Clone, Copy, Debug)]
struct Root {
    loan: Slot,
    origin: Origin,
    /// 是否为游标或由游标归根得到的别名；从它取得的借用局部都要归根。
    rebased: bool,
}

#[derive(Default)]
pub(super) struct CursorRoots {
    roots: BTreeMap<UnitSymbolId, Root>,
    /// 未归根的借用局部及其来源局部；来源游标不能在它们之前换绑。
    parents: BTreeMap<UnitSymbolId, UnitSymbolId>,
}

impl Builder<'_, '_> {
    /// 声明游标；`borrow val` 返回 `None`，由原有路径处理。
    pub(super) fn cursor_declaration(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        if !self.inputs.is_cursor(symbol) {
            return Ok(None);
        }
        let unsupported = || error(LoweringErrorKind::UnsupportedNode, span);
        let (origin, name) = self.cursor_origin(initializer)?.ok_or_else(unsupported)?;
        let (root, owned) = match self.shared_root(origin) {
            Some(root) => (root, None),
            None => {
                let loan = match self.base_loan(origin) {
                    // 独占的参数或 receiver 先再借出共享 loan，存活期间冻结整个根。
                    Some(base) => self.value(
                        ROp::SharedReborrow { source: base },
                        self.shared_type(base, span)?,
                        span,
                    )?,
                    None => {
                        let Some(owner) = self.required(name)? else {
                            return Ok(Some(Lowered::Diverged));
                        };
                        let EntityType::Value(target) = self.body.slots[owner.0] else {
                            return Err(error(LoweringErrorKind::InvalidModel, span));
                        };
                        let place =
                            self.value(ROp::RootPlace { owner }, EntityType::Place(target), span)?;
                        let kind = LoanKind::Shared;
                        self.value(
                            ROp::BorrowBegin { place, kind },
                            EntityType::Loan { kind, target },
                            span,
                        )?
                    }
                };
                let root = Root {
                    loan,
                    origin,
                    rebased: true,
                };
                (root, Some(loan))
            }
        };
        let declared = self.inputs.typed.symbol_type(symbol);
        let source = self.rooted_source(initializer, origin, root, declared, span)?;
        let cursor = self.value(
            ROp::SharedLoanRebase {
                root: root.loan,
                source: source.0,
            },
            self.body.slots[source.0.0],
            span,
        )?;
        self.end_source(source, span)?;
        self.borrowed.insert(symbol, cursor);
        self.result_source_loans
            .insert(symbol, owned.into_iter().collect());
        self.cursors.roots.insert(
            symbol,
            Root {
                rebased: true,
                ..root
            },
        );
        Ok(Some(Lowered::Unit))
    }

    /// A static BorrowCall forms its child from a fresh stable local root.
    /// Neither the call operand nor result may retire the stable root.
    pub(super) fn cursor_call_declaration(
        &mut self,
        fact: &crate::ssa::refine::drop_index::BindingFact,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let unsupported = || error(LoweringErrorKind::UnsupportedNode, span);
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let (symbol, source) = self
            .inputs
            .cursor_projection_initializer(fact)
            .ok_or_else(unsupported)?;
        let binding = fact.binding();
        let origin = Origin::Symbol(symbol);
        if self.shared_root(origin).is_some()
            || self.base_loan(origin).is_some()
            || self.active_view(symbol).is_some()
            || !self.borrowed.is_empty()
            || !self.loops.is_empty()
            || self.cursors.roots.contains_key(&binding)
            || !self.pending_call_loans.is_empty()
        {
            return Err(unsupported());
        }
        let arg = source.argument().expression();
        let Some(owner) = self.required(arg)? else {
            return Ok(Lowered::Diverged);
        };
        let EntityType::Value(target) = self.body.slots[owner.0] else {
            return Err(invalid());
        };
        let arg_span = self.span(arg);
        let place = self.value(
            ROp::RootPlace { owner },
            EntityType::Place(target),
            arg_span,
        )?;
        let ty = EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        };
        let root = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            ty,
            arg_span,
        )?;
        let operand = self.value(ROp::SharedReborrow { source: root }, ty, arg_span)?;
        if self.borrowed.insert(symbol, operand).is_some() {
            return Err(invalid());
        }
        let result = self.lower_result_call(
            source.call().expression(),
            source,
            span,
            Some(crate::ssa::borrow_result_support::ordinary_local::Policy::Scoped),
            None,
            None,
        );
        if self.borrowed.remove(&symbol) != Some(operand) {
            return Err(invalid());
        }
        let (result, created) = result?.ok_or_else(invalid)?;
        let declared = self.inputs.typed.symbol_type(binding).ok_or_else(invalid)?;
        let result_ty = EntityType::Loan {
            kind: LoanKind::Shared,
            target: self.ssa_type(self.c(declared), span)?,
        };
        if !created.is_empty()
            || !self.pending_call_loans.is_empty()
            || self.body.slots[result.0] != result_ty
            || [root, operand].contains(&result)
        {
            return Err(invalid());
        }
        let cursor = self.value(
            ROp::SharedLoanRebase {
                root,
                source: result,
            },
            result_ty,
            span,
        )?;
        self.end_source((result, vec![operand]), span)?;
        self.borrowed.insert(binding, cursor);
        self.result_source_loans.insert(binding, vec![root]);
        self.cursors.roots.insert(
            binding,
            Root {
                loan: root,
                origin,
                rebased: true,
            },
        );
        Ok(Lowered::Unit)
    }

    /// 普通赋值若为游标换绑则在此完成。
    pub(super) fn cursor_rebind(
        &mut self,
        assignment: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let Some(fact) = self.inputs.cursor_rebind(self.unit(assignment)) else {
            return Ok(None);
        };
        let unsupported = || error(LoweringErrorKind::UnsupportedNode, span);
        let (cursor, value) = (fact.binding(), fact.value().expression());
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let old = *self.borrowed.get(&cursor).ok_or_else(missing)?;
        let root = *self.cursors.roots.get(&cursor).ok_or_else(missing)?;
        if !self.pending_call_loans.is_empty() || self.cursor_has_dependents(cursor, span)? {
            return Err(unsupported());
        }
        let source = if fact.source_loan().is_some() {
            let actual = self
                .inputs
                .cursor_projection_call(fact)
                .ok_or_else(unsupported)?;
            // The cursor and its narrowed view stay active throughout the
            // actual BorrowCall. Only this checked operand skips the ordinary
            // binding-wide restriction, not arbitrary borrowed-result calls.
            let result = self
                .lower_result_call(
                    value,
                    actual,
                    span,
                    Some(crate::ssa::borrow_result_support::ordinary_local::Policy::Scoped),
                    None,
                    None,
                )?
                .ok_or_else(missing)?;
            if self.borrowed.get(&cursor) != Some(&old)
                || !self.pending_call_loans.is_empty()
                || self.body.slots[result.0.0] != self.body.slots[old.0]
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            result
        } else {
            let (origin, _) = self.cursor_origin(value)?.ok_or_else(unsupported)?;
            let reaches = match self.shared_root(origin) {
                Some(source) => source.loan.0 == root.loan.0,
                None => origin == root.origin,
            };
            if !reaches {
                return Err(unsupported());
            }
            let declared = self.inputs.typed.symbol_type(cursor);
            self.rooted_source(value, origin, root, declared, span)?
        };
        let ty = self.body.slots[old.0];
        let rebase = |source| ROp::SharedLoanRebase {
            root: root.loan,
            source,
        };
        // 新 loan 先归根，旧链与旧游标随后由子到父结束，最后写回同一个槽。
        let next = self.value(rebase(source.0), ty, span)?;
        self.end_source(source, span)?;
        self.end_binding_views(cursor, old, span)?;
        self.push(ROp::BorrowEnd { loan: old }, Vec::new(), span)?;
        self.push(rebase(next), vec![old], span)?;
        self.push(ROp::BorrowEnd { loan: next }, Vec::new(), span)?;
        self.forget_narrowing(cursor);
        Ok(Some(Lowered::Unit))
    }

    /// 登记由稳定 place 取得的 `borrow val`；来自游标时归根并返回需要保留的来源 loan。
    pub(super) fn rebase_cursor_alias(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        (loan, created): (Slot, Vec<Slot>),
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let Some((origin, _)) = self.cursor_origin(initializer)? else {
            return Ok((loan, created));
        };
        let Some(root) = self.shared_root(origin) else {
            // 根由本绑定自己借出时，首个 loan 就是它的根。
            if self.base_loan(origin).is_none() {
                let loan = created.first().copied().unwrap_or(loan);
                let rebased = false;
                self.cursors.roots.insert(
                    symbol,
                    Root {
                        loan,
                        origin,
                        rebased,
                    },
                );
            }
            return Ok((loan, created));
        };
        if !root.rebased {
            self.note_cursor_parent(symbol, origin);
            self.cursors.roots.insert(symbol, root);
            return Ok((loan, created));
        }
        self.cursors.roots.insert(symbol, root);
        let alias = self.value(
            ROp::SharedLoanRebase {
                root: root.loan,
                source: loan,
            },
            self.body.slots[loan.0],
            span,
        )?;
        self.end_source((loan, created), span)?;
        Ok((alias, Vec::new()))
    }

    /// 经借用调用取得的结果不能归根，只登记它依赖的来源局部。
    pub(super) fn note_cursor_result(
        &mut self,
        symbol: UnitSymbolId,
        source: ExpressionId,
    ) -> Result<(), LoweringError> {
        if let Some((origin, _)) = self.cursor_origin(source)? {
            self.note_cursor_parent(symbol, origin);
        }
        Ok(())
    }

    fn note_cursor_parent(&mut self, symbol: UnitSymbolId, origin: Origin) {
        if let Origin::Symbol(parent) = origin {
            self.cursors.parents.insert(symbol, parent);
        }
    }

    /// 仍有借用局部或外层 `for` 直接依赖游标当前的 loan；换绑会先结束它们的父级。
    fn cursor_has_dependents(
        &self,
        cursor: UnitSymbolId,
        span: Span,
    ) -> Result<bool, LoweringError> {
        let depends = |mut symbol: UnitSymbolId| {
            while let Some(&parent) = self.cursors.parents.get(&symbol) {
                if parent == cursor {
                    return true;
                }
                symbol = parent;
            }
            false
        };
        if self.borrowed.keys().any(|&symbol| depends(symbol)) {
            return Ok(true);
        }
        let ast = self.inputs.parsed.ast();
        for frame in &self.loops {
            if frame.seq_for.is_none() && frame.map_for.is_none() {
                continue;
            }
            let Ok(node) = ast.statements().get(frame.statement.statement()) else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            let Statement::For { source, .. } = node.payload() else {
                return Err(error(LoweringErrorKind::MissingFact, span));
            };
            let within = self.span(*source);
            for (_, node) in ast.expressions().iter() {
                let at = node.span();
                if matches!(node.payload(), Expression::Name)
                    && within.source_id() == at.source_id()
                    && within.start() <= at.start()
                    && at.end() <= within.end()
                    && let Ok(symbol) = self.reference(at)
                    && (symbol == cursor || depends(symbol))
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// 从根 loan 投影来源；根不是现成的共享 loan 时，投影期间以根 loan 代替它的存储。
    fn rooted_source(
        &mut self,
        source: ExpressionId,
        origin: Origin,
        root: Root,
        declared: Option<lang_frontend::type_checking::UnitTypeId>,
        span: Span,
    ) -> Result<(Slot, Vec<Slot>), LoweringError> {
        let declared = declared
            .map(|ty| self.ssa_type(self.c(ty), span))
            .transpose()?;
        let replaced = self.shared_root(origin).is_none();
        let lowered = match origin {
            // 判空后的可空借用整体写回可空游标：再借原 loan，不经非空视图。
            Origin::Symbol(symbol)
                if !replaced
                    && self.active_view(symbol).is_some()
                    && matches!(self.node(self.ungrouped_expr(source)?)?.0, Expression::Name)
                    && let Some(&loan) = self.borrowed.get(&symbol)
                    && matches!(self.body.slots[loan.0], EntityType::Loan { target, .. }
                        if Some(target) == declared) =>
            {
                let loan = self.value(
                    ROp::SharedReborrow { source: loan },
                    self.shared_type(loan, span)?,
                    span,
                )?;
                Ok(Some((loan, Vec::new())))
            }
            _ if !replaced => self.lower_result_place(source, span),
            Origin::Receiver => {
                let saved = self.receiver.replace(root.loan);
                let lowered = self.lower_result_place(source, span);
                self.receiver = saved;
                lowered
            }
            Origin::Symbol(symbol) => {
                if self.active_view(symbol).is_some() {
                    // 判空视图从原存储借出，不经过根 loan。
                    return Err(error(LoweringErrorKind::UnsupportedNode, span));
                }
                let saved = self.borrowed.insert(symbol, root.loan);
                let lowered = self.lower_result_place(source, span);
                match saved {
                    Some(loan) => self.borrowed.insert(symbol, loan),
                    None => self.borrowed.remove(&symbol),
                };
                lowered
            }
        };
        let lowered = lowered?.ok_or_else(|| error(LoweringErrorKind::InvalidModel, span))?;
        // 判空视图借出的 `Node` 不能写入 `Node?` 槽。
        if !matches!(self.body.slots[lowered.0.0], EntityType::Loan { kind: LoanKind::Shared, target }
            if Some(target) == declared)
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        Ok(lowered)
    }

    /// 由子到父结束一次投影的 loan；与根相同的 loan 属于根的持有者。
    fn end_source(
        &mut self,
        (loan, created): (Slot, Vec<Slot>),
        span: Span,
    ) -> Result<(), LoweringError> {
        for loan in std::iter::once(loan).chain(created.into_iter().rev()) {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }

    /// 起点当前的 loan；自有局部没有。
    fn base_loan(&self, origin: Origin) -> Option<Slot> {
        let slot = match origin {
            Origin::Receiver => self.receiver,
            Origin::Symbol(symbol) => self.borrowed.get(&symbol).copied(),
        }?;
        matches!(self.body.slots[slot.0], EntityType::Loan { .. }).then_some(slot)
    }

    /// 起点已有的共享根：已登记的借用局部沿用其根，共享参数与 receiver 以自身为根。
    fn shared_root(&self, origin: Origin) -> Option<Root> {
        if let Origin::Symbol(symbol) = origin
            && let Some(&root) = self.cursors.roots.get(&symbol)
        {
            return Some(root);
        }
        let loan = self.base_loan(origin)?;
        matches!(
            self.body.slots[loan.0],
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            }
        )
        .then_some(Root {
            loan,
            origin,
            rebased: false,
        })
    }

    fn shared_type(&self, loan: Slot, span: Span) -> Result<EntityType, LoweringError> {
        match self.body.slots[loan.0] {
            EntityType::Loan { target, .. } => Ok(EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            }),
            _ => Err(error(LoweringErrorKind::InvalidModel, span)),
        }
    }

    /// 沿字段投影找到起点及其表达式；其他形状不支持。
    fn cursor_origin(
        &self,
        source: ExpressionId,
    ) -> Result<Option<(Origin, ExpressionId)>, LoweringError> {
        let mut source = source;
        loop {
            source = self.ungrouped_expr(source)?;
            if let Some(projection) = self.inputs.typed.aggregate_projection(self.unit(source)) {
                match projection.receiver() {
                    UnitAggregateProjectionReceiver::Expression(receiver) => {
                        source = receiver.expression();
                        continue;
                    }
                    UnitAggregateProjectionReceiver::This(_) => {
                        return Ok(Some((Origin::Receiver, source)));
                    }
                }
            }
            let (payload, span) = self.node(source)?;
            let origin = match payload {
                Expression::Name => self.reference(span).ok().map(Origin::Symbol),
                Expression::This => Some(
                    self.reference(span)
                        .map_or(Origin::Receiver, Origin::Symbol),
                ),
                _ => None,
            };
            return Ok(origin.map(|origin| (origin, source)));
        }
    }
}

impl crate::ssa::refine::RefineInputs<'_> {
    /// 该借用局部是否以 `borrow var` 声明。
    pub(in crate::ssa::refine) fn is_cursor(&self, symbol: UnitSymbolId) -> bool {
        let bindings = self.owned.borrow_results().bindings();
        bindings
            .binary_search_by_key(&symbol, |fact| fact.binding())
            .is_ok_and(|row| bindings[row].is_cursor())
    }

    /// 该赋值对应的游标换绑事实。
    pub(in crate::ssa::refine) fn cursor_rebind(
        &self,
        assignment: UnitExpressionId,
    ) -> Option<BorrowRebindFact<UnitExpressionId, UnitSymbolId>> {
        let facts = self.owned.borrow_results().rebinds();
        facts
            .binary_search_by_key(&assignment, |fact| fact.assignment())
            .ok()
            .map(|row| facts[row])
    }
}
