//! Nullable subjects reuse the ordinary When CFG and existing nullable SSA ABI.
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{UnitDropPoint, UnitDropTarget},
    parser::Expression,
    source::Span,
    type_checking::{BuiltinType, UnitExpressionId, UnitTypeId},
};

use super::{Builder, Lowered, View, WhenSubject};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{ComparisonOperator, EntityType, LoanKind, SsaTypeId},
    refine::{
        body::{BlockRef, ROp, RTerm, Slot},
        nullable_when::{self, CopyableWhenSelector},
    },
};

enum WhenRange {
    Bounds {
        lower: Slot,
        upper: ComparisonOperator,
        bound: Slot,
    },
    Value(Slot),
}

impl Builder<'_, '_> {
    pub(super) fn nullable_when_subject(
        &mut self,
        control: UnitExpressionId,
    ) -> Result<Option<WhenSubject>, LoweringError> {
        let inputs = self.inputs;
        let source = nullable_when::source(inputs, control)?;
        let descriptor = source.plan.descriptor();
        let span = self.span(control.expression());
        let leaf = source
            .operands
            .last()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if source.copyable_scalar {
            let inner = self.ssa_type(self.c(descriptor.inner_type()), span)?;
            return self.copyable_when_subject(
                descriptor.subject().expression(),
                inner,
                descriptor.stable_symbol(),
            );
        }
        let nullable = self.ssa_type(self.c(descriptor.nullable_type()), span)?;
        let inner = self.ssa_type(self.c(descriptor.inner_type()), span)?;
        // The shared subject is a transparent reference to the original loan slot.
        // Owned subjects evaluate their leaf once; both successors consume its drop points.
        let (owner, expected) = if let Some(kind) = source.loan_kind {
            let root = descriptor
                .stable_symbol()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let owner = self
                .borrowed
                .get(&root)
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            (
                owner,
                EntityType::Loan {
                    kind,
                    target: nullable,
                },
            )
        } else {
            let owner = match self.expression_inner(leaf.expression())? {
                Lowered::Value(owner) => owner,
                Lowered::Diverged => return Ok(None),
                Lowered::Unit => return Err(error(LoweringErrorKind::MissingFact, span)),
            };
            (owner, EntityType::Value(nullable))
        };
        if self.body.slots.get(owner.0) != Some(&expected) {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        if let Some(root) = descriptor.stable_symbol() {
            if (source.loan_kind.is_none()
                && (self.borrowed.contains_key(&root) || self.bindings.get(&root) != Some(&owner)))
                || self.active_view(root).is_some()
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
        } else {
            for operand in &source.operands {
                if self
                    .temporaries
                    .get(operand)
                    .is_some_and(|&actual| actual != owner)
                {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                }
                self.temporaries.insert(*operand, owner);
            }
        }
        let presence_only = nullable_when::refined_owned_string_presence_only(inputs, source.plan);
        let proof = (!presence_only).then(|| {
            self.body.slot(EntityType::Loan {
                kind: LoanKind::Shared,
                target: inner,
            })
        });
        Ok(Some(WhenSubject::Nullable {
            control,
            owner,
            proof,
        }))
    }

    pub(super) fn nullable_scalar_when_subject(
        &mut self,
        subject: ExpressionId,
        inner: UnitTypeId,
    ) -> Result<Option<WhenSubject>, LoweringError> {
        let leaf = self.ungroup_when(subject)?;
        let (leaf, span) = self.node(leaf)?;
        let symbol = if matches!(leaf, Expression::Name) {
            self.reference(span)
                .ok()
                .filter(|root| self.bindings.contains_key(root) || self.borrowed.contains_key(root))
        } else {
            None
        };
        let inner = self.ssa_type(inner, span)?;
        self.copyable_when_subject(subject, inner, symbol)
    }

    /// SPEC-1341：对可空 MoveOnly 枚举主体先求值并快照为 `Int` 标签（`-1` 表示 `null`，
    /// 非负值表示枚举判别式），随后立即结束非空借用视图，避免与后续 drop 或臂内移动冲突。
    pub(super) fn nullable_move_enum_when_subject(
        &mut self,
        expression: ExpressionId,
        inner: UnitTypeId,
    ) -> Result<Option<WhenSubject>, LoweringError> {
        let mut operands = Vec::new();
        let mut current = expression;
        while let (Expression::Group { expression: next }, _) = self.node(current)? {
            operands.push(current);
            current = next;
        }
        operands.push(current);
        let (leaf_payload, leaf_span) = self.node(current)?;
        let borrowed_owner = if matches!(leaf_payload, Expression::Name)
            && let Ok(symbol) = self.reference(leaf_span)
        {
            self.borrowed.get(&symbol).copied()
        } else {
            None
        };
        let (owner, is_borrowed) = if let Some(loan) = borrowed_owner {
            (loan, true)
        } else {
            let owner = match self.expression_inner(current)? {
                Lowered::Value(slot) => slot,
                Lowered::Diverged => return Ok(None),
                Lowered::Unit => return Err(error(LoweringErrorKind::MissingFact, leaf_span)),
            };
            (owner, false)
        };
        let tag = self.snapshot_nullable_enum_tag(owner, inner, leaf_span)?;
        for op in operands.into_iter().rev() {
            if !is_borrowed {
                self.register_temporary(op, owner)?;
            }
            self.drops(UnitDropPoint::AfterExpression(self.unit(op)))?;
        }
        Ok(Some(WhenSubject::NullableTag(tag)))
    }

    fn snapshot_nullable_enum_tag(
        &mut self,
        owner: Slot,
        inner: UnitTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let integer = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Int)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
            .and_then(|ty| self.ssa_type(ty, span))?;
        let inner_ssa = self.ssa_type(inner, span)?;
        let (tested, reborrow) = match self.body.slots.get(owner.0).copied() {
            Some(EntityType::Loan {
                kind: LoanKind::Exclusive,
                target,
            }) => {
                let shared = self.value(
                    ROp::SharedReborrow { source: owner },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target,
                    },
                    span,
                )?;
                (shared, Some(shared))
            }
            _ => (owner, None),
        };
        let tag = self.body.slot(EntityType::Value(integer));
        let when_null = self.body.block();
        let when_non_null = self.body.block();
        let done = self.body.block();
        let proof = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner_ssa,
        });
        self.body.blocks[when_non_null.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner: tested,
                when_null,
                when_non_null,
            },
            span,
        )?;
        self.block = Some(when_null);
        if let Some(loan) = reborrow {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        let null_tag = self.value(
            ROp::Constant(crate::ssa::model::ScalarConstant::Integer(-1)),
            EntityType::Value(integer),
            span,
        )?;
        self.push(ROp::Alias { source: null_tag }, vec![tag], span)?;
        self.goto(done, span)?;
        self.block = Some(when_non_null);
        let disc = self.value(
            ROp::TaggedDiscriminant { owner: proof },
            EntityType::Value(integer),
            span,
        )?;
        self.push(ROp::BorrowEnd { loan: proof }, Vec::new(), span)?;
        if let Some(loan) = reborrow {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.push(ROp::Alias { source: disc }, vec![tag], span)?;
        self.goto(done, span)?;
        self.block = Some(done);
        Ok(tag)
    }

    pub(super) fn branch_nullable_tag_is_null(
        &mut self,
        tag: Slot,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let integer = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Int)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
            .and_then(|ty| self.ssa_type(ty, span))?;
        let boolean = self.boolean_type(span)?;
        let null_tag = self.value(
            ROp::Constant(crate::ssa::model::ScalarConstant::Integer(-1)),
            EntityType::Value(integer),
            span,
        )?;
        let is_null = self.value(
            ROp::Compare {
                operator: ComparisonOperator::Equal,
                left: tag,
                right: null_tag,
            },
            EntityType::Value(boolean),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: is_null,
                when_true: matched,
                when_false: next,
            },
            span,
        )
    }

    fn copyable_when_subject(
        &mut self,
        subject: ExpressionId,
        inner: SsaTypeId,
        symbol: Option<UnitSymbolId>,
    ) -> Result<Option<WhenSubject>, LoweringError> {
        let Some(owner) = self.required(subject)? else {
            return Ok(None);
        };
        // A fresh subject must not reuse a proof from an outer when or a prior iteration.
        if let Some(root) = symbol {
            self.forget_narrowing(root);
        }
        Ok(Some(WhenSubject::CopyableNullable {
            owner,
            inner,
            symbol,
            payload_on_miss: None,
        }))
    }

    /// Copy the payload on the non-null edge of the already evaluated subject.
    /// Only a missed null selector carries that exact payload to later selectors.
    pub(in crate::ssa::refine::build) fn copyable_nullable_when_branch(
        &mut self,
        owner: Slot,
        inner: SsaTypeId,
        symbol: Option<UnitSymbolId>,
        selector: CopyableWhenSelector,
        edges: (BlockRef, BlockRef),
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let (matched, next) = edges;
        // A reached equality selector runs even for a null subject. Only the
        // payload read and comparison depend on the subject being present.
        let (when_null, candidate) = match selector {
            CopyableWhenSelector::Null => (matched, None),
            CopyableWhenSelector::Boolean(_) => (next, None),
            CopyableWhenSelector::Value(expression) => {
                let Some(value) = self.required(expression)? else {
                    return Ok(None);
                };
                (next, Some((self.expression_type(expression)?, value)))
            }
        };
        let payload = self.unwrap_copyable_nullable(owner, inner, when_null, span)?;
        // A selector can rebind the local and prove its new value non-null.
        // Preserve that proof on both edges. The payload still tests the original subject.
        if let Some(symbol) = symbol
            && self.narrowed_value(symbol).is_none()
        {
            self.record_narrowing(symbol, payload, span)?;
        }
        if let Some((ty, candidate)) = candidate {
            self.branch_payload_equality_for(ty, payload, candidate, edges, span)?;
        } else {
            self.branch_copied_selector(selector, payload, edges, span)?;
        }
        Ok(matches!(selector, CopyableWhenSelector::Null).then_some(payload))
    }

    pub(in crate::ssa::refine::build) fn unwrap_copyable_nullable(
        &mut self,
        owner: Slot,
        inner: SsaTypeId,
        when_null: BlockRef,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let Some(&EntityType::Value(wrapper)) = self.body.slots.get(owner.0) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let present = self.body.block();
        if self.types.map_results.get(&wrapper) == Some(&inner) {
            let boolean = self.boolean_type(span)?;
            let condition = self.value(
                ROp::AggregateProject {
                    aggregate: owner,
                    field: 0,
                },
                EntityType::Value(boolean),
                span,
            )?;
            self.terminate(
                RTerm::Branch {
                    condition,
                    when_true: present,
                    when_false: when_null,
                },
                span,
            )?;
            self.block = Some(present);
            self.value(
                ROp::MapResultUnwrap { result: owner },
                EntityType::Value(inner),
                span,
            )
        } else {
            if !matches!(self.types.ssa_types.get(wrapper.index()),
                Some(crate::ssa::model::SsaTypeKind::InlineNullable { inner: actual, .. }) if *actual == inner)
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let proof = self.body.slot(EntityType::Loan {
                kind: LoanKind::Shared,
                target: inner,
            });
            self.body.blocks[present.0].view = Some(proof);
            self.terminate(
                RTerm::NullBranch {
                    owner,
                    when_null,
                    when_non_null: present,
                },
                span,
            )?;
            self.block = Some(present);
            self.value(
                ROp::NullableTake { owner, proof },
                EntityType::Value(inner),
                span,
            )
        }
    }

    /// 分派可空 Copyable 主体的等值、枚举 case / `is` / `!is` 及整数 `in` / `!in` 条件。
    #[allow(clippy::too_many_arguments)]
    pub(in crate::ssa::refine::build) fn copyable_nullable_condition(
        &mut self,
        owner: Slot,
        inner: SsaTypeId,
        symbol: Option<UnitSymbolId>,
        payload_on_miss: &mut Option<Slot>,
        root: Option<UnitTypeId>,
        condition: &lang_frontend::parser::WhenCondition,
        edges: (BlockRef, BlockRef),
        span: Span,
    ) -> Result<bool, LoweringError> {
        let (matched, next) = edges;
        match condition {
            lang_frontend::parser::WhenCondition::Expression(condition) => {
                if let Some(root) = root
                    && self.case_candidate(*condition, root)?
                {
                    self.copyable_nullable_enum_branch(
                        owner,
                        inner,
                        symbol,
                        payload_on_miss,
                        root,
                        Some(*condition),
                        None,
                        edges,
                        span,
                    )?;
                    return Ok(true);
                }
                if self.inputs.copyable_when_selector(*condition).is_none()
                    && let Some(ty) = self
                        .inputs
                        .copyable_nullable_inner(self.expression_type(*condition)?)
                {
                    self.nullable_candidate(
                        (owner, *payload_on_miss),
                        (inner, ty),
                        *condition,
                        edges,
                        span,
                    )?;
                    return Ok(true);
                }
                // SPEC-0954：非字面量 selector 是与 inner 同类型的等值比较。
                let selector = self
                    .inputs
                    .copyable_when_selector(*condition)
                    .unwrap_or(CopyableWhenSelector::Value(*condition));
                if let Some(payload) = *payload_on_miss {
                    self.branch_copied_selector(selector, payload, edges, span)?;
                    return Ok(true);
                }
                *payload_on_miss = self
                    .copyable_nullable_when_branch(owner, inner, symbol, selector, edges, span)?;
                Ok(true)
            }
            lang_frontend::parser::WhenCondition::TypeTest {
                negated, type_ref, ..
            } => {
                if let Some(root) = root {
                    self.copyable_nullable_enum_branch(
                        owner,
                        inner,
                        symbol,
                        payload_on_miss,
                        root,
                        None,
                        Some((*type_ref, *negated)),
                        edges,
                        span,
                    )?;
                    return Ok(true);
                }
                Ok(false)
            }
            lang_frontend::parser::WhenCondition::Contains {
                negated,
                expression,
                ..
            } => {
                let (inside, outside) = if *negated {
                    (next, matched)
                } else {
                    (matched, next)
                };
                if let Some(payload) = *payload_on_miss {
                    self.range_condition(payload, *expression, inside, outside)?;
                } else {
                    self.copyable_nullable_range_condition(
                        owner,
                        inner,
                        symbol,
                        *expression,
                        inside,
                        outside,
                    )?;
                }
                Ok(true)
            }
        }
    }

    /// SPEC-1194：可空 Copyable `enum class` 主体的 case 等值 / `is` / `!is` 分支。
    #[allow(clippy::too_many_arguments)]
    pub(in crate::ssa::refine::build) fn copyable_nullable_enum_branch(
        &mut self,
        owner: Slot,
        inner: SsaTypeId,
        symbol: Option<UnitSymbolId>,
        payload_on_miss: &mut Option<Slot>,
        root: UnitTypeId,
        case_value: Option<ExpressionId>,
        type_test: Option<(lang_frontend::ast::TypeRefId, bool)>,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let negated = type_test.is_some_and(|(_, negated)| negated);
        let payload = if let Some(payload) = *payload_on_miss {
            payload
        } else {
            let when_null = if negated { matched } else { next };
            self.unwrap_copyable_nullable(owner, inner, when_null, span)?
        };
        if !negated
            && let Some(symbol) = symbol
            && self.narrowed_value(symbol).is_none()
        {
            self.record_narrowing(symbol, payload, span)?;
        }
        let condition = if let Some(expression) = case_value {
            let variant = self.case_value_variant(root, expression, span)?;
            self.variant_test(payload, variant, false, span)?
        } else if let Some((type_ref, negated)) = type_test {
            self.type_test(payload, root, type_ref, negated, span)?
        } else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: matched,
                when_false: next,
            },
            span,
        )?;
        // A negated enum case matches null. Only its miss guarantees that
        // the original subject is present on every incoming path.
        if negated {
            *payload_on_miss = Some(payload);
        }
        Ok(())
    }

    /// 两个非空载荷按 `ty` 的判等规则比较。
    pub(super) fn branch_payload_equality_for(
        &mut self,
        ty: UnitTypeId,
        payload: Slot,
        candidate: Slot,
        edges: (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        match crate::ssa::refine::value_equality::ValueEquality::nominal(self.inputs, ty, ty) {
            Some(plan) => self.branch_value_equality(&plan, payload, candidate, edges, span),
            None => self.branch_payload_equality(payload, candidate, edges, span),
        }
    }

    /// `subject in lo..hi` / `lo..<hi`: both endpoints are evaluated in order, then the
    /// subject is tested against the lower and the upper bound.
    pub(super) fn range_condition(
        &mut self,
        subject: Slot,
        range: ExpressionId,
        inside: BlockRef,
        outside: BlockRef,
    ) -> Result<(), LoweringError> {
        let span = self.span(range);
        let Some(&EntityType::Value(inner)) = self.body.slots.get(subject.0) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let Some(range) = self.eval_when_range(range, inner, span)? else {
            return Ok(());
        };
        self.emit_when_range(subject, range, inside, outside, span)
    }

    /// N02: 可空整数 `when` 主体在尚未判空时执行 `in`/`!in` 范围条件。先按源序求值
    /// 区间表达式，再检查存在位：缺值直接跳往 `outside`，有值则提取载荷比较区间。
    pub(super) fn copyable_nullable_range_condition(
        &mut self,
        owner: Slot,
        inner: SsaTypeId,
        symbol: Option<UnitSymbolId>,
        range: ExpressionId,
        inside: BlockRef,
        outside: BlockRef,
    ) -> Result<(), LoweringError> {
        let span = self.span(range);
        let Some(range) = self.eval_when_range(range, inner, span)? else {
            return Ok(());
        };
        let Some(&EntityType::Value(wrapper)) = self.body.slots.get(owner.0) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let present = self.body.block();
        let payload = if self.types.map_results.get(&wrapper) == Some(&inner) {
            let boolean = self.boolean_type(span)?;
            let condition = self.value(
                ROp::AggregateProject {
                    aggregate: owner,
                    field: 0,
                },
                EntityType::Value(boolean),
                span,
            )?;
            self.terminate(
                RTerm::Branch {
                    condition,
                    when_true: present,
                    when_false: outside,
                },
                span,
            )?;
            self.block = Some(present);
            self.value(
                ROp::MapResultUnwrap { result: owner },
                EntityType::Value(inner),
                span,
            )?
        } else {
            if !matches!(self.types.ssa_types.get(wrapper.index()),
                Some(crate::ssa::model::SsaTypeKind::InlineNullable { inner: actual, .. }) if *actual == inner)
            {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let proof = self.body.slot(EntityType::Loan {
                kind: LoanKind::Shared,
                target: inner,
            });
            self.body.blocks[present.0].view = Some(proof);
            self.terminate(
                RTerm::NullBranch {
                    owner,
                    when_null: outside,
                    when_non_null: present,
                },
                span,
            )?;
            self.block = Some(present);
            self.value(
                ROp::NullableTake { owner, proof },
                EntityType::Value(inner),
                span,
            )?
        };
        if let Some(symbol) = symbol
            && self.narrowed_value(symbol).is_none()
        {
            self.record_narrowing(symbol, payload, span)?;
        }
        self.emit_when_range(payload, range, inside, outside, span)
    }

    fn eval_when_range(
        &mut self,
        range: ExpressionId,
        subject: SsaTypeId,
        span: Span,
    ) -> Result<Option<WhenRange>, LoweringError> {
        use lang_frontend::type_checking::IntegerRangeOperationKind;
        let Some(operation) = self
            .inputs
            .typed
            .integer_range_operation(self.unit(range))
            .copied()
        else {
            let range_ty = self.expression_type(range)?;
            let types = self.inputs.typed.types();
            let scalar = if types.builtin(BuiltinType::IntRange) == Some(range_ty) {
                BuiltinType::Int
            } else if types.builtin(BuiltinType::LongRange) == Some(range_ty) {
                BuiltinType::Long
            } else {
                return Err(error(LoweringErrorKind::UnsupportedNode, span));
            };
            let scalar = types
                .builtin(scalar)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            if self.ssa_type(scalar, span)? != subject {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            let expected = self.ssa_type(range_ty, span)?;
            let Some(slot) = self.required(range)? else {
                return Ok(None);
            };
            if self.body.slots.get(slot.0) != Some(&EntityType::Value(expected)) {
                return Err(error(LoweringErrorKind::InvalidModel, span));
            }
            return Ok(Some(WhenRange::Value(slot)));
        };
        let upper = match operation.kind() {
            IntegerRangeOperationKind::Inclusive => ComparisonOperator::LessThanOrEqual,
            IntegerRangeOperationKind::Exclusive => ComparisonOperator::LessThan,
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        if operation.left().source_unit() != self.inputs.source_unit
            || operation.right().source_unit() != self.inputs.source_unit
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let Some((lower_bound, upper_bound)) = self.required_binary_operands(
            operation.left().expression(),
            operation.right().expression(),
        )?
        else {
            return Ok(None);
        };
        self.drops(UnitDropPoint::AfterExpression(self.unit(range)))?;
        Ok(Some(WhenRange::Bounds {
            lower: lower_bound,
            upper,
            bound: upper_bound,
        }))
    }

    fn emit_when_range(
        &mut self,
        subject: Slot,
        range: WhenRange,
        inside: BlockRef,
        outside: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        match range {
            WhenRange::Bounds {
                lower,
                upper,
                bound,
            } => self.emit_range_compare(subject, lower, upper, bound, inside, outside, span),
            WhenRange::Value(range) => {
                let boolean = self.boolean_type(span)?;
                let condition = self.value(
                    ROp::IntegerRangeContains {
                        value: subject,
                        range,
                    },
                    EntityType::Value(boolean),
                    span,
                )?;
                self.terminate(
                    RTerm::Branch {
                        condition,
                        when_true: inside,
                        when_false: outside,
                    },
                    span,
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_range_compare(
        &mut self,
        subject: Slot,
        lower_bound: Slot,
        upper: crate::ssa::model::ComparisonOperator,
        upper_bound: Slot,
        inside: BlockRef,
        outside: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let boolean = self.boolean_type(span)?;
        let above = self.value(
            ROp::Compare {
                operator: crate::ssa::model::ComparisonOperator::GreaterThanOrEqual,
                left: subject,
                right: lower_bound,
            },
            EntityType::Value(boolean),
            span,
        )?;
        let upper_test = self.body.block();
        self.terminate(
            RTerm::Branch {
                condition: above,
                when_true: upper_test,
                when_false: outside,
            },
            span,
        )?;
        self.block = Some(upper_test);
        let below = self.value(
            ROp::Compare {
                operator: upper,
                left: subject,
                right: upper_bound,
            },
            EntityType::Value(boolean),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: below,
                when_true: inside,
                when_false: outside,
            },
            span,
        )
    }

    fn branch_payload_equality(
        &mut self,
        payload: Slot,
        candidate: Slot,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let boolean = self.boolean_type(span)?;
        let condition = self.value(
            ROp::Compare {
                operator: crate::ssa::model::ComparisonOperator::Equal,
                left: payload,
                right: candidate,
            },
            EntityType::Value(boolean),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: matched,
                when_false: next,
            },
            span,
        )
    }

    pub(super) fn branch_copied_selector(
        &mut self,
        selector: CopyableWhenSelector,
        condition: Slot,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let expected = match selector {
            CopyableWhenSelector::Null => return self.goto(next, span),
            CopyableWhenSelector::Boolean(expected) => expected,
            // An earlier explicit null selector already established the payload.
            CopyableWhenSelector::Value(candidate_expr) => {
                let Some(candidate) = self.required(candidate_expr)? else {
                    return Ok(());
                };
                return self.branch_payload_equality_for(
                    self.expression_type(candidate_expr)?,
                    condition,
                    candidate,
                    (matched, next),
                    span,
                );
            }
        };
        let (when_true, when_false) = if expected {
            (matched, next)
        } else {
            (next, matched)
        };
        self.terminate(
            RTerm::Branch {
                condition,
                when_true,
                when_false,
            },
            span,
        )
    }

    /// `inout` 主体先只读重借再判空：空值边立即归还，非空边随视图一起归还（SPEC-1575）。
    pub(super) fn reborrowed_null_branch(
        &mut self,
        (tested, loan): (Slot, Slot),
        proof: Slot,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let present = self.body.block();
        let absent = self.body.block();
        self.body.blocks[present.0].view = Some(proof);
        self.terminate(
            RTerm::NullBranch {
                owner: tested,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        self.view_parents.insert(proof, vec![loan]);
        self.block = Some(present);
        self.goto(next, span)?;
        self.block = Some(absent);
        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        self.goto(matched, span)
    }

    pub(super) fn nullable_when_operand_drops(
        &self,
        subject: Option<WhenSubject>,
    ) -> Result<Vec<(usize, UnitDropTarget, Span)>, LoweringError> {
        let Some(WhenSubject::Nullable { control, .. }) = subject else {
            return Ok(Vec::new());
        };
        let source = nullable_when::source(self.inputs, control)?;
        let mut facts = Vec::new();
        for &operand in source.operands.iter().rev() {
            facts.extend(self.collect_drops(UnitDropPoint::AfterExpression(operand)));
        }
        Ok(facts)
    }

    pub(super) fn enter_nullable_when_arm(
        &mut self,
        subject: Option<WhenSubject>,
        index: usize,
        target: BlockRef,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(WhenSubject::Nullable {
            control,
            owner,
            proof,
        }) = subject
        else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        let Some(proof) = proof.filter(|_| index == 1) else {
            return Ok(());
        };
        let inputs = self.inputs;
        let source = nullable_when::source(inputs, control)?;
        if let Some(symbol) = source.plan.descriptor().stable_symbol() {
            let slot = if source.loan_kind.is_some() {
                self.borrowed.get(&symbol)
            } else {
                self.bindings.get(&symbol)
            };
            if slot != Some(&owner)
                || self
                    .active_views
                    .iter()
                    .any(|view| view.when_scope == Some((control, owner)))
            {
                return Err(error(LoweringErrorKind::MissingFact, span));
            }
            self.active_views.push(View {
                symbol,
                slot: proof,
                target,
                borrowed_source: None,
                when_scope: (!inputs.ordinary_when(control)).then_some((control, owner)),
                loop_depth: self.loops.len(),
            });
        } else {
            // A temporary has no symbol/use witness. End its unused proof, retaining
            // the actual owner until the published full-expression cleanup point.
            self.push(ROp::BorrowEnd { loan: proof }, Vec::new(), span)?;
        }
        Ok(())
    }
}
