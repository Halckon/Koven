//! SPEC-1569：遍历字段容器的一个元素、循环体又写它的兄弟元素时，由循环独占整个容器，
//! 遍历与写入都从这一借用再借出，两个常量下标不相交由验证器证明。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::UnitClosureCaptureSource,
    parser::Expression,
    source::Span,
    type_checking::{
        ParameterMode, UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitStatementId,
        UnitTypeId,
    },
};

use super::super::{
    Builder,
    value::field::{OwnerLoan, OwnerRef},
};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::body::{ROp, Slot},
};

/// 循环独占的字段容器：从根开始的字段链，以及循环期间一直有效的借用。
pub(in crate::ssa::refine::build) struct HeldContainer {
    path: Vec<UnitSymbolId>,
    loan: Slot,
}

fn region_contains(region: Span, span: Span) -> bool {
    span.source_id() == region.source_id()
        && region.start() <= span.start()
        && span.end() <= region.end()
}

impl Builder<'_, '_> {
    /// `container` 正由外围循环独占时返回那个借用。
    pub(in crate::ssa::refine::build) fn held_container(
        &self,
        container: ExpressionId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.held_containers.is_empty()
            || !self.inputs.is_field_projection(container)
                && !self.inputs.is_narrowed_name(container)
        {
            return Ok(None);
        }
        let (path, rooted) = self.field_chain(container)?;
        Ok(self
            .held_containers
            .iter()
            .find(|held| rooted && held.path == path)
            .map(|held| held.loan))
    }

    /// 循环独占着某个字段容器时，`inout` 对象或当前接收者的其他字段只能单独借出：返回所属对象的独占借用。
    pub(in crate::ssa::refine::build) fn held_field_parent(
        &mut self,
        owner: OwnerRef,
        owner_type: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        if self.held_containers.is_empty() || !self.is_class(owner_type) {
            return Ok(None);
        }
        let loan = match owner {
            OwnerRef::This(_) => self.receiver,
            OwnerRef::Expression(expression) => {
                let root = self.ungrouped_expr(expression)?;
                match self.node(root)? {
                    (Expression::This, _) => self.receiver,
                    (Expression::Name, span) => self
                        .reference(span)
                        .ok()
                        .and_then(|symbol| self.inout_loan(symbol)),
                    _ => None,
                }
            }
        };
        Ok(loan.filter(|loan| {
            matches!(
                self.body.slots[loan.0],
                EntityType::Loan {
                    kind: LoanKind::Exclusive,
                    ..
                }
            )
        }))
    }

