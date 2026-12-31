//! Source-qualified shared field operands for Refine operations.

use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{
        LoanKind, OwnershipBindingKind, UnitDropTarget, UnitIterationOwnershipPlan,
        UnitIterationSourceAccess, UnitLoanTarget, UnitReceiverOwnershipKind,
        UnitReceiverOwnershipTarget,
    },
    parser::{BinaryOperator, Expression},
    type_checking::{
        BuiltinType, Copyability, ExpressionCategory, NominalKind, ParameterMode,
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitCallReceiverOrigin, UnitExpressionId, UnitTypeKind,
    },
};

use super::{RefineBody, RefineInputs};

impl RefineInputs<'_> {
    /// An evaluated String fragment borrowing one field through a chain of class or
    /// value-class places. An Inout owner is reborrowed as shared for the fragment only.
    pub(super) fn interpolated_class_string_field(&self, operand: UnitExpressionId) -> bool {
        self.interpolated_class_string_field_inner(operand)
            .is_some()
    }

    fn interpolated_class_string_field_inner(&self, operand: UnitExpressionId) -> Option<()> {
        if operand.source_unit() != self.source_unit
            || self.owned.interpolation_operand_completes(operand) != Some(true)
        {
            return None;
        }
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let arg = UnitExpressionId::new(self.source_unit, ungroup(operand.expression())?);
        let projection = self.typed.aggregate_projection(arg)?;
        let ty = self.concrete(projection.ty())?;
        if projection.expression() != arg
            || projection.kind() != UnitAggregateProjectionKind::Field
            || self.concrete(self.typed.expression_type(arg)?) != Some(ty)
            || self.typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        {
            return None;
        }
        self.shared_nominal_field(projection)
    }

    /// 从当前接收者或可读的具名所有者出发，逐层核对 `owner.f1.f2` 的字段所有者。
    /// 根名称可以是判空收窄后的可空绑定，视图是否仍然有效由准入检查器确认。
    fn shared_nominal_field(&self, projection: UnitAggregateProjectionDescriptor) -> Option<()> {
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let parent = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => {
                self.receiver
                    .filter(|receiver| {
                        receiver.owner == declaration && receiver.mode != ParameterMode::Value
                    })?
                    .ty
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.source_unit {
                    return None;
                }
                let root = ungroup(receiver.expression())?;
                let root_id = UnitExpressionId::new(self.source_unit, root);
                let narrowed = self
                    .typed
                    .non_null_use(root_id)
                    .or_else(|| self.typed.non_null_use(receiver));
                let ty = self.concrete(match narrowed {
                    Some(fact) => fact.narrowed_type(),
                    None => self.typed.expression_type(receiver)?,
                })?;
                let node = self.parsed.ast().expressions().get(root).ok()?;
                let nested = self.typed.aggregate_projection(root_id);
                match node.payload() {
                    Expression::Name | Expression::Member { safe: false, .. }
                        if nested.is_some() =>
                    {
                        let parent = nested?;
                        // 字段级收窄没有可复用的证明视图，仍按未实现处理。
                        if narrowed.is_some() || parent.kind() != UnitAggregateProjectionKind::Field
                        {
                            return None;
                        }
                        // 收窄后的枚举载荷由准入检查器确认 case 仍然有效，这里只核对所有者。
                        if self.borrowed_case_field(root_id).is_none()
                            && !self.owned_case_payload(parent)
                        {
                            self.shared_nominal_field(parent)?;
                        }
                    }
                    Expression::This => {
                        self.receiver.filter(|receiver| {
                            receiver.mode != ParameterMode::Value && receiver.ty == ty
                        })?;
                    }
                    Expression::Name => {
                        let span = node.span();
                        let symbol = *self.references.get(&(span.start(), span.end()))?;
                        let bound = match narrowed {
                            Some(fact) => fact.symbol() == symbol,
                            None => self.concrete(self.typed.symbol_type(symbol)?) == Some(ty),
                        };
                        if !bound || !self.readable_owner(symbol) {
                            return None;
                        }
                    }
                    // 容器元素在读取字段期间就地借用，容器来源由准入检查器确认（SPEC-1380）。
                    _ if self.typed.element_place(root_id).is_some() => {}
                    // Box.value 的只读字段借用由准入检查器通过 box_field_read_type 确认。
                    _ if self.box_value_access(root).is_some() => {}
                    // Rc.value 的只读字段借用由准入检查器通过 rc_value_owner 确认。
                    _ if self.rc_value_access(root).is_some() => {}
                    // 临时父对象只求值一次，由前端登记的清理点在片段追加后退役。
                    _ if self.is_retired_parent(root)
                        && self.typed.expression_category(root_id)
                            == Some(ExpressionCategory::Temporary) => {}
                    _ => return None,
                }
                ty
            }
        };
        let UnitTypeKind::Nominal { declaration, .. } = self.typed.types().get(parent)? else {
            return None;
        };
        let class = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        (matches!(class.kind(), NominalKind::Class | NominalKind::ValueClass)
            && class
                .fields()
                .iter()
                .any(|field| field.symbol() == projection.field()))
        .then_some(())
    }

    /// `mk().label.text` 的字段链根是一次调用产生的自有临时值时，返回该临时值。与 frontend
    /// 的清理目标一致：带括号的父对象以最外层分组表达式标识。
    pub(super) fn field_chain_temporary(&self, operand: ExpressionId) -> Option<UnitExpressionId> {
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let mut root = UnitExpressionId::new(self.source_unit, ungroup(operand)?);
        let mut owner = None;
        while let Some(projection) = self.typed.aggregate_projection(root) {
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return None;
            };
            if receiver.source_unit() != self.source_unit {
                return None;
            }
            owner = Some(receiver);
            root = UnitExpressionId::new(self.source_unit, ungroup(receiver.expression())?);
        }
        owner.filter(|owner| {
            self.typed.expression_category(*owner) == Some(ExpressionCategory::Temporary)
        })
    }

    /// 自有临时父对象的字段，父对象由使用字段的运算在完成后析构。
    pub(super) fn is_temporary_field_operand(&self, operand: ExpressionId) -> bool {
        self.field_chain_temporary(operand).is_some_and(|parent| {
            self.concrete_expression_type(parent)
                .is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly)
        })
    }

    /// frontend 登记析构时所用的父对象名：`(mk()).n` 按值读取记去括号的调用，作借用操作数则记
    /// 外层分组。两者是同一个临时值，返回实际登记的那个。
    pub(super) fn retired_parent_name(&self, receiver: ExpressionId) -> ExpressionId {
        let Ok(root) = crate::ssa::borrow_result_support::ungroup(self.parsed, receiver, self.span)
        else {
            return receiver;
        };
        let grouped = UnitDropTarget::Temporary(UnitExpressionId::new(self.source_unit, receiver));
        if root != receiver
            && self
                .owned
                .drops()
                .iter()
                .any(|fact| fact.target() == grouped)
        {
            receiver
        } else {
            root
        }
    }

    /// 读完字段后由 frontend 登记析构的临时父对象：构造、调用，以及 [`Self::is_joined_value`]。
    pub(super) fn is_retired_parent(&self, expression: ExpressionId) -> bool {
        self.is_joined_value(expression)
            || self
                .parsed
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|node| matches!(node.payload(), Expression::Call { .. }))
    }

    /// Elvis、`if`、`when`、`!!` 与 `?` 选出的值，由该表达式独占。
    pub(super) fn is_joined_value(&self, expression: ExpressionId) -> bool {
        self.parsed
            .ast()
            .expressions()
            .get(expression)
            .is_ok_and(|node| {
                matches!(
                    node.payload(),
                    Expression::If { .. }
                        | Expression::When { .. }
                        | Expression::NonNullAssert { .. }
                        | Expression::Propagate { .. }
                        | Expression::Binary {
                            operator: BinaryOperator::Elvis,
                            ..
                        }
                )
            })
    }

    /// `t.q`：`t` 是已收窄到某个 case 的自有局部或 `own` 形参，`q` 是其 MoveOnly 载荷。
    /// 读取 `t.q.id` 时就地借用载荷，不把它移出 `t`。
    pub(super) fn owned_case_payload(&self, projection: UnitAggregateProjectionDescriptor) -> bool {
        self.concrete(projection.ty())
            .is_some_and(|ty| self.typed.copyability(ty) == Copyability::MoveOnly)
            && self.named_owned_case(projection).is_some()
    }

    /// `borrow val` 能就地借出的 case 载荷，不论载荷是否可复制。
    pub(super) fn lends_case_payload(&self, place: ExpressionId) -> bool {
        let id = UnitExpressionId::new(self.source_unit, place);
        self.borrowed_case_field(id).is_some()
            || self.lent_case_field(id).is_some()
            || self
                .typed
                .aggregate_projection(id)
                .is_some_and(|field| self.named_owned_case(field).is_some())
    }

    /// 接收者是已收窄到某个 case 的自有局部或 `own` 形参。
    fn named_owned_case(&self, projection: UnitAggregateProjectionDescriptor) -> Option<()> {
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if projection.kind() != UnitAggregateProjectionKind::Field
            || receiver.source_unit() != self.source_unit
        {
            return None;
        }
        let UnitTypeKind::EnumCase { root, .. } = self
            .typed
            .types()
            .get(self.typed.expression_type(receiver)?)?
        else {
            return None;
        };
        let name = crate::ssa::borrow_result_support::ungroup(
            self.parsed,
            receiver.expression(),
            self.span,
        )
        .ok()?;
        let node = self.parsed.ast().expressions().get(name).ok()?;
        let span = node.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        (matches!(node.payload(), Expression::Name)
            && self.concrete(self.typed.symbol_type(symbol)?) == self.concrete(*root)
            && (self.holds_owned_local(symbol) || self.owned_parameter(symbol)))
        .then_some(())
    }

    /// 共享或独占形参、已形成的自有局部、`own` 形参，或闭包环境持有的捕获：读取其字段时
    /// 所有者必定存在。捕获名称在源码中仍是外层绑定，因此不能只看它在外层的种类。
    fn readable_owner(&self, symbol: lang_frontend::name_resolution::UnitSymbolId) -> bool {
        let owned = self.owned;
        matches!(
            owned.binding_kind(symbol),
            Some(OwnershipBindingKind::Shared | OwnershipBindingKind::Exclusive)
        ) || self.holds_owned_local(symbol)
            || self.owned_parameter(symbol)
            || matches!(&self.body, RefineBody::Lambda(thunk)
                if thunk.captures.iter().any(|capture| capture.symbol == symbol))
    }

    pub(super) fn owned_parameter(
        &self,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        self.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Owned)
            && self
                .parameters
                .iter()
                .zip(&self.modes)
                .any(|(parameter, mode)| *parameter == symbol && *mode == ParameterMode::Value)
    }

    /// A completed built-in String interpolation reads the selected field of a
    /// named, formed MoveOnly enum local without taking the case payload.
    pub(super) fn interpolated_owned_enum_string_payload(
        &self,
        operand: UnitExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        if operand.source_unit() != self.source_unit
            || self.owned.interpolation_operand_completes(operand) != Some(true)
        {
            return None;
        }
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let arg = UnitExpressionId::new(self.source_unit, ungroup(operand.expression())?);
        let projection = self.typed.aggregate_projection(arg)?;
        let ty = self.concrete(projection.ty())?;
        if projection.expression() != arg
            || projection.kind() != UnitAggregateProjectionKind::Field
            || self.concrete(self.typed.expression_type(arg)?) != Some(ty)
            || self.typed.types().get(ty) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        {
            return None;
        }
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if receiver.source_unit() != self.source_unit {
            return None;
        }
        let UnitTypeKind::EnumCase { root, case } = self
            .typed
            .types()
            .get(self.typed.expression_type(receiver)?)?
        else {
            return None;
        };
        let carrier = self.concrete(*root)?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = self.typed.types().get(carrier)?
        else {
            return None;
        };
        if !arguments.is_empty() || self.typed.copyability(carrier) != Copyability::MoveOnly {
            return None;
        }
        let nominal = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        if nominal.kind() != NominalKind::EnumClass
            || !nominal.enum_cases().iter().any(|variant| {
                variant.type_symbol() == *case
                    && variant.payloads().iter().any(|field| {
                        field.symbol() == projection.field()
                            && self.concrete(field.ty()) == Some(ty)
                    })
            })
        {
            return None;
        }
        let root = ungroup(receiver.expression())?;
        let root_id = UnitExpressionId::new(self.source_unit, root);
        if self.typed.non_null_use(receiver).is_some() || self.typed.non_null_use(root_id).is_some()
        {
            return None;
        }
        let node = self.parsed.ast().expressions().get(root).ok()?;
        let span = node.span();
        let symbol = *self.references.get(&(span.start(), span.end()))?;
        (matches!(node.payload(), Expression::Name)
            && self.concrete(self.typed.symbol_type(symbol)?) == Some(carrier)
            && self.holds_owned_local(symbol))
        .then_some(projection)
    }

    /// Matches a sequential provider against a single field of a named, owned Result.Ok.
    pub(super) fn result_success_iteration_field(
        &self,
        plan: &UnitIterationOwnershipPlan,
        source: ExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        if plan.source_access() != UnitIterationSourceAccess::Owned
            || plan.descriptor().source() != UnitExpressionId::new(self.source_unit, source)
        {
            return None;
        }
        let UnitLoanTarget::Place(place) = plan.source()? else {
            return None;
        };
        let ungroup = |expression| {
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span).ok()
        };
        let field = self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, ungroup(source)?))?;
        let UnitAggregateProjectionReceiver::Expression(parent) = field.receiver() else {
            return None;
        };
        let field_type = self.concrete(field.ty())?;
        if field.kind() != UnitAggregateProjectionKind::Field
            || parent.source_unit() != self.source_unit
            || Some(field_type) != self.concrete(plan.descriptor().source_type())
            || place.as_field_path() != Some(&[field.field()])
        {
            return None;
        }
        let types = self.typed.types();
        let UnitTypeKind::EnumCase { root, case } =
            types.get(self.typed.expression_type(parent)?)?
        else {
            return None;
        };
        let UnitTypeKind::Nominal { declaration, .. } = types.get(self.concrete(*root)?)? else {
            return None;
        };
        if Some(*declaration) != self.names.builtin_result_declaration() {
            return None;
        }
        let ok = self
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .enum_cases()
            .iter()
            .find(|variant| variant.type_symbol() == *case && variant.name() == "Ok")?;
        let [payload] = ok.payloads() else {
            return None;
        };
        let owner = self
            .parsed
            .ast()
            .expressions()
            .get(ungroup(parent.expression())?)
            .ok()?;
        let span = owner.span();
        (payload.symbol() == field.field()
            && matches!(owner.payload(), Expression::Name)
            && self.references.get(&(span.start(), span.end())) == Some(&place.root()))
        .then_some(field)
    }

    pub(super) fn is_field_projection(&self, expression: ExpressionId) -> bool {
        let Ok(root) =
            crate::ssa::borrow_result_support::ungroup(self.parsed, expression, self.span)
        else {
            return false;
        };
        self.typed
            .aggregate_projection(UnitExpressionId::new(self.source_unit, root))
            .is_some_and(|projection| projection.kind() == UnitAggregateProjectionKind::Field)
    }

    pub(super) fn has_shared_field_operand_loan(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        matches!(
            self.shared_field_operand_target(consumer, operand),
            Some(UnitLoanTarget::Place(_))
        )
    }

    // Retain the first exact shared operand fact. A later Place row must not
    // obscure a different first target when projection/materialization consume it.
    pub(super) fn shared_field_operand_target(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> Option<&UnitLoanTarget> {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        if !self.is_field_projection(operand) {
            return None;
        }
        self.owned
            .loans()
            .iter()
            .find(|loan| {
                loan.call() == id(consumer)
                    && loan.argument() == id(operand)
                    && loan.kind() == LoanKind::Shared
            })
            .map(|loan| loan.target())
    }

    /// getOrNull publishes a receiver fact instead of an argument loan.
    pub(super) fn get_or_null_field_receiver(
        &self,
        consumer: ExpressionId,
        operand: ExpressionId,
    ) -> bool {
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let Some(descriptor) = self.typed.container_get_or_null(id(consumer)) else {
            return false;
        };
        let receiver = id(operand);
        if descriptor.receiver() != receiver {
            return false;
        }
        let Ok(root) = crate::ssa::borrow_result_support::ungroup(self.parsed, operand, self.span)
        else {
            return false;
        };
        let Some(field) = self.typed.aggregate_projection(id(root)) else {
            return false;
        };
        field.kind() == UnitAggregateProjectionKind::Field
            && self.owned.receiver_fact(id(consumer)).is_some_and(|fact| {
                fact.source() == UnitCallReceiverOrigin::Expression(receiver)
                    && fact.kind() == UnitReceiverOwnershipKind::SharedLoan
                    && fact.receiver_type() == descriptor.container_type()
                    && matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                        // `this.xs` 以字段符号自身为根，没有后续路径（SPEC-1392）。
                        if (*place.fields().last().unwrap_or(&place.root()) == field.field()
                            && place.elements().is_empty())
                            // `xs[i].items.getOrNull(j)` 只登记整个元素（SPEC-1380）。
                            || (!place.elements().is_empty()
                                && self.element_field_path(operand).is_some()))
            })
    }
}
