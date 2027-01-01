//! SPEC-1392：class 字段里的 Map 与对象字段键。查询时共享借用字段，不移出父对象。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::UnitDropPoint,
    parser::Expression,
    source::Span,
    type_checking::{
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionReceiver, UnitTypeId,
    },
};

use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{EntityType, LoanKind},
    refine::{
        BorrowedElement,
        body::{ROp, Slot},
        build::{Builder, callable::ProjectionLoan, value::field::OwnerLoan},
    },
};

/// `root.f1...fn`：根是具名所有者，`None` 表示当前 `this`；字段按从外到内排列。
struct FieldPath {
    root: Option<UnitSymbolId>,
    fields: Vec<UnitAggregateProjectionDescriptor>,
}

/// 一次查询借用的 Map；`parents` 只在接收者是字段时存在，借用本身登记在 `pending_call_loans`。
pub(super) struct FieldMap {
    pub(super) loan: Slot,
    parents: Vec<ExpressionId>,
}

impl Builder<'_, '_> {
    /// 借用对象字段或 `hs[i].m` 里的 Map；接收者不是字段时返回 `None`。
    pub(super) fn field_map(
        &mut self,
        receiver: ExpressionId,
    ) -> Result<Option<FieldMap>, LoweringError> {
        if !self.inputs.stable_field_place(receiver)
            && self.inputs.element_field_path(receiver).is_none()
        {
            return Ok(None);
        }
        let (loan, created, parents) = self.field_projection_loan(receiver, self.span(receiver))?;
        self.pending_call_loans.extend(created);
        Ok(Some(FieldMap { loan, parents }))
    }

    /// `requireValue` 的接收者：命名位置、对象字段，或 `ms[0]`、`hs[i].m`。元素留在容器里，借用随结果一同归还。
    pub(in crate::ssa::refine::build) fn required_map_loan(
        &mut self,
        receiver: ExpressionId,
        span: Span,
    ) -> Result<Option<ProjectionLoan>, LoweringError> {
        let Some(element) = self.inputs.move_only_element(receiver) else {
            return Ok(self
                .borrow_call_operand_loan(receiver, None, span)?
                .map(|(loan, created, read)| (loan, created, read.into_iter().collect())));
        };
        Ok(self
            .element_loan(&element, span)?
            .map(|(loan, created, mut reads)| {
                reads.push(receiver);
                (loan, created, reads)
            }))
    }

    /// `ms[i].withValue(k, …)`：元素留在容器里，只借用到查询完成。下标提前离开时返回 `None`。
    pub(super) fn element_map(
        &mut self,
        element: &BorrowedElement,
        receiver: ExpressionId,
    ) -> Result<Option<FieldMap>, LoweringError> {
        Ok(self
            .element_loan(element, self.span(receiver))?
            .map(|(loan, created, parents)| {
                self.pending_call_loans.extend(created);
                FieldMap { loan, parents }
            }))
    }

    /// 查询完成：字段链上各父对象在最后一次使用后析构。
    pub(super) fn finish_field_map(
        &mut self,
        map: FieldMap,
        receiver: ExpressionId,
    ) -> Result<(), LoweringError> {
        for parent in map.parents.into_iter().chain([receiver]) {
            self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
        }
        Ok(())
    }

    /// 对象字段作查询键时就地借出；借用登记在 `pending_call_loans`。
    pub(super) fn field_key_loan(
        &mut self,
        key: ExpressionId,
        key_ty: UnitTypeId,
    ) -> Result<Option<Slot>, LoweringError> {
        if !self.move_only(key_ty)
            || !(self.inputs.stable_field_place(key)
                || self.inputs.is_temporary_field_operand(key)
                || self.inputs.element_field_path(key).is_some())
        {
            return Ok(None);
        }
        let (loan, created, _) = self.field_projection_loan(key, self.span(key))?;
        self.pending_call_loans.extend(created);
        Ok(Some(loan))
    }

    fn sibling_key_root_expr(&self, key: ExpressionId) -> Option<ExpressionId> {
        if self.inputs.stable_field_place(key) {
            Some(key)
        } else {
            self.inputs
                .element_field_path(key)
                .map(|path| path.object.container)
        }
    }

    /// 键与被改写的 Map 出自同一个所有者：Map 的独占借用会占住整个父对象，键不能再另借一次根。
    pub(super) fn sibling_field_key(
        &self,
        key: ExpressionId,
        key_ty: UnitTypeId,
        receiver: ExpressionId,
    ) -> bool {
        let key_ty = self.c(key_ty);
        let Some(root_expr) = self.sibling_key_root_expr(key) else {
            return false;
        };
        self.move_only(key_ty)
            && self.expression_type(key).is_ok_and(|ty| ty == key_ty)
            && self
                .field_path(root_expr)
                .zip(self.field_path(receiver))
                .is_some_and(|(key, receiver)| key.root == receiver.root)
    }

