//! `for` 来源的共享借用：具名容器、`inout` 形参、对象字段、容器元素与临时值共用一处。
use super::*;
use crate::ssa::refine::body::Slot;
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::UnitOwnershipPlace,
    type_checking::{UnitAggregateProjectionReceiver, UnitTypeId},
};

/// 下标接收者的字段链，以及它是否位于链末容器的元素之内。
pub(in crate::ssa::refine::build) type IndexReceiverPath = (Vec<UnitSymbolId>, bool);

/// 覆盖整个循环的来源借用。
pub(super) struct SourceLoan {
    pub(super) loan: Slot,
    /// 具名来源的所有者或原借用，Map 循环的各基本块须保留它。
    pub(super) seed: Slot,
    /// 来源借自判空视图时的那个视图。
    pub(super) view: Option<Slot>,
}

struct ExclusiveIterationElementLoan {
    loan: Slot,
    created: Vec<Slot>,
    field_loan: Slot,
    path: Vec<UnitSymbolId>,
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
            if self.is_element_target(source)
                && let Some(ExclusiveIterationElementLoan {
                    loan,
                    mut created,
                    field_loan,
                    path,
                }) = self.exclusive_iteration_element_loan(source, container_ty, span)?
            {
                if created.pop() != Some(loan) {
                    return Err(error(LoweringErrorKind::InvalidModel, span));
                }
                let seed = created.first().copied().unwrap_or(loan);
                self.iteration_parents.insert(statement, created);
                self.iteration_exclusive_fields
                    .insert(statement, (path, field_loan));
                let view = self.iteration_root_view(source)?;
                return Ok(Some(SourceLoan { loan, seed, view }));
            }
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

    /// 登记下标接收者 `h.xs`、`h.g[0]` 的字段链与是否位于元素之内：求值下标期间，
    /// 写入也只能独占兄弟字段。
    pub(in crate::ssa::refine::build) fn note_index_receiver(
        &mut self,
        receiver: ExpressionId,
        created: &[Slot],
    ) -> Result<(), LoweringError> {
        // 元素、Box 与临时值里的字段没有可比较的根；元素所在的容器由它自己的借用登记。
        if let Some(&loan) = created.last()
            && let Some(path) = self.index_receiver_path(receiver)?
        {
            self.index_receiver_paths.insert(loan, path);
        }
        Ok(())
    }

    fn index_receiver_path(
        &self,
        mut receiver: ExpressionId,
    ) -> Result<Option<IndexReceiverPath>, LoweringError> {
        // 首个下标之前的字段属于容器；其后的字段都在元素之内。
        let mut chain = receiver;
        let mut element = false;
        loop {
            receiver = self.ungrouped_expr(receiver)?;
            receiver = match self.node(receiver)?.0 {
                Expression::Index { receiver, .. } => {
                    chain = receiver;
                    element = true;
                    receiver
                }
                Expression::Member { receiver, .. } => receiver,
                _ => break,
            };
        }
        let (fields, rooted) = self.field_chain(chain)?;
        Ok(rooted.then_some((fields, element)))
    }

    fn held_index_paths(&self) -> impl Iterator<Item = &IndexReceiverPath> {
        self.index_receiver_loans
            .iter()
            .filter_map(|loan| self.index_receiver_paths.get(loan))
    }

