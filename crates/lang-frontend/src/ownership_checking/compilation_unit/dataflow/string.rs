use super::{
    AccessKind, ActiveLoan, ActiveLoanOwner, ActiveLoanTarget, Checker, ExpressionUse, Flows,
    OwnershipCheckingError, State,
};
use crate::{
    ast::ExpressionId,
    ownership_checking::{LoanKind, UnitLoanFact, UnitLoanTarget},
    parser::{BinaryOperator, Expression, LiteralKind},
    type_checking::{
        BuiltinType, Copyability, IntrinsicTypeConstructor, NominalKind, ParameterMode,
        UnitAggregateProjectionKind, UnitAggregateProjectionReceiver,
        UnitStringOperationDescriptor, UnitTypeKind,
    },
};
impl Checker<'_> {
    pub(super) fn check_string_operation(
        &mut self,
        descriptor: UnitStringOperationDescriptor,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        self.check_shared_receiver_read(descriptor.expression(), descriptor.receiver(), state)
    }

    pub(super) fn uses_string_binary_operands(
        &self,
        left: ExpressionId,
        operator: BinaryOperator,
        right: ExpressionId,
    ) -> bool {
        let eq = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
        // SPEC-0962：String 排序与 `==`/`+` 一样只读取两侧 String，不移动。
        let ordering = matches!(
            operator,
            BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual
        );
        if !eq && !ordering && operator != BinaryOperator::Add {
            return false;
        }
        let operand = |mut id| {
            let original = self.unit_expression(id);
            loop {
                match self.parsed.ast().expressions().get(id).ok()?.payload() {
                    Expression::Group { expression } => id = *expression,
                    Expression::Literal(LiteralKind::Null) => return None,
                    _ => break,
                }
            }
            self.typed
                .expression_type(original)
                .and_then(|ty| self.typed.types().get(ty))
        };
        // 与 `null` 字面量比较不是两侧借用，由 `drop_nullable_comparison_temporary` 清理。
        if eq
            && operand(left).is_some()
            && operand(right).is_some()
            && self.is_move_only_value(left)
            && (self.is_move_only_value(right)
                // 右侧整体发散（`v == return …`）：左侧临时值仍由提前退出的出口清理。
                || operand(right) == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)))
        {
            return true;
        }
        let string = |kind: Option<&UnitTypeKind>| match kind {
            Some(UnitTypeKind::Builtin(BuiltinType::String)) => true,
            Some(UnitTypeKind::Nullable(inner)) if eq => {
                self.typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(BuiltinType::String))
            }
            _ => false,
        };
        let (left, right) = (operand(left), operand(right));
        // A generic nullable can acquire MoveOnly string storage at instantiation.
        // Plan cleanup in the template before the backend chooses that representation.
        let nullable_text_or_generic = |kind: Option<&UnitTypeKind>| {
            matches!(kind, Some(UnitTypeKind::Nullable(inner))
                if matches!(self.typed.types().get(*inner),
                    Some(UnitTypeKind::Builtin(BuiltinType::String) | UnitTypeKind::TypeParameter(_) | UnitTypeKind::StaticSelf(_))))
        };
        string(left)
            && (string(right) || eq && right == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing)))
            || eq
                && ((nullable_text_or_generic(left)
                    && self.is_nullable_builtin(right, BuiltinType::Nothing))
                    || (self.is_nullable_builtin(left, BuiltinType::Nothing)
                        && nullable_text_or_generic(right)))
    }

    /// 非 Copyable 值的比较只读取两侧，左侧须保持可用直到右侧求值结束（Guide 10）。
    /// 类型参数可能实例化为 MoveOnly，在模板里同样按需要保护处理。
    /// 与 `null` 比较时右侧没有可移动左侧的求值，沿用原有判空路径。
    pub(super) fn is_nominal_comparison(&self, binary: ExpressionId, left: ExpressionId) -> bool {
        let Ok(node) = self.parsed.ast().expressions().get(binary) else {
            return false;
        };
        let Expression::Binary {
            operator:
                BinaryOperator::Equal
                | BinaryOperator::NotEqual
                | BinaryOperator::Less
                | BinaryOperator::LessEqual
                | BinaryOperator::Greater
                | BinaryOperator::GreaterEqual,
            right,
            ..
        } = node.payload()
        else {
            return false;
        };
        !self.is_null_only_expression(*right) && self.needs_read_protection(left)
    }

    /// Copyable 值读取后已是独立副本；其余值在后续表达式求值期间仍是原 owner。
    fn needs_read_protection(&self, expression: ExpressionId) -> bool {
        self.typed
            .expression_type(self.unit_expression(expression))
            .is_some_and(|ty| {
                matches!(
                    self.typed.copyability(ty),
                    Copyability::MoveOnly | Copyability::Unknown
                )
            })
    }

    /// `when` 主体只求值一次，候选不得移动或改写它（Guide 06）。
    pub(super) fn when_subject_loan(
        &self,
        control: ExpressionId,
        subject: ExpressionId,
        state: &State,
    ) -> Result<Option<ActiveLoan>, OwnershipCheckingError> {
        if !self.needs_read_protection(subject) {
            return Ok(None);
        }
        // `rc.value.name`：文本由 Rc 句柄保活，条件求值期间不得移动句柄。
        let place = match self.place(subject)? {
            Some(place) => place,
            None => match self.string_binary_field_target(subject)? {
                Some(UnitLoanTarget::Place(place)) => place,
                _ => return Ok(None),
            },
        };
        Ok(Some(ActiveLoan {
            owner: ActiveLoanOwner::WhenSubject(self.unit_expression(control)),
            target: ActiveLoanTarget::Place(self.canonical_borrow_place(&place, state)),
            kind: LoanKind::Shared,
            reserved: false,
            origin: self.parsed.ast().expressions().get(subject)?.span(),
        }))
    }

    /// MoveOnly 值类、枚举、`Box`、顺序容器或类型参数（含可空）的 `==` 与 String 一样只借用两侧：
    /// 左侧须活到右侧求值结束，右侧提前退出时也由该出口清理。
    pub(super) fn is_move_only_value(&self, expression: ExpressionId) -> bool {
        let types = self.typed.types();
        let Some(ty) = self.typed.expression_type(self.unit_expression(expression)) else {
            return false;
        };
        let value = match types.get(ty) {
            Some(UnitTypeKind::Nullable(inner)) => *inner,
            _ => ty,
        };
        self.typed.copyability(ty) == Copyability::MoveOnly
            && match types.get(value) {
                Some(UnitTypeKind::Nominal { declaration, .. }) => self
                    .typed
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|signature| signature.nominal())
                    .is_some_and(|nominal| {
                        matches!(
                            nominal.kind(),
                            NominalKind::ValueClass | NominalKind::EnumClass
                        )
                    }),
                Some(UnitTypeKind::Intrinsic { constructor, .. }) => matches!(
                    constructor,
                    IntrinsicTypeConstructor::Box
                        | IntrinsicTypeConstructor::Array
                        | IntrinsicTypeConstructor::List
                        | IntrinsicTypeConstructor::MutableList
                ),
                Some(UnitTypeKind::TypeParameter(_) | UnitTypeKind::StaticSelf(_)) => true,
                _ => false,
            }
    }

    /// 恒为 `null` 的操作数没有需要保护或析构的 owner；上下文可能把字面量定型为 `String?`。
    pub(super) fn is_null_only_expression(&self, expression: ExpressionId) -> bool {
        let mut leaf = expression;
        while let Ok(Expression::Group { expression }) = self
            .parsed
            .ast()
            .expressions()
            .get(leaf)
            .map(|node| node.payload())
        {
            leaf = *expression;
        }
        if matches!(
            self.parsed
                .ast()
                .expressions()
                .get(leaf)
                .map(|node| node.payload()),
            Ok(Expression::Literal(LiteralKind::Null))
        ) {
            return true;
        }
        let kind = self
            .typed
            .expression_type(self.unit_expression(expression))
            .and_then(|ty| self.typed.types().get(ty));
        self.is_nullable_builtin(kind, BuiltinType::Nothing)
    }

    fn is_nullable_builtin(&self, kind: Option<&UnitTypeKind>, builtin: BuiltinType) -> bool {
        matches!(kind, Some(UnitTypeKind::Nullable(inner))
            if self.typed.types().get(*inner) == Some(&UnitTypeKind::Builtin(builtin)))
    }

    pub(super) fn check_binary_read(
        &mut self,
        binary: ExpressionId,
        left: ExpressionId,
        right: ExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        let before = self.diagnostics.len();
        let left_result = self.compared_borrow_result(binary, left)?;
        let right_result = self.compared_borrow_result(binary, right)?;
        // 只因另一侧是借用结果才走到这里的 Copyable 左值，读取后已是独立副本。
        let left_element = left_result.is_some()
            || self.is_binary_element_read(left)?
            || (right_result.is_some() && !self.needs_read_protection(left));
        let mut flows = if let Some(call) = left_result {
            self.chain_borrow_result(Flows::next(state), binary, left, call)?
        } else if self.is_binary_element_read(left)? {
            self.chain_element_read(Flows::next(state), binary, left)?
        } else {
            self.check_expression(left, state, ExpressionUse::Read)?
        };
        let owner = ActiveLoanOwner::BinaryRead(self.unit_expression(binary));
        if !left_element
            && let Some(next) = flows.next.as_mut()
            && self.diagnostics.len() == before
            && !self.is_null_only_expression(left)
        {
            let (field, target) = match self.string_binary_field_target(left)? {
                Some(UnitLoanTarget::Place(place)) => (true, Some(place)),
                Some(UnitLoanTarget::This(receiver)) => {
                    let span = self.parsed.ast().expressions().get(left)?.span();
                    if self.ensure_this_available_at(span, None, next)?
                        && self.access_this_at(AccessKind::SharedLoan, span, None, next)?
                    {
                        self.publish_string_binary_field_loan(
                            binary,
                            left,
                            UnitLoanTarget::This(receiver),
                        )?;
                        next.loans.push(ActiveLoan {
                            owner,
                            target: ActiveLoanTarget::This,
                            kind: LoanKind::Shared,
                            reserved: false,
                            origin: span,
                        });
                    }
                    (false, None)
                }
                Some(field) => {
                    self.publish_string_binary_field_loan(binary, left, field)?;
                    (false, None)
                }
                None => (
                    false,
                    self.place(left)?.filter(|place| {
                        place.is_root() || self.is_nominal_comparison(binary, left)
                    }),
                ),
            };
            if let Some(place) = target {
                // The operator reads the completed left operand after evaluating the right.
                let target = self.canonical_borrow_place(&place, next);
                if field {
                    self.publish_string_binary_field_loan(
                        binary,
                        left,
                        UnitLoanTarget::Place(target.clone()),
                    )?;
                }
                next.loans.push(ActiveLoan {
                    owner,
                    target: ActiveLoanTarget::Place(target),
                    kind: LoanKind::Shared,
                    reserved: false,
                    origin: self.parsed.ast().expressions().get(left)?.span(),
                });
            }
        }
        if let Some(call) = right_result {
            let mut flows = self.chain_borrow_result(flows, binary, right, call)?;
            self.end_held_reads(binary, &mut flows);
            return Ok(flows);
        }
        let mut flows = if self.is_binary_element_read(right)? {
            self.chain_element_read(flows, binary, right)?
        } else {
            self.chain_expression(flows, right, ExpressionUse::Read)?
        };
        if let Some(next) = flows.next.as_mut()
            && self.diagnostics.len() == before
            && let Some(target) = self.string_binary_field_target(right)?
        {
            let target = match target {
                UnitLoanTarget::Place(place) => {
                    UnitLoanTarget::Place(self.canonical_borrow_place(&place, next))
                }
                other => other,
            };
            let available = if matches!(target, UnitLoanTarget::This(_)) {
                let span = self.parsed.ast().expressions().get(right)?.span();
                self.ensure_this_available_at(span, None, next)?
                    && self.access_this_at(AccessKind::SharedLoan, span, None, next)?
            } else {
                true
            };
            if available {
                self.publish_string_binary_field_loan(binary, right, target)?;
            }
        }
        self.end_held_reads(binary, &mut flows);
        Ok(flows)
    }

    /// 二元运算就地借用的字段：String（含可空），或 `==` 按借用比较的其他 MoveOnly 字段。
    pub(super) fn string_binary_field_target(
        &self,
        mut operand: ExpressionId,
    ) -> Result<Option<UnitLoanTarget>, OwnershipCheckingError> {
        while let Expression::Group { expression } =
            self.parsed.ast().expressions().get(operand)?.payload()
        {
            operand = *expression;
        }
        let id = self.unit_expression(operand);
        if let Some(rc) = self
            .typed
            .rc_operation(id)
            .filter(|op| op.kind() == crate::type_checking::RcOperationKind::Value)
            && rc.receiver().source_unit() == self.source_unit
        {
            let payload_kind = self.typed.types().get(rc.payload_type());
            let nullable = self.is_nullable_builtin(payload_kind, BuiltinType::String);
            if (nullable
                || payload_kind == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                || self.is_move_only_value(operand))
                && let Some(place) = self
                    .place(rc.receiver().expression())?
                    .filter(|place| place.is_root())
            {
                return Ok(Some(UnitLoanTarget::Place(place)));
            }
            return Ok(None);
        }
        let Some(projection) = self.typed.aggregate_projection(id) else {
            return Ok(None);
        };
        let kind = self.typed.types().get(projection.ty());
        let nullable = self.is_nullable_builtin(kind, BuiltinType::String);
        if projection.kind() != UnitAggregateProjectionKind::Field
            || !(nullable
                || kind == Some(&UnitTypeKind::Builtin(BuiltinType::String))
                || self.is_move_only_value(operand))
        {
            return Ok(None);
        }
        // A bare case payload has an implicit shared receiver, not a local
        // place. Use the actual receiver declaration for the read contract.
        if let UnitAggregateProjectionReceiver::This(owner) = projection.receiver()
            && let Some(receiver) = self.current_receiver
            && receiver.owner == owner
            && receiver.mode == ParameterMode::Borrow
            && self.typed.copyability(receiver.ty) == Copyability::MoveOnly
            && self
                .typed
                .signatures()
                .declaration(owner)
                .and_then(|signature| signature.nominal())
                .is_some_and(|signature| signature.kind() == NominalKind::EnumClass)
        {
            return Ok(Some(UnitLoanTarget::This(owner)));
        }
        if let Some(place) = self
            .place(operand)?
            .filter(|place| place.element().is_none())
        {
            return Ok(Some(UnitLoanTarget::Place(place)));
        }
        // `rc.value.field`：Rc 载荷是共享托管而非 owned place；与 Borrow 实参一致，
        // 借用落在命名 Rc 句柄本身，读取期间句柄不可被移动或替换。
        if let Some(receiver) = self.rc_value_receiver(operand)?
            && let Some(place) = self.place(receiver)?.filter(|place| place.is_root())
        {
            return Ok(Some(UnitLoanTarget::Place(place)));
        }
        // `mk().name`：运算只借用字段，临时父对象保留到运算完成。
        if let Some(parent) = self.temporary_field_owner(operand)? {
            let mut parent = parent.expression();
            while let Expression::Group { expression } =
                self.parsed.ast().expressions().get(parent)?.payload()
            {
                parent = *expression;
            }
            return Ok(Some(UnitLoanTarget::Temporary(
                self.unit_expression(parent),
            )));
        }
        Ok(None)
    }

    fn publish_string_binary_field_loan(
        &mut self,
        binary: ExpressionId,
        operand: ExpressionId,
        target: UnitLoanTarget,
    ) -> Result<(), OwnershipCheckingError> {
        self.push_loan(UnitLoanFact::new(
            self.unit_expression(binary),
            self.unit_expression(operand),
            target,
            LoanKind::Shared,
            self.parsed.ast().expressions().get(operand)?.span(),
            self.parsed.ast().expressions().get(binary)?.span(),
            None,
        ))?;
        Ok(())
    }

    /// 发布同步读取的短 shared loan，复用 receiver 的既有 owner 身份。
    pub(super) fn check_shared_receiver_read(
        &mut self,
        expression: crate::type_checking::UnitExpressionId,
        receiver: crate::type_checking::UnitExpressionId,
        state: State,
    ) -> Result<Flows, OwnershipCheckingError> {
        if receiver.source_unit() != self.source_unit {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.source_unit.index(),
                expression: receiver.expression().index(),
            });
        }
        let before = self.diagnostics.len();
        let mut flows = self.check_expression(
            receiver.expression(),
            state,
            ExpressionUse::Place {
                parameter_span: None,
            },
        )?;
        let Some(state) = flows.next.as_mut() else {
            return Ok(flows);
        };
        if self.diagnostics.len() != before {
            return Ok(flows);
        }
        let span = self
            .parsed
            .ast()
            .expressions()
            .get(receiver.expression())?
            .span();
        let target = if let Some(place) = self.loan_place(receiver.expression())? {
            if !self.access_place(&place, AccessKind::SharedLoan, span, None, state)? {
                return Ok(flows);
            }
            UnitLoanTarget::Place(place)
        } else if self.projects_into_element(receiver.expression())? {
            self.emit_borrow_binding_diagnostic(
                crate::diagnostic::codes::UNSUPPORTED_BORROW_FLOW,
                "borrowing a field of a container element without a named owner is not yet supported",
                span,
            )?;
            return Ok(flows);
        } else if let Some(owner) = self
            .temporary_projection_owner(receiver.expression())?
            .or(self.temporary_expression_origin(receiver.expression())?)
        {
            UnitLoanTarget::Temporary(owner)
        } else {
            return Err(OwnershipCheckingError::InvalidUnitArgumentPlace {
                source_unit: self.source_unit.index(),
                expression: receiver.expression().index(),
            });
        };
        self.push_loan(UnitLoanFact::new(
            expression,
            receiver,
            target,
            LoanKind::Shared,
            span,
            self.parsed
                .ast()
                .expressions()
                .get(expression.expression())?
                .span(),
            None,
        ))?;
        Ok(flows)
    }
}