    /// 只独占所写的字段并换入新值，随后析构旧值。
    pub(in crate::ssa::refine::build) fn replace_held_sibling(
        &mut self,
        parent: Slot,
        field: usize,
        replacement: Slot,
        field_type: UnitTypeId,
        span: Span,
    ) -> Result<(), LoweringError> {
        let target = self.ssa_type(field_type, span)?;
        let loan = self.value(
            ROp::ExclusiveHeapFieldLoan {
                base: parent,
                field,
            },
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            },
            span,
        )?;
        if self.move_only(field_type) {
            // 当前接收者与 `inout` 形参的字段各有一种交换操作。
            let exchange = if self.receiver == Some(parent) {
                ROp::HeapReceiverFieldExchange { loan, replacement }
            } else {
                ROp::InoutExchange { loan, replacement }
            };
            let owner = self.value(exchange, EntityType::Value(target), span)?;
            return self.push(ROp::Drop { owner }, Vec::new(), span);
        }
        self.push(
            ROp::LoanMutate {
                loan,
                value: replacement,
            },
            Vec::new(),
            span,
        )?;
        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)
    }

    /// 循环体会写兄弟元素时独占来源所在的字段容器，返回须随来源一同归还的借用。
    pub(super) fn hold_sibling_container(
        &mut self,
        statement: UnitStatementId,
        source: ExpressionId,
        span: Span,
    ) -> Result<Vec<Slot>, LoweringError> {
        let Some(path) = self.inputs.element_path(source) else {
            return Ok(Vec::new());
        };
        let container = path.container;
        if !self.inputs.is_field_projection(container)
            || self.held_container(container)?.is_some()
            || !self.writes_inside(statement, container)?
        {
            return Ok(Vec::new());
        }
        // 循环体内整体使用根或上层对象，会与这份独占借用重叠。
        if self.used_whole(statement, container)? {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        let loans = self.chain_owner_loans(container, true, span)?;
        if loans
            .iter()
            .any(|loan| loan.narrowed.is_some() || loan.undo.is_some())
        {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        if let Some(leaf) = loans.last() {
            self.held_containers.push(HeldContainer {
                path: self.field_chain(container)?.0,
                loan: leaf.loan,
            });
        }
        Ok(loans
            .into_iter()
            .filter(|loan| loan.scoped)
            .map(|loan| loan.loan)
            .collect())
    }

    /// 一次调用从同一字段容器借出多个元素时独占该容器；已由外围独占时没有新借用。
    /// 调用方在元素借出后撤销登记，并在调用后归还返回的借用。
    pub(in crate::ssa::refine::build) fn hold_call_container(
        &mut self,
        container: ExpressionId,
        span: Span,
    ) -> Result<Vec<OwnerLoan>, LoweringError> {
        if self.held_container(container)?.is_some() {
            return Ok(Vec::new());
        }
        let loans = if self.inputs.is_field_projection(container) {
            self.chain_owner_loans(container, true, span)?
        } else {
            let symbol = self.named_container_symbol(container, span)?;
            let owner = self.mutation_owner(container, symbol, span)?;
            vec![OwnerLoan {
                narrowed: Some(owner),
                ..OwnerLoan::unscoped(owner.slot)
            }]
        };
        if let Some(leaf) = loans.last() {
            self.held_containers.push(HeldContainer {
                path: self.field_chain(container)?.0,
                loan: leaf.loan,
            });
        }
        Ok(loans)
    }

    /// 循环 `statement` 内是否整体使用 `container` 的根，或使用通向它的上层对象的其他内容。
    /// 根的其他字段可以单独借用；上层对象已由循环独占，验证器不接受从中再借出别的字段。
    fn used_whole(
        &self,
        statement: UnitStatementId,
        container: ExpressionId,
    ) -> Result<bool, LoweringError> {
        let (held, _) = self.field_chain(container)?;
        let mut root = self.ungrouped_expr(container)?;
        while let Some(projection) = self.field_projection(root)
            && let UnitAggregateProjectionReceiver::Expression(owner) = projection.receiver()
        {
            root = self.ungrouped_expr(owner.expression())?;
        }
        // 省略接收者的 `g` 与 `this.g` 同样以当前对象为根。
        let current = !matches!(self.node(root)?.0, Expression::Name)
            || self.field_projection(root).is_some();
        let root_fields = usize::from(!current);
        let region = self.statement_span(statement.statement())?;
        let captured = self.inputs.owned.captures().iter().any(|capture| {
            capture.lambda().source_unit() == self.inputs.source_unit
                && region_contains(region, capture.reference_span())
                && match capture.source() {
                    UnitClosureCaptureSource::Symbol(symbol) => held.first() == Some(&symbol),
                    UnitClosureCaptureSource::This => current,
                }
        });
        if captured {
            return Ok(true);
        }
        let mut projected = Vec::new();
        let mut uses = Vec::new();
        for (expression, node) in self.inputs.parsed.ast().expressions().iter() {
            if !region_contains(region, node.span()) {
                continue;
            }
            let field = self.field_projection(expression);
            if let Some(UnitAggregateProjectionReceiver::Expression(owner)) =
                field.map(|field| field.receiver())
            {
                let owner = self.ungrouped_expr(owner.expression())?;
                let (path, _) = self.field_chain(expression)?;
                if path.len() <= root_fields + 1 || held.starts_with(&path) {
                    projected.push(owner);
                }
            }
            let whole = match node.payload() {
                Expression::This => current,
                Expression::Name | Expression::Member { .. } => {
                    let (path, rooted) = self.field_chain(expression)?;
                    rooted && !path.is_empty() && path.len() < held.len() && held.starts_with(&path)
                }
                _ => false,
            };
            if whole {
                uses.push(expression);
            }
            let implicit = self
                .inputs
                .typed
                .call(self.unit(expression))
                .and_then(|call| call.receiver())
                .is_some_and(|receiver| {
                    matches!(receiver.origin(), UnitCallReceiverOrigin::ImplicitThis(_))
                });
            if current && implicit {
                return Ok(true);
            }
        }
        Ok(uses.iter().any(|used| !projected.contains(used)))
    }

    /// 循环 `statement` 内是否改写字段容器 `container` 的元素。
    fn writes_inside(
        &self,
        statement: UnitStatementId,
        container: ExpressionId,
    ) -> Result<bool, LoweringError> {
        let (held, rooted) = self.field_chain(container)?;
        if !rooted {
            return Ok(false);
        }
        let region = self.statement_span(statement.statement())?;
        for (expression, node) in self.inputs.parsed.ast().expressions().iter() {
            if !region_contains(region, node.span()) {
                continue;
            }
            // 交给 `inout` 形参的元素由被调函数改写。
            let operands: &[_] = match node.payload() {
                Expression::Call { arguments, .. } => arguments,
                _ => &[],
            };
            let lent = self
                .inputs
                .typed
                .call(self.unit(expression))
                .into_iter()
                .flat_map(|call| call.arguments())
                .filter(|argument| argument.mode() == ParameterMode::Inout)
                .filter_map(|argument| operands.get(argument.argument_index()))
                .map(|argument| argument.value)
                .filter(|argument| self.inputs.element_path(*argument).is_some());
            for receiver in self
                .mutated_receiver(expression, node.payload())
                .into_iter()
                .chain(lent)
            {
                let written = self
                    .inputs
                    .element_path(receiver)
                    .map_or(receiver, |path| path.container);
                if self.inputs.is_field_projection(written) && self.field_chain(written)?.0 == held
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}