    /// 是否有外围循环、`borrow val` 或下标接收者正借着 `symbol` 的某个字段。
    pub(in crate::ssa::refine::build) fn iterates_field_of(&self, symbol: UnitSymbolId) -> bool {
        self.iterated_places()
            .any(|place| place.root() == symbol && !place.fields().is_empty())
            || self
                .held_index_paths()
                .any(|(path, _)| path.len() > 1 && path[0] == symbol)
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

    /// 是否有外围循环、`borrow val` 或下标接收者的来源位于字段链 `chain` 之内。
    pub(in crate::ssa::refine::build) fn iterates_inside(
        &self,
        chain: ExpressionId,
    ) -> Result<bool, LoweringError> {
        let (path, _) = self.field_chain(chain)?;
        Ok(self.held_inside(&path)
            || self.iterated_places().any(|place| {
                let mut steps = std::iter::once(place.root()).chain(place.fields().iter().copied());
                path.iter().all(|&step| steps.next() == Some(step))
                    && (steps.next().is_some() || place.as_field_path().is_none())
            }))
    }

    /// 独占容器 `chain` 是否会盖住下标接收者正借着的元素。
    pub(in crate::ssa::refine::build) fn index_held_inside(
        &self,
        chain: ExpressionId,
    ) -> Result<bool, LoweringError> {
        Ok(self.held_inside(&self.field_chain(chain)?.0))
    }

    fn held_inside(&self, path: &[UnitSymbolId]) -> bool {
        self.held_index_paths()
            .any(|(held, element)| held.starts_with(path) && (*element || held.len() > path.len()))
    }

    /// 从根到叶的字段链，以及它是否从具名位置或 `this` 开始。`this` 的字段以自身为位置的根。
    fn field_chain(&self, chain: ExpressionId) -> Result<(Vec<UnitSymbolId>, bool), LoweringError> {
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
        let rooted = matches!(payload, Expression::Name | Expression::This);
        if rooted
            && let Ok(symbol) = self.reference(span)
            && path.last() != Some(&symbol)
        {
            path.push(symbol);
        }
        path.reverse();
        Ok((path, rooted))
    }

    /// 若当前正处于某个对 `expression` 持有独占字段借用的 `for` 循环体内，返回该独占字段借用。
    pub(in crate::ssa::refine::build) fn active_exclusive_iteration_field(
        &self,
        expression: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.iteration_exclusive_fields.is_empty() {
            return Ok(None);
        }
        let (path, rooted) = self.field_chain(expression)?;
        if !rooted {
            return Ok(None);
        }
        Ok(self.loops.iter().rev().find_map(|frame| {
            self.iteration_exclusive_fields
                .get(&frame.statement)
                .filter(|(held, _)| *held == path)
                .map(|(_, loan)| *loan)
        }))
    }

    /// 检查 `loop_span` 之内（不含嵌套 lambda）是否存在对同一字段链 `path` 的容器元素赋值。
    fn loop_assigns_element_of(&self, loop_span: Span, path: &[UnitSymbolId]) -> bool {
        for (_, node) in self.inputs.parsed.ast().expressions().iter() {
            let expr_span = node.span();
            if loop_span.source_id() != expr_span.source_id()
                || expr_span.start() < loop_span.start()
                || expr_span.end() > loop_span.end()
                || self.inside_lambda(expr_span)
            {
                continue;
            }
            let Expression::Assignment { target, .. } = node.payload() else {
                continue;
            };
            let Ok(root_target) = self.ungrouped_expr(*target) else {
                continue;
            };
            let Some(descriptor) = self.inputs.typed.element_place(self.unit(root_target)) else {
                continue;
            };
            let receiver = descriptor.receiver().expression();
            if self.inputs.is_field_projection(receiver)
                && let Ok((target_path, true)) = self.field_chain(receiver)
                && target_path == path
            {
                return true;
            }
        }
        false
    }

    /// 当 `for` 循环遍历字段容器的某个元素且循环体内原地替换该容器的兄弟元素时，
    /// 为该字段容器取得（或沿用外层循环已持有的）独占字段借用，再从中投影出共享元素借用。
    fn exclusive_iteration_element_loan(
        &mut self,
        source: ExpressionId,
        container_ty: UnitTypeId,
        loop_span: Span,
    ) -> Result<Option<ExclusiveIterationElementLoan>, LoweringError> {
        let root = self.ungrouped_expr(source)?;
        let Some(descriptor) = self.inputs.borrowed_element(self.unit(root)) else {
            return Ok(None);
        };
        if descriptor.range || self.c(descriptor.element) != container_ty {
            return Ok(None);
        }
        let receiver = descriptor.receiver.expression();
        let receiver_root = self.ungrouped_expr(receiver)?;
        if !self.inputs.is_field_projection(receiver) || self.is_enum_projection(receiver_root) {
            return Ok(None);
        }
        let (path, rooted) = self.field_chain(receiver)?;
        if !rooted || !self.loop_assigns_element_of(loop_span, &path) {
            return Ok(None);
        }
        let (field_loan, mut created) = if let Some(existing) =
            self.active_exclusive_iteration_field(receiver)?
        {
            (existing, Vec::new())
        } else if self.iterates_inside(receiver)? {
            return Ok(None);
        } else {
            let Some(acquired) = self.exclusive_iteration_field_loans(receiver, loop_span)? else {
                return Ok(None);
            };
            acquired
        };
        let Some(index) = self.lower_index_with_receiver(
            descriptor.index.expression(),
            &created,
            crate::ssa::refine::build::IndexReceiver::Other,
        )?
        else {
            return Ok(None);
        };
        let element = self.ssa_type(container_ty, loop_span)?;
        let arg_span = self.span(source);
        let place = self.value(
            ROp::ContainerElementPlace {
                owner: field_loan,
                index,
            },
            EntityType::Place(element),
            arg_span,
        )?;
        let loan = self.value(
            ROp::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            },
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: element,
            },
            arg_span,
        )?;
        created.push(loan);
        Ok(Some(ExclusiveIterationElementLoan {
            loan,
            created,
            field_loan,
            path,
        }))
    }

    /// 递归为字段链 `receiver` 取得独占字段借用链。自有局部堆类直接借用目标字段而不占用根，
    /// 以保持兄弟字段在循环体内仍可读写。
    fn exclusive_iteration_field_loans(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Option<(Slot, Vec<Slot>)>, LoweringError> {
        let Some(projection) = self.field_projection(receiver) else {
            return Ok(None);
        };
        let inner = match projection.receiver() {
            UnitAggregateProjectionReceiver::Expression(inner)
                if self.field_projection(inner.expression()).is_some() =>
            {
                Some(inner.expression())
            }
            _ => None,
        };
        let (base_loan, mut created, owner_type) = if let Some(inner) = inner {
            let Some((base_loan, created)) = self.exclusive_iteration_field_loans(inner, span)?
            else {
                return Ok(None);
            };
            let owner_type = self.expression_type(inner)?;
            if !self.is_class(owner_type) {
                return Ok(None);
            }
            (base_loan, created, owner_type)
        } else {
            let (owner, owner_type, _) = self.projection_owner(projection.receiver(), span)?;
            if !self.is_class(owner_type) {
                return Ok(None);
            }
            if let crate::ssa::refine::build::field::OwnerRef::Expression(expression) = owner
                && let Ok(symbol) = self.named_container_symbol(expression, span)
                && !self.borrowed.contains_key(&symbol)
                && self.narrowed_view(expression)?.is_none()
                && let Some(&owner_slot) = self.bindings.get(&symbol)
                && matches!(
                    self.body.slots[owner_slot.0],
                    EntityType::Value(ty) if self.types.heap_payloads.contains_key(&ty)
                )
            {
                let field = *self
                    .types
                    .field_indices
                    .get(&(owner_type, projection.field()))
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let target = self.ssa_type(self.c(projection.ty()), span)?;
                let loan = self.borrow_owned_heap_field(owner_slot, field, target, span)?;
                return Ok(Some((loan, vec![loan])));
            }
            let owner_loan = self.owner_loan(owner, LoanKind::Exclusive, span)?;
            if owner_loan.narrowed.is_some() {
                return Ok(None);
            }
            let created = if owner_loan.scoped {
                vec![owner_loan.loan]
            } else {
                Vec::new()
            };
            (owner_loan.loan, created, owner_type)
        };
        let target = self.ssa_type(self.c(projection.ty()), span)?;
        let loan = self.borrow_exclusive_heap_field(
            base_loan,
            owner_type,
            projection.field(),
            target,
            span,
        )?;
        created.push(loan);
        Ok(Some((loan, created)))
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