    /// 兄弟元素字段键（如 `this.nodes[ev].key`）在接收者独占父对象前先求值全部下标。
    pub(super) fn sibling_key_indices(
        &mut self,
        key: ExpressionId,
    ) -> Result<Option<Vec<Slot>>, LoweringError> {
        let Some(path) = self.inputs.element_field_path(key) else {
            return Ok(Some(Vec::new()));
        };
        let mut indices = Vec::new();
        for step in path.object.steps {
            if let crate::ssa::refine::element_field_path::ElementFieldStep::Element(element) = step
            {
                let Some(index) = self.required(element.index().expression())? else {
                    return Ok(None);
                };
                indices.push(index);
            }
        }
        Ok(Some(indices))
    }

    /// 从 `owners`（接收者从根到 Map 逐层取得的独占借用）里最深的公共父对象共享借出键字段。
    /// 两条路径在此之后互不相交，SSA 校验照常核对。借用登记在 `pending_call_loans`。
    pub(super) fn sibling_key_loan(
        &mut self,
        key: ExpressionId,
        receiver: ExpressionId,
        owners: &[OwnerLoan],
        indices: &[Slot],
    ) -> Result<Slot, LoweringError> {
        let span = self.span(key);
        let missing = || error(LoweringErrorKind::MissingFact, span);
        let element_field = self.inputs.element_field_path(key);
        let field_target = element_field
            .as_ref()
            .map_or(key, |path| path.object.container);
        let key_fields = self.field_path(field_target).ok_or_else(missing)?.fields;
        let receiver = self.field_path(receiver).ok_or_else(missing)?.fields;
        let shared = key_fields
            .iter()
            .zip(&receiver)
            .take_while(|(key, map)| key.field() == map.field())
            .count();
        if owners.len() != receiver.len() + 1 || shared >= receiver.len().min(key_fields.len()) {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        }
        let mut loan = owners[shared].loan;
        for projection in &key_fields[shared..] {
            let (_, owner, _) = self.projection_owner(projection.receiver(), span)?;
            let field = *self
                .types
                .field_indices
                .get(&(owner, projection.field()))
                .ok_or_else(missing)?;
            let op = if self.is_value_class(owner) {
                ROp::SharedFieldLoan { base: loan, field }
            } else {
                ROp::SharedHeapFieldLoan { base: loan, field }
            };
            let target = self.ssa_type(self.c(projection.ty()), span)?;
            loan = self.value(
                op,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            self.pending_call_loans.push(loan);
        }
        if let Some(path) = element_field {
            let mut idx_iter = indices.iter().copied();
            let mut current_owner = self.expression_type(path.object.container)?;
            for step in path.object.steps {
                match step {
                    crate::ssa::refine::element_field_path::ElementFieldStep::Element(element) => {
                        let index = idx_iter.next().ok_or_else(missing)?;
                        let mut reborrow = Vec::new();
                        loan = self.list_read_owner(loan, &mut reborrow, span)?;
                        self.pending_call_loans.extend(reborrow);
                        current_owner = self.c(element.element_type());
                        let target = self.ssa_type(current_owner, span)?;
                        let place = self.value(
                            ROp::ContainerElementPlace { owner: loan, index },
                            EntityType::Place(target),
                            span,
                        )?;
                        loan = self.value(
                            ROp::BorrowBegin {
                                place,
                                kind: LoanKind::Shared,
                            },
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                target,
                            },
                            span,
                        )?;
                        self.pending_call_loans.push(loan);
                    }
                    crate::ssa::refine::element_field_path::ElementFieldStep::Field(projection) => {
                        let field = *self
                            .types
                            .field_indices
                            .get(&(current_owner, projection.field()))
                            .ok_or_else(missing)?;
                        let op = if self.is_value_class(current_owner) {
                            ROp::SharedFieldLoan { base: loan, field }
                        } else {
                            ROp::SharedHeapFieldLoan { base: loan, field }
                        };
                        current_owner = self.c(projection.ty());
                        let target = self.ssa_type(current_owner, span)?;
                        loan = self.value(
                            op,
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                target,
                            },
                            span,
                        )?;
                        self.pending_call_loans.push(loan);
                    }
                }
            }
            let field = *self
                .types
                .field_indices
                .get(&(current_owner, path.leaf.field()))
                .ok_or_else(missing)?;
            let op = if self.is_value_class(current_owner) {
                ROp::SharedFieldLoan { base: loan, field }
            } else {
                ROp::SharedHeapFieldLoan { base: loan, field }
            };
            let target = self.ssa_type(self.c(path.leaf.ty()), span)?;
            loan = self.value(
                op,
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    target,
                },
                span,
            )?;
            self.pending_call_loans.push(loan);
        }
        Ok(loan)
    }

    /// 根不是名字或 `this`（如 `rc.value.f`）时返回 `None`。
    fn field_path(&self, expression: ExpressionId) -> Option<FieldPath> {
        let mut fields = Vec::new();
        let mut next = expression;
        let root = loop {
            let Some(projection) = self.field_projection(next) else {
                let (payload, span) = self.node(self.ungrouped_expr(next).ok()?).ok()?;
                break match payload {
                    Expression::This => None,
                    Expression::Name => Some(self.reference(span).ok()?),
                    _ => return None,
                };
            };
            fields.push(projection);
            match projection.receiver() {
                UnitAggregateProjectionReceiver::Expression(receiver) => {
                    next = receiver.expression();
                }
                UnitAggregateProjectionReceiver::This(_) => break None,
            }
        };
        fields.reverse();
        Some(FieldPath { root, fields })
    }
}
