//! `for` 来源的共享借用：具名容器、`inout` 形参、对象字段、容器元素与临时值共用一处。
use super::*;
use crate::ssa::refine::body::Slot;
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::UnitOwnershipPlace,
    type_checking::{UnitAggregateProjectionReceiver, UnitTypeId},
};

/// 覆盖整个循环的来源借用。
pub(super) struct SourceLoan {
    pub(super) loan: Slot,
    /// 具名来源的所有者或原借用，Map 循环的各基本块须保留它。
    pub(super) seed: Slot,
    /// 来源借自判空视图时的那个视图。
    pub(super) view: Option<Slot>,
}

impl Builder<'_, '_> {
    /// 来源表达式只求值一次；求值提前离开时返回 `None`。字段或元素的父借用登记在
    /// `iteration_parents`，由 [`Self::end_iteration_source`] 在每个出口归还。
    pub(super) fn iteration_source_loan(
        &mut self,
        statement: UnitStatementId,
        source: ExpressionId,
        container_ty: UnitTypeId,
        (access, target): (UnitIterationSourceAccess, Option<&UnitLoanTarget>),
        span: Span,
    ) -> Result<Option<SourceLoan>, LoweringError> {
        let container = self.ssa_type(container_ty, span)?;
        if access != UnitIterationSourceAccess::Temporary {
            let projected = if self.inputs.is_field_projection(source) {
                Some(self.borrowed_string_field_loan(source, container_ty, span)?)
            } else if self.is_element_target(source) {
                Some(self.borrowed_container_element_loan(source, container_ty, span)?)
            } else {
                None
            };
            if let Some(projected) = projected {
                let (loan, mut created, _) =
                    projected.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                if created.pop() != Some(loan) {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                let seed = created.first().copied().unwrap_or(loan);
                self.iteration_parents.insert(statement, created);
                let view = self.iteration_root_view(source)?;
                return Ok(Some(SourceLoan { loan, seed, view }));
            }
        }
        // 判空后的来源以视图为准；调用方的借用指向整个可空包装。
        let view = if access == UnitIterationSourceAccess::Temporary {
            None
        } else {
            self.narrowed_view(source)?
        };
        let (seed, reborrowed) = match access {
            UnitIterationSourceAccess::Shared | UnitIterationSourceAccess::Exclusive => {
                let caller = match view {
                    Some(view) => view,
                    None => {
                        let symbol = self.named_container_symbol(source, span)?;
                        *self
                            .borrowed
                            .get(&symbol)
                            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
                    }
                };
                (caller, Some(caller))
            }
            UnitIterationSourceAccess::Owned => {
                let symbol = self.named_container_symbol(source, span)?;
                let owner = *self
                    .bindings
                    .get(&symbol)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                (owner, view)
            }
            UnitIterationSourceAccess::Temporary => {
                let Some(owner) = self.temporary_iteration_owner(source, target, span)? else {
                    return Ok(None);
                };
                (owner, None)
            }
        };
        let operation = if let Some(source) = reborrowed {
            ROp::SharedReborrow { source }
        } else {
            let place = self.value(
                ROp::RootPlace { owner: seed },
                EntityType::Place(container),
                span,
            )?;
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            }
        };
        let loan = self.value(
            operation,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: container,
            },
            span,
        )?;
        Ok(Some(SourceLoan { loan, seed, view }))
    }

    /// 字段链或下标链的根若已判空收窄，来源就借自它的视图。
    fn iteration_root_view(&mut self, source: ExpressionId) -> Result<Option<Slot>, LoweringError> {
        match self.iteration_root(source)? {
            Some(root) => self.narrowed_view(root),
            None => Ok(None),
        }
    }

    /// 来源表达式的字段链或下标链之根；根不是具名位置时没有。
    fn iteration_root(&self, source: ExpressionId) -> Result<Option<ExpressionId>, LoweringError> {
        let mut root = self.ungrouped_expr(source)?;
        loop {
            root = match self.node(root)?.0 {
                Expression::Member { receiver, .. } | Expression::Index { receiver, .. } => {
                    self.ungrouped_expr(receiver)?
                }
                Expression::Name | Expression::This => return Ok(Some(root)),
                _ => return Ok(None),
            };
        }
    }

    /// 外围循环 `statement` 的来源写在哪个名字上。Map 计划里的位置已归一到别名所借的对象，
    /// 这里按源码取别名自身。
    pub(in crate::ssa::refine::build) fn iteration_source_symbol(
        &self,
        statement: UnitStatementId,
    ) -> Result<Option<UnitSymbolId>, LoweringError> {
        let source = match self.inputs.owned.map_iteration(statement) {
            Some(plan) => plan.descriptor().source(),
            None => match self.inputs.ordinary_iteration(statement) {
                Some(plan) => plan.descriptor().source(),
                None => return Ok(None),
            },
        };
        let Some(root) = self.iteration_root(source.expression())? else {
            return Ok(None);
        };
        Ok(self.reference(self.node(root)?.1).ok())
    }

    /// 外围各循环的来源位置，以及仍存活的 `borrow val` 借着的位置。两者都要求写入只独占
    /// 兄弟字段（Guide 10：同一 root 下首个不同字段不重叠）。
    fn iterated_places(&self) -> impl Iterator<Item = &UnitOwnershipPlace> {
        let owned = self.inputs.owned;
        let loops =
            self.loops
                .iter()
                .filter_map(move |frame| match owned.map_iteration(frame.statement) {
                    Some(plan) => plan.source(),
                    None => self.inputs.ordinary_iteration(frame.statement)?.source(),
                });
        let bindings = owned.borrow_results().bindings().iter();
        let lent = bindings
            .filter(|fact| self.borrowed.contains_key(&fact.binding()))
            .map(|fact| fact.origin());
        loops.chain(lent).filter_map(|source| match source {
            UnitLoanTarget::Place(place) => Some(place),
            _ => None,
        })
    }

    /// 是否有外围循环或 `borrow val` 正借着 `symbol` 的某个字段。
    pub(in crate::ssa::refine::build) fn iterates_field_of(&self, symbol: UnitSymbolId) -> bool {
        self.iterated_places()
            .any(|place| place.root() == symbol && !place.fields().is_empty())
    }

    pub(in crate::ssa::refine::build) fn iterates_root(
        &self,
        expression: ExpressionId,
    ) -> Result<bool, LoweringError> {
        let span = self.node(self.ungrouped_expr(expression)?)?.1;
        Ok(self
            .reference(span)
            .is_ok_and(|symbol| self.iterates_field_of(symbol)))
    }

    /// 是否有外围循环或 `borrow val` 的来源位于字段链 `chain` 之内。`this` 的字段以自身为位置的根。
    pub(in crate::ssa::refine::build) fn iterates_inside(
        &self,
        chain: ExpressionId,
    ) -> Result<bool, LoweringError> {
        let mut path = Vec::new();
        let mut current = self.ungrouped_expr(chain)?;
        while let Some(field) = self.inputs.typed.aggregate_projection(self.unit(current)) {
            path.push(field.field());
            match field.receiver() {
                UnitAggregateProjectionReceiver::Expression(owner) => {
                    current = self.ungrouped_expr(owner.expression())?;
                }
                UnitAggregateProjectionReceiver::This(_) => break,
            }
        }
        let (payload, span) = self.node(current)?;
        if matches!(payload, Expression::Name | Expression::This)
            && let Ok(symbol) = self.reference(span)
            && path.last() != Some(&symbol)
        {
            path.push(symbol);
        }
        path.reverse();
        Ok(self.iterated_places().any(|place| {
            let mut steps = std::iter::once(place.root()).chain(place.fields().iter().copied());
            path.iter().all(|&step| steps.next() == Some(step))
                && (steps.next().is_some() || place.as_field_path().is_none())
        }))
    }

    /// 先归还来源，再按建立的相反次序归还它的父借用。
    pub(super) fn end_iteration_source(
        &mut self,
        statement: UnitStatementId,
        loan: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        let parents = self.iteration_parents.get(&statement).cloned();
        for loan in std::iter::once(loan).chain(parents.into_iter().flatten().rev()) {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        Ok(())
    }
}
