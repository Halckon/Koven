//! SPEC-1393：在一次共享借用内读取字段的空标记与 case 标签，再归还借用。
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::UnitDropPoint,
    parser::{BinaryOperator, Expression, WhenCondition},
    source::Span,
    type_checking::{BuiltinType, UnitTypeId},
};

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error, is_null_literal},
    model::{EntityType, LoanKind, ScalarConstant},
    refine::{
        body::{BlockRef, ROp, RTerm, Slot},
        tested_field::TestedField,
    },
};

/// 已读出的标记；两者都是 Copyable 值，不再依赖字段的所有者。
#[derive(Clone, Copy)]
pub(super) struct FieldTest {
    root: Option<UnitTypeId>,
    is_null: Option<Slot>,
    tag: Option<Slot>,
}

impl Builder<'_, '_> {
    /// 就地借用字段或容器元素并执行 `read`；借用归还后才处理读取完成时的析构。
    /// 元素地址求值离开当前路径时返回 `None`。
    fn with_field_loan<T>(
        &mut self,
        operand: ExpressionId,
        span: Span,
        read: impl FnOnce(&mut Self, Slot) -> Result<T, LoweringError>,
    ) -> Result<Option<T>, LoweringError> {
        let (source, loans, receivers) =
            if let Some(element) = self.inputs.move_only_element(operand) {
                let Some(loan) = self.element_loan(&element, span)? else {
                    return Ok(None);
                };
                loan
            } else if let Some(access) = self.box_value_access(operand) {
                self.box_value_call_loan(access, span)?
            } else if let Some((root, _)) = self.inputs.rc_value_access(operand) {
                self.rc_payload_loan(root, span)?
            } else {
                let field = self.ungrouped_expr(operand)?;
                self.field_projection_loan(field, span)?
            };
        let value = read(self, source)?;
        for loan in loans.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        for read in receivers {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        self.finish_tested_read(operand)?;
        Ok(Some(value))
    }

    /// `p == null`，`p` 没有非空证明：共享借用绑定，读出空标记后立即归还。
    pub(super) fn unproven_null_comparison(
        &mut self,
        expression: ExpressionId,
        (symbol, operand): (UnitSymbolId, ExpressionId),
        operator: BinaryOperator,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let (source, loan) = if let Some(&source) = self.borrowed.get(&symbol) {
            self.shared_test_source(source, span)?
        } else {
            let owner = *self
                .bindings
                .get(&symbol)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
            let lent = self.lend(owner, LoanKind::Shared, span)?.loan;
            (lent, Some(lent))
        };
        let mut result = self.typed_value(ROp::NullableLoanIsNull { source }, expression)?;
        if let Some(loan) = loan {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.finish_tested_read(operand)?;
        self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
        if operator == BinaryOperator::NotEqual {
            result = self.typed_value(ROp::BooleanNot { operand: result }, expression)?;
        }
        Ok(Lowered::Value(result))
    }

    /// 被判定的操作数读取完成；由内到外处理各层括号处的析构。
    pub(super) fn finish_tested_read(
        &mut self,
        operand: ExpressionId,
    ) -> Result<(), LoweringError> {
        let mut reads = vec![operand];
        let mut grouped = operand;
        while let (Expression::Group { expression: inner }, _) = self.node(grouped)? {
            grouped = inner;
            reads.push(grouped);
        }
        for read in reads.into_iter().rev() {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        Ok(())
    }

    /// `h.next == null`：只读取字段的空标记。
    pub(super) fn field_null_comparison(
        &mut self,
        expression: ExpressionId,
        operand: ExpressionId,
        operator: BinaryOperator,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        if !self
            .inputs
            .tested_field(operand)
            .is_some_and(|field| field.nullable)
        {
            return Ok(None);
        }
        let Some(mut result) = self.with_field_loan(operand, span, |builder, source| {
            builder.typed_value(ROp::NullableLoanIsNull { source }, expression)
        })?
        else {
            return Ok(Some(Lowered::Diverged));
        };
        self.drops(UnitDropPoint::AfterBinaryOperands(self.unit(expression)))?;
        if operator == BinaryOperator::NotEqual {
            result = self.typed_value(ROp::BooleanNot { operand: result }, expression)?;
        }
        Ok(Some(Lowered::Value(result)))
    }

    /// 读出 `when` 主体或 `is` 操作数的全部标记，主体只求值这一次。
    pub(super) fn field_test(
        &mut self,
        operand: ExpressionId,
        field: TestedField,
        span: Span,
    ) -> Result<Option<FieldTest>, LoweringError> {
        let integer = if field.root.is_some() {
            Some(
                self.inputs
                    .typed
                    .types()
                    .builtin(BuiltinType::Int)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
                    .and_then(|ty| self.ssa_type(ty, span))
                    .map(EntityType::Value)?,
            )
        } else {
            None
        };
        let boolean = EntityType::Value(self.boolean_type(span)?);
        let root = field.root;
        if !self.move_only(field.ty) {
            // Copyable 字段按值读出，临时父对象随这次读取析构；标记取自复制出的值。
            let Some(owner) = self.required(operand)? else {
                return Ok(None);
            };
            return self
                .copied_field_test(owner, field, (integer, boolean), span)
                .map(Some);
        }
        self.with_field_loan(operand, span, |builder, source| {
            if !field.nullable {
                let integer = integer.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let tag =
                    builder.value(ROp::TaggedDiscriminant { owner: source }, integer, span)?;
                return Ok(FieldTest {
                    root,
                    is_null: None,
                    tag: Some(tag),
                });
            }
            let is_null = builder.value(ROp::NullableLoanIsNull { source }, boolean, span)?;
            let tag = match (root, integer) {
                (Some(root), Some(integer)) => {
                    Some(builder.nullable_field_tag(source, root, integer, span)?)
                }
                _ => None,
            };
            Ok(FieldTest {
                root,
                is_null: Some(is_null),
                tag,
            })
        })
    }

    /// 从复制出的可空值读出空标记与 case 标签；空值的标签同样是 `-1`。
    fn copied_field_test(
        &mut self,
        owner: Slot,
        field: TestedField,
        (integer, boolean): (Option<EntityType>, EntityType),
        span: Span,
    ) -> Result<FieldTest, LoweringError> {
        let inner = self.ssa_type(field.value, span)?;
        let is_null = self.body.slot(boolean);
        let tag = integer.map(|integer| (integer, self.body.slot(integer)));
        let [absent, join] = [self.body.block(), self.body.block()];
        let payload = self.unwrap_copyable_nullable(owner, inner, absent, span)?;
        for null in [false, true] {
            if null {
                self.block = Some(absent);
            }
            let known = self.value(ROp::Constant(ScalarConstant::Boolean(null)), boolean, span)?;
            self.push(ROp::Alias { source: known }, vec![is_null], span)?;
            if let Some((integer, tag)) = tag {
                let case = if null {
                    ROp::Constant(ScalarConstant::Integer(-1))
                } else {
                    ROp::TaggedDiscriminant { owner: payload }
                };
                let case = self.value(case, integer, span)?;
                self.push(ROp::Alias { source: case }, vec![tag], span)?;
            }
            self.goto(join, span)?;
        }
        self.block = Some(join);
        Ok(FieldTest {
            root: field.root,
            is_null: Some(is_null),
            tag: tag.map(|(_, tag)| tag),
        })
    }

    /// 空值没有 case：标签取 `-1`，不与任何 case 相等，`!is C` 对空值因此成立。
    fn nullable_field_tag(
        &mut self,
        source: Slot,
        root: UnitTypeId,
        integer: EntityType,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let tag = self.body.slot(integer);
        let payload = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: self.ssa_type(root, span)?,
        });
        let [present, absent, join] = [self.body.block(), self.body.block(), self.body.block()];
        self.body.blocks[present.0].view = Some(payload);
        self.terminate(
            RTerm::NullBranch {
                owner: source,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        self.block = Some(present);
        let case = self.value(ROp::TaggedDiscriminant { owner: payload }, integer, span)?;
        self.push(ROp::BorrowEnd { loan: payload }, Vec::new(), span)?;
        self.push(ROp::Alias { source: case }, vec![tag], span)?;
        self.goto(join, span)?;
        self.block = Some(absent);
        let none = self.value(ROp::Constant(ScalarConstant::Integer(-1)), integer, span)?;
        self.push(ROp::Alias { source: none }, vec![tag], span)?;
        self.goto(join, span)?;
        self.block = Some(join);
        Ok(tag)
    }

    /// 以已读出的标记判定一个 `null` 或 `is` 条件，并分派到两条出边。
    pub(super) fn field_test_condition(
        &mut self,
        test: FieldTest,
        condition: &WhenCondition,
        (matched, next): (BlockRef, BlockRef),
        span: Span,
    ) -> Result<(), LoweringError> {
        let condition = match (condition, test) {
            (
                WhenCondition::Expression(value),
                FieldTest {
                    is_null: Some(is_null),
                    ..
                },
            ) if is_null_literal(self.inputs.parsed, *value) => is_null,
            (
                WhenCondition::Expression(value),
                FieldTest {
                    root: Some(root),
                    tag: Some(tag),
                    ..
                },
            ) => {
                let variant = self.case_value_variant(root, *value, span)?;
                self.variant_tag_test(tag, variant, false, span)?
            }
            (
                WhenCondition::TypeTest {
                    negated, type_ref, ..
                },
                FieldTest {
                    root: Some(root),
                    tag: Some(tag),
                    ..
                },
            ) => {
                let variant = self.type_test_variant(root, *type_ref, span)?;
                self.variant_tag_test(tag, variant, *negated, span)?
            }
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        self.terminate(
            RTerm::Branch {
                condition,
                when_true: matched,
                when_false: next,
            },
            span,
        )
    }

    /// `h.e is C` / `!is C`。
    pub(super) fn field_type_test(
        &mut self,
        operand: ExpressionId,
        type_ref: lang_frontend::ast::TypeRefId,
        negated: bool,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let Some(field) = self.inputs.tested_case_operand(operand) else {
            return Ok(None);
        };
        let Some(test) = self.field_test(operand, field, span)? else {
            return Ok(Some(Lowered::Diverged));
        };
        let (Some(root), Some(tag)) = (test.root, test.tag) else {
            return Err(error(LoweringErrorKind::MissingFact, span));
        };
        let variant = self.type_test_variant(root, type_ref, span)?;
        self.variant_tag_test(tag, variant, negated, span)
            .map(|value| Some(Lowered::Value(value)))
    }
}
