//! SPEC-0931：`r?.field` 的 Copyable 字段读取。
//!
//! receiver 只求值一次；`NullBranch` 的非空 edge 经 view 借用读取字段并包成可空结果，
//! null edge 交付 null，两边在 join 汇合。receiver 不被消费，也不在此产生 drop。
//! 不可空 receiver（事实中 receiver 类型即 inner 类型）不分支，按普通字段读取后包成可空。
//! SPEC-0954：可空调用临时值 receiver 先求值为 owned 包装，走同一判空汇合；它不被移出，
//! 汇合后由前端发布的临时值 drop 统一析构（null 边上包装为空，析构不触及载荷）。
use super::*;
use crate::ssa::model::LoanKind;

impl Builder<'_, '_> {
    /// 有安全成员或安全 `.size` 事实时 lowering 该表达式；否则返回 `None` 交给普通路径。
    pub(super) fn safe_member(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let Some(fact) = self.inputs.typed.safe_member(self.unit(expression)) else {
            return self.safe_size(expression, span);
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if fact.receiver().source_unit() != self.inputs.source_unit {
            return Err(invalid());
        }
        // 具名 receiver 只被判空与借用，不被移出：直接使用其绑定（与条件判空一致）。
        let mut receiver = fact.receiver().expression();
        while let (Expression::Group { expression: inner }, _) = self.node(receiver)? {
            receiver = inner;
        }
        let receiver_type = self.c(fact.receiver_type());
        let inner_type = self.c(fact.inner_type());
        let non_null = receiver_type == inner_type;
        let mut projection = None;
        let owner = match self.node(receiver)? {
            _ if self.move_only(receiver_type)
                && let Some((rc_root, _)) = self.inputs.rc_value_access(receiver) =>
            {
                let field = self.rc_payload_loan(rc_root, span)?;
                let loan = field.0;
                projection = Some(field);
                loan
            }
            // 隐式 this 的字段拼写是 Name，须按已绑定的投影身份处理。
            _ if self.move_only(receiver_type)
                && self
                    .inputs
                    .typed
                    .aggregate_projection(self.unit(receiver))
                    .is_some() =>
            {
                let field = self.field_projection_loan(receiver, span)?;
                let loan = field.0;
                projection = Some(field);
                loan
            }
            (Expression::Name, receiver_span) => {
                if non_null && let Some(view) = self.narrowed_view(receiver)? {
                    view
                } else if non_null
                    && !self.move_only(receiver_type)
                    && self
                        .inputs
                        .typed
                        .non_null_use(self.unit(receiver))
                        .is_some()
                {
                    self.name(receiver, receiver_span)?
                } else {
                    self.named_safe_receiver(
                        receiver_span,
                        receiver_type,
                        inner_type,
                        non_null,
                        span,
                    )?
                }
            }
            (Expression::Call { .. }, _) => {
                match self.unread_temporary(fact.receiver().expression(), span)? {
                    Some(owner) => owner,
                    None => return Ok(Some(Lowered::Diverged)),
                }
            }
            _ if !self.move_only(receiver_type) => {
                let source = fact.receiver().expression();
                match self.expression(source)? {
                    Lowered::Value(owner) => owner,
                    Lowered::Diverged => return Ok(Some(Lowered::Diverged)),
                    Lowered::Unit => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        };

        let inner = self.ssa_type(inner_type, span)?;
        let field = self
            .types
            .field_indices
            .get(&(inner_type, fact.field()))
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let field_value = self.ssa_type(self.c(fact.field_type()), span)?;
        let nullable = self.ssa_type(self.c(fact.result_type()), span)?;

        if non_null {
            let value = match self.body.slots[owner.0] {
                EntityType::Loan {
                    kind: LoanKind::Shared,
                    ..
                } => self.read_field_through(owner, inner, field, field_value, span)?,
                EntityType::Loan { .. } | EntityType::Place(_) => return Err(invalid()),
                // owned receiver 只被借用：根 place 上开共享 loan，读完即结束。
                EntityType::Value(_) => {
                    let place =
                        self.value(ROp::RootPlace { owner }, EntityType::Place(inner), span)?;
                    let loan = self.value(
                        ROp::BorrowBegin {
                            place,
                            kind: LoanKind::Shared,
                        },
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            target: inner,
                        },
                        span,
                    )?;
                    let value = self.read_field_through(loan, inner, field, field_value, span)?;
                    self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                    value
                }
            };
            let wrapped = self.wrap_safe_result(value, field_value, nullable, span)?;
            self.receiver_drops(fact.receiver().expression(), projection, span)?;
            return Ok(Some(Lowered::Value(wrapped)));
        }

        let owner = if !non_null
            && !self.move_only(receiver_type)
            && self.is_value_class(inner_type)
            && matches!(self.body.slots[owner.0], EntityType::Loan { .. })
        {
            let target = self.ssa_type(receiver_type, span)?;
            self.value(
                ROp::ReadLoan { loan: owner },
                EntityType::Value(target),
                span,
            )?
        } else {
            owner
        };
        let result = self.body.slot(EntityType::Value(nullable));
        let present = self.body.block();
        let absent = self.body.block();
        let join = self.body.block();
        let view = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(view);
        let (owner, reborrow) = self.shared_test_source(owner, span)?;
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;

        self.enter(present);
        let value = self.read_field_through(view, inner, field, field_value, span)?;
        for loan in [view].into_iter().chain(reborrow) {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        let wrapped = self.wrap_safe_result(value, field_value, nullable, span)?;
        self.push(ROp::Alias { source: wrapped }, vec![result], span)?;
        self.goto(join, span)?;

        self.enter(absent);
        if let Some(loan) = reborrow {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        let null = self.value(
            ROp::NullableNull { nullable },
            EntityType::Value(nullable),
            span,
        )?;
        self.push(ROp::Alias { source: null }, vec![result], span)?;
        self.goto(join, span)?;

        self.enter(join);
        self.receiver_drops(fact.receiver().expression(), projection, span)?;
        Ok(Some(Lowered::Value(result)))
    }

    /// owned 局部使用其绑定；借用形参使用其共享 loan：可空时仅限条件判空已支持的普通 class。
    fn named_safe_receiver(
        &mut self,
        receiver_span: Span,
        receiver_type: UnitTypeId,
        inner_type: UnitTypeId,
        non_null: bool,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let symbol = self.reference(receiver_span)?;
        match self.bindings.get(&symbol) {
            Some(owner) => Ok(*owner),
            None if non_null
                && self.borrowed.get(&symbol).is_some_and(|loan| {
                    matches!(
                        self.body.slots[loan.0],
                        EntityType::Loan {
                            kind: LoanKind::Shared,
                            ..
                        }
                    )
                }) =>
            {
                self.borrowed
                    .get(&symbol)
                    .copied()
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
            }
            None if !self.move_only(receiver_type) => self.copyable_read(symbol, receiver_span),
            None if self.inputs.borrowed_nullable_class_inner(symbol) == Some(inner_type)
                || self.inputs.borrowed_nullable_inline_inner(symbol) == Some(inner_type) =>
            {
                self.borrowed
                    .get(&symbol)
                    .copied()
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))
            }
            None => Err(error(LoweringErrorKind::MissingFact, span)),
        }
    }

    /// 经共享 loan 读取 Copyable 字段：普通类为堆 owner，字段借用经堆 payload；值类为内联聚合。
    pub(super) fn read_field_through(
        &mut self,
        base: Slot,
        inner: SsaTypeId,
        field: usize,
        field_value: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        let heap = matches!(
            self.types.ssa_types.get(inner.index()),
            Some(crate::ssa::model::SsaTypeKind::HeapOwner { .. })
        );
        let field_loan = if heap {
            ROp::SharedHeapFieldLoan { base, field }
        } else {
            ROp::SharedFieldLoan { base, field }
        };
        let loan = self.value(
            field_loan,
            EntityType::Loan {
                kind: LoanKind::Shared,
                target: field_value,
            },
            span,
        )?;
        let value = self.value(ROp::ReadLoan { loan }, EntityType::Value(field_value), span)?;
        self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        Ok(value)
    }

    /// 字段本身可空时结果即字段值；否则包成可空。
    pub(super) fn wrap_safe_result(
        &mut self,
        value: Slot,
        field_value: SsaTypeId,
        nullable: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        if field_value == nullable {
            Ok(value)
        } else if self.types.map_results.contains_key(&nullable) {
            self.wrap_map_result(value, nullable, span)
        } else {
            self.value(
                ROp::NullableWrap {
                    nullable,
                    owner: value,
                },
                EntityType::Value(nullable),
                span,
            )
        }
    }

    /// 求值调用 receiver 并登记临时值；`None` 表示不返回。不经 `required`：其
    /// AfterExpression drop 须推迟到读取完成或两条边汇合之后。
    fn unread_temporary(
        &mut self,
        source: ExpressionId,
        span: Span,
    ) -> Result<Option<Slot>, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let owner = match self.expression_inner(source)? {
            Lowered::Value(owner) => owner,
            Lowered::Diverged => return Ok(None),
            Lowered::Unit => return Err(invalid()),
        };
        self.register_temporary(source, owner)?;
        if self.move_only(self.expression_type(source)?)
            && self.temporaries.get(&self.unit(source)) != Some(&owner)
        {
            return Err(invalid());
        }
        Ok(Some(owner))
    }

    /// 判空汇合后从叶到根归还借用，再消费 receiver、分组与父级读取的最后使用事实。
    fn receiver_drops(
        &mut self,
        mut operand: ExpressionId,
        projection: Option<super::callable::ProjectionLoan>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let mut parents = Vec::new();
        let mut grouped_parent = None;
        if let Some((_, loans, reads)) = projection {
            for loan in loans.into_iter().rev() {
                self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
            }
            if let Some(&parent) = reads.first() {
                let root = self.ungrouped_expr(parent)?;
                if parent != root {
                    let id = self.unit(root);
                    grouped_parent = self.temporaries.get(&id).map(|&slot| (id, slot));
                }
            }
            parents = reads;
        }
        loop {
            self.drops(UnitDropPoint::AfterExpression(self.unit(operand)))?;
            match self.node(operand)? {
                (Expression::Group { expression: inner }, _) => operand = inner,
                _ => break,
            }
        }
        for parent in parents {
            self.drops(UnitDropPoint::AfterExpression(self.unit(parent)))?;
        }
        // 同一临时值在每层分组上都有登记。只有实际根已被清理，才一并移除其别名。
        if let Some((root, owner)) = grouped_parent
            && !self.temporaries.contains_key(&root)
        {
            self.temporaries.retain(|_, slot| *slot != owner);
        }
        Ok(())
    }

    /// SPEC-1405 / SPEC-1407：顺序容器或 Map 的 `r?.size`、`String` 的 `r?.length`/`r?.isEmpty()`、
    /// 以及 `IntRange`/`LongRange` 的 `r?.size` lowering。
    fn safe_size(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        use lang_frontend::type_checking::{BuiltinType, UnitSafeSizeKind};
        let Some(fact) = self.inputs.typed.safe_size(self.unit(expression)) else {
            return Ok(None);
        };
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if fact.receiver().source_unit() != self.inputs.source_unit {
            return Err(invalid());
        }
        let mut receiver = fact.receiver().expression();
        while let (Expression::Group { expression: inner }, _) = self.node(receiver)? {
            receiver = inner;
        }
        let mut projection = None;
        let owner = if let Some((rc_root, _)) = self.inputs.rc_value_access(receiver) {
            let field = self.rc_payload_loan(rc_root, span)?;
            let loan = field.0;
            projection = Some(field);
            loan
        } else if self.inputs.is_field_projection(receiver) {
            // SPEC-1525：字段（含裸写的 `this` 字段）就地借用，汇合后归还。
            let field = self.field_projection_loan(receiver, span)?;
            let loan = field.0;
            projection = Some(field);
            loan
        } else if let (Expression::Name, receiver_span) = self.node(receiver)? {
            let symbol = self.reference(receiver_span)?;
            self.borrowed
                .get(&symbol)
                .or_else(|| self.bindings.get(&symbol))
                .copied()
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?
        } else if self.inputs.temporary_receiver(fact.receiver(), receiver) {
            match self.unread_temporary(fact.receiver().expression(), span)? {
                Some(owner) => owner,
                None => return Ok(Some(Lowered::Diverged)),
            }
        } else {
            return Err(invalid());
        };
        let receiver_type = self.c(fact.receiver_type());
        let inner_type = self.c(fact.inner_type());
        let non_null = receiver_type == inner_type;
        let inner = self.ssa_type(inner_type, span)?;
        let nullable = self.ssa_type(self.c(fact.result_type()), span)?;
        let int_ty = self.ssa_type(
            self.inputs
                .typed
                .types()
                .builtin(BuiltinType::Int)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
            span,
        )?;
        let bool_ty = self.ssa_type(
            self.inputs
                .typed
                .types()
                .builtin(BuiltinType::Boolean)
                .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
            span,
        )?;
        let scalar_ty = match fact.kind() {
            UnitSafeSizeKind::StringIsEmpty => bool_ty,
            UnitSafeSizeKind::IntegerRange(BuiltinType::LongRange) => self.ssa_type(
                self.inputs
                    .typed
                    .types()
                    .builtin(BuiltinType::Long)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?,
                span,
            )?,
            _ => int_ty,
        };
        let owner = if !non_null
            && matches!(fact.kind(), UnitSafeSizeKind::IntegerRange(_))
            && matches!(self.body.slots[owner.0], EntityType::Loan { .. })
        {
            let target = self.ssa_type(receiver_type, span)?;
            self.value(
                ROp::ReadLoan { loan: owner },
                EntityType::Value(target),
                span,
            )?
        } else {
            owner
        };
        if non_null {
            let value = self.emit_safe_size_value(
                fact.kind(),
                owner,
                inner,
                int_ty,
                bool_ty,
                scalar_ty,
                span,
            )?;
            let wrapped = self.wrap_safe_result(value, scalar_ty, nullable, span)?;
            self.receiver_drops(fact.receiver().expression(), projection, span)?;
            return Ok(Some(Lowered::Value(wrapped)));
        }
        let result = self.body.slot(EntityType::Value(nullable));
        let present = self.body.block();
        let absent = self.body.block();
        let join = self.body.block();
        let view = self.body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: inner,
        });
        self.body.blocks[present.0].view = Some(view);
        let (owner, reborrow) = self.shared_test_source(owner, span)?;
        self.terminate(
            RTerm::NullBranch {
                owner,
                when_null: absent,
                when_non_null: present,
            },
            span,
        )?;
        self.enter(present);
        let value =
            self.emit_safe_size_value(fact.kind(), view, inner, int_ty, bool_ty, scalar_ty, span)?;
        self.push(ROp::BorrowEnd { loan: view }, Vec::new(), span)?;
        let wrapped = self.wrap_safe_result(value, scalar_ty, nullable, span)?;
        self.push(ROp::Alias { source: wrapped }, vec![result], span)?;
        self.goto(join, span)?;
        self.enter(absent);
        let null = self.value(
            ROp::NullableNull { nullable },
            EntityType::Value(nullable),
            span,
        )?;
        self.push(ROp::Alias { source: null }, vec![result], span)?;
        self.goto(join, span)?;
        self.enter(join);
        if let Some(loan) = reborrow {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.receiver_drops(fact.receiver().expression(), projection, span)?;
        Ok(Some(Lowered::Value(result)))
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_safe_size_value(
        &mut self,
        kind: lang_frontend::type_checking::UnitSafeSizeKind,
        source: Slot,
        inner: SsaTypeId,
        int_ty: SsaTypeId,
        bool_ty: SsaTypeId,
        scalar_ty: SsaTypeId,
        span: Span,
    ) -> Result<Slot, LoweringError> {
        use lang_frontend::type_checking::UnitSafeSizeKind;
        match kind {
            UnitSafeSizeKind::Container(_) => self.value(
                ROp::ContainerLength { owner: source },
                EntityType::Value(int_ty),
                span,
            ),
            UnitSafeSizeKind::Map => self.value(
                ROp::MapSize { owner: source },
                EntityType::Value(int_ty),
                span,
            ),
            UnitSafeSizeKind::StringLength | UnitSafeSizeKind::StringIsEmpty => {
                let (loan, temp_borrow) = match self.body.slots[source.0] {
                    EntityType::Loan { .. } => (source, false),
                    EntityType::Value(_) => {
                        let place = self.value(
                            ROp::RootPlace { owner: source },
                            EntityType::Place(inner),
                            span,
                        )?;
                        let loan = self.value(
                            ROp::BorrowBegin {
                                place,
                                kind: LoanKind::Shared,
                            },
                            EntityType::Loan {
                                kind: LoanKind::Shared,
                                target: inner,
                            },
                            span,
                        )?;
                        (loan, true)
                    }
                    EntityType::Place(_) => {
                        return Err(error(LoweringErrorKind::InvalidModel, span));
                    }
                };
                let byte_len = self.value(
                    ROp::StringByteLength { source: loan },
                    EntityType::Value(int_ty),
                    span,
                )?;
                if temp_borrow {
                    self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
                }
                if kind == UnitSafeSizeKind::StringIsEmpty {
                    let zero = self.value(
                        ROp::Constant(crate::ssa::model::ScalarConstant::Integer(0)),
                        EntityType::Value(int_ty),
                        span,
                    )?;
                    self.value(
                        ROp::Compare {
                            operator: crate::ssa::model::ComparisonOperator::Equal,
                            left: byte_len,
                            right: zero,
                        },
                        EntityType::Value(bool_ty),
                        span,
                    )
                } else {
                    Ok(byte_len)
                }
            }
            UnitSafeSizeKind::IntegerRange(_) => {
                let range = match self.body.slots[source.0] {
                    EntityType::Value(_) => source,
                    EntityType::Loan { .. } => self.value(
                        ROp::ReadLoan { loan: source },
                        EntityType::Value(inner),
                        span,
                    )?,
                    EntityType::Place(_) => {
                        return Err(error(LoweringErrorKind::InvalidModel, span));
                    }
                };
                self.value(
                    ROp::IntegerRangeSize { range },
                    EntityType::Value(scalar_ty),
                    span,
                )
            }
        }
    }
}
