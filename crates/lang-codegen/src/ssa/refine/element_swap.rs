//! Typed direct swap operands and their exact ownership receipts.
use super::{
    RefineBody, RefineInputs, inout_field::InoutField, receiver_field_replace::ReceiverField,
};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{LoanKind, UnitLoanTarget, UnitValueDeliveryKind},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{
        IntrinsicTypeConstructor, NominalKind, OwnershipPrimitiveKind, ParameterMode,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitExpressionId, UnitTypeId,
        UnitTypeKind,
    },
};

pub(super) struct ElementOperand {
    pub(super) owner: UnitSymbolId,
    pub(super) receiver: ExpressionId,
    pub(super) container: UnitTypeId,
    pub(super) index: ExpressionId,
    /// An index that exits before producing a place has no loan.
    pub(super) begin: Option<Span>,
}

pub(super) enum SwapOperand {
    Root {
        symbol: UnitSymbolId,
        expression: ExpressionId,
        begin: Span,
    },
    Element(ElementOperand),
    Field(InoutField),
    ReceiverField(ReceiverField),
}

pub(super) enum BorrowedReplace {
    Root { symbol: UnitSymbolId, begin: Span },
    Field(InoutField),
}

impl RefineInputs<'_> {
    fn argument_root(&self, mut expression: ExpressionId) -> Option<UnitSymbolId> {
        let nodes = self.parsed.ast().expressions();
        loop {
            let node = nodes.get(expression).ok()?;
            match node.payload() {
                Expression::Name => {
                    return self
                        .references
                        .get(&(node.span().start(), node.span().end()))
                        .copied();
                }
                Expression::Group { expression: child } => expression = *child,
                _ => return None,
            }
        }
    }

    pub(super) fn is_inout_parameter(&self, symbol: UnitSymbolId) -> bool {
        self.parameters
            .iter()
            .zip(&self.modes)
            .any(|(parameter, mode)| *parameter == symbol && *mode == ParameterMode::Inout)
    }

    /// Find the exact Inout formal for a supported fixed Array element place.
    /// The caller separately requires the checked mutation or call loan facts.
    pub(super) fn inout_array_element_formal(
        &self,
        target: UnitExpressionId,
    ) -> Option<UnitSymbolId> {
        self.inout_element_formal(target, false)
    }

    /// Find the exact Inout formal for a supported Array or MutableList element
    /// place used by direct assignment and compound assignment.
    pub(super) fn inout_mutable_element_formal(
        &self,
        target: UnitExpressionId,
    ) -> Option<UnitSymbolId> {
        self.inout_element_formal(target, true)
    }

    fn inout_element_formal(
        &self,
        target: UnitExpressionId,
        allow_mutable_list: bool,
    ) -> Option<UnitSymbolId> {
        let element = self.typed.element_place(target)?;
        let receiver = element.receiver();
        if target.source_unit() != self.source_unit
            || element.expression() != target
            || receiver.source_unit() != self.source_unit
            || element.index().source_unit() != self.source_unit
            || !element.is_mutable()
        {
            return None;
        }
        let owner = self.argument_root(receiver.expression())?;
        if !self.is_inout_parameter(owner) || self.typed.non_null_use(receiver).is_some() {
            return None;
        }
        let container = self.concrete(self.typed.symbol_type(owner)?)?;
        if self.concrete(self.typed.expression_type(receiver)?)? != container {
            return None;
        }
        let element = self.concrete(element.element_type())?;
        let UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        } = self.typed.types().get(container)?
        else {
            return None;
        };
        let element_kind = self.typed.types().get(element)?;
        let supported = if allow_mutable_list {
            matches!(
                constructor,
                IntrinsicTypeConstructor::Array | IntrinsicTypeConstructor::MutableList
            )
        } else {
            matches!(constructor, IntrinsicTypeConstructor::Array)
                && matches!(element_kind, UnitTypeKind::Builtin(b)
                    if crate::ssa::lowering_support::is_integer_builtin(*b)
                        || crate::ssa::lowering_support::is_float_builtin(*b))
        };
        (supported && arguments.as_slice() == [element]).then_some(owner)
    }

    pub(super) fn borrowed_replace(
        &self,
        call: UnitExpressionId,
        arguments: &[CallArgument],
    ) -> Option<BorrowedReplace> {
        let [place, replacement] = arguments else {
            return None;
        };
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let primitive = self.typed.ownership_primitive(call)?;
        if call.source_unit() != self.source_unit
            || primitive.kind() != OwnershipPrimitiveKind::Replace
            || primitive.operands() != [id(place.value), id(replacement.value)]
        {
            return None;
        }
        let mut deliveries = self.owned.value_deliveries().iter().filter(|delivery| {
            delivery.call() == call && delivery.argument() == id(replacement.value)
        });
        let completes = self.typed.expression_falls_through(id(replacement.value)) != Some(false);
        if deliveries.next().is_some() != completes || deliveries.next().is_some() {
            return None;
        }
        if let Some(symbol) = self
            .argument_root(place.value)
            .filter(|symbol| self.is_inout_parameter(*symbol))
        {
            let value_type = self.concrete(primitive.value_type())?;
            let argument = id(place.value);
            if self.concrete(self.typed.expression_type(argument)?)? != value_type
                || self.concrete(self.typed.symbol_type(symbol)?)? != value_type
                || self.typed.non_null_use(argument).is_some()
            {
                return None;
            }
            let span = self
                .parsed
                .ast()
                .expressions()
                .get(call.expression())
                .ok()?
                .span();
            let mut loans = self
                .owned
                .loans()
                .iter()
                .filter(|loan| loan.call() == call && loan.argument() == argument);
            let loan = loans.next()?;
            if loans.next().is_some()
                || loan.kind() != LoanKind::Exclusive
                || loan.end_span() != span
                || !matches!(loan.target(), UnitLoanTarget::Place(place)
                    if place.is_root() && place.root() == symbol)
            {
                return None;
            }
            return Some(BorrowedReplace::Root {
                symbol,
                begin: loan.begin_span(),
            });
        }
        self.inout_field(call, place.value, primitive.value_type())
            .filter(|field| field.narrowed.is_none() && self.is_inout_parameter(field.owner))
            .map(BorrowedReplace::Field)
    }

    pub(super) fn projected_swap(
        &self,
        call: UnitExpressionId,
        arguments: &[CallArgument],
    ) -> Option<Vec<SwapOperand>> {
        let [left, right] = arguments else {
            return None;
        };
        let id = |expr| UnitExpressionId::new(self.source_unit, expr);
        let primitive = self.typed.ownership_primitive(call)?;
        if call.source_unit() != self.source_unit
            || primitive.kind() != OwnershipPrimitiveKind::Swap
            || primitive.operands() != [id(left.value), id(right.value)]
        {
            return None;
        }
        let nodes = self.parsed.ast().expressions();
        let span = nodes.get(call.expression()).ok()?.span();
        let ungroup = |mut expression| {
            while let Expression::Group { expression: child } =
                nodes.get(expression).ok()?.payload()
            {
                expression = *child;
            }
            Some(expression)
        };
        if ![left, right].iter().any(|argument| {
            self.argument_root(argument.value)
                .is_some_and(|root| self.is_inout_parameter(root))
                || ungroup(argument.value).is_some_and(|expr| {
                    self.typed.element_place(id(expr)).is_some()
                        || self.typed.aggregate_projection(id(expr)).is_some()
                })
        }) {
            return None;
        }

        let mut operands = Vec::with_capacity(2);
        for arg in [left, right] {
            let expression = id(ungroup(arg.value)?);
            if self.typed.aggregate_projection(expression).is_some() {
                let operand = if let Some(field) =
                    self.receiver_field_projection(call, arg.value, primitive.value_type())
                {
                    SwapOperand::ReceiverField(field)
                } else {
                    SwapOperand::Field(
                        self.inout_field(call, arg.value, primitive.value_type())
                            .filter(|field| field.narrowed.is_none())?,
                    )
                };
                operands.push(operand);
                continue;
            }
            let mut facts = self
                .owned
                .loans()
                .iter()
                .filter(|fact| fact.call() == call && fact.argument() == id(arg.value));
            if self.typed.element_place(expression).is_none() {
                let name = nodes.get(expression.expression()).ok()?;
                if !matches!(name.payload(), Expression::Name)
                    || self.typed.expression_type(id(arg.value))? != primitive.value_type()
                    || self.typed.non_null_use(id(arg.value)).is_some()
                {
                    return None;
                }
                let symbol = *self
                    .references
                    .get(&(name.span().start(), name.span().end()))?;
                let fact = facts.next()?;
                if facts.next().is_some()
                    || fact.kind() != LoanKind::Exclusive
                    || fact.end_span() != span
                    || !matches!(fact.target(), UnitLoanTarget::Place(place)
                        if place.root() == symbol && place.is_root())
                {
                    return None;
                }
                operands.push(SwapOperand::Root {
                    symbol,
                    expression: arg.value,
                    begin: fact.begin_span(),
                });
                continue;
            }
            let operand = self.checked_element_operand(call, arg.value, primitive.value_type())?;
            let begin = operand.begin;
            operands.push(SwapOperand::Element(operand));
            if begin.is_none() {
                break;
            }
        }
        Some(operands)
    }

    /// SPEC-1575：操作数含元素、元素之内的字段、多层字段或值类字段，且不属于已有的专用形状。
    pub(super) fn placed_primitive(
        &self,
        call: UnitExpressionId,
        arguments: &[CallArgument],
    ) -> bool {
        let Some(primitive) = self.typed.ownership_primitive(call) else {
            return false;
        };
        let projected = |argument: &CallArgument| {
            self.element_path(argument.value).is_some() || self.is_field_projection(argument.value)
        };
        match primitive.kind() {
            OwnershipPrimitiveKind::Swap => {
                arguments.iter().any(projected) && self.projected_swap(call, arguments).is_none()
            }
            OwnershipPrimitiveKind::Replace => {
                arguments
                    .first()
                    .is_some_and(|place| projected(place) && !self.direct_class_field(place.value))
                    && self.inout_array_element_replace(call, arguments).is_none()
                    && self.borrowed_replace(call, arguments).is_none()
                    && self.receiver_field_replace(call, arguments).is_none()
            }
        }
    }

    /// `o.f`：`o` 是具名绑定，其声明类型为非泛型普通类。
    fn direct_class_field(&self, place: ExpressionId) -> bool {
        let nominal = || {
            let id = |expression| UnitExpressionId::new(self.source_unit, expression);
            let root = crate::ssa::borrow_result_support::ungroup(self.parsed, place, self.span);
            let field = self.typed.aggregate_projection(id(root.ok()?))?;
            let UnitAggregateProjectionReceiver::Expression(owner) = field.receiver() else {
                return None;
            };
            let owner = self.argument_root(owner.expression())?;
            let UnitTypeKind::Nominal {
                declaration,
                arguments,
            } = self
                .typed
                .types()
                .get(self.concrete(self.typed.symbol_type(owner)?)?)?
            else {
                return None;
            };
            let kind = self
                .typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind();
            Some(kind == NominalKind::Class && arguments.is_empty())
        };
        nominal() == Some(true)
    }

    /// 声明调用中的 `&xs[i]` 实参：独占借用自有或 `inout` 具名 `Array` / `MutableList` 的
    /// 元素槽，被调方原地改写，调用后无需读回。只用于没有接收者的单实参调用：还有其他操作数时，
    /// 元素须等它们就绪后才借出，同一容器也只能独占一次，由 `reserved_element` 处理。
    pub(super) fn inout_element_argument(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        parameter: UnitTypeId,
    ) -> Option<ElementOperand> {
        let nodes = self.parsed.ast().expressions();
        let descriptor = self.typed.call(call)?;
        let Expression::Call { arguments, .. } = nodes.get(call.expression()).ok()?.payload()
        else {
            return None;
        };
        let ([only], [mapping]) = (arguments.as_slice(), descriptor.arguments()) else {
            return None;
        };
        if only.value != argument || descriptor.receiver().is_some() {
            return None;
        }
        let parameter = self.concrete(parameter)?;
        // 顶层函数与成员方法都以源码声明体降级；函数值与外部目标没有元素借用合同。
        if !matches!(
            descriptor.target(),
            UnitCallTarget::Declaration(_) | UnitCallTarget::Symbol(_)
        ) || mapping.mode() != ParameterMode::Inout
            || self.concrete(mapping.parameter_type())? != parameter
        {
            return None;
        }
        let operand = self.checked_element_operand(call, argument, mapping.parameter_type())?;
        let receiver = UnitExpressionId::new(self.source_unit, operand.receiver);
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::Array | IntrinsicTypeConstructor::MutableList,
            arguments,
        } = self.typed.types().get(operand.container)?
        else {
            return None;
        };
        // 闭包捕获的容器只有环境借用，没有可独占借用的元素来源。
        let captured = matches!(&self.body, RefineBody::Lambda(thunk)
            if thunk.captures.iter().any(|capture| capture.symbol == operand.owner));
        (arguments.as_slice() == [parameter]
            && !captured
            && self.typed.non_null_use(receiver).is_none())
        .then_some(operand)
    }

    /// Reuse normal call-site place and value-delivery facts; indexed places
    /// deliberately do not publish a root or field replacement transport plan.
    pub(super) fn inout_array_element_replace(
        &self,
        call: UnitExpressionId,
        arguments: &[CallArgument],
    ) -> Option<ElementOperand> {
        let [place, replacement] = arguments else {
            return None;
        };
        let id = |expression| UnitExpressionId::new(self.source_unit, expression);
        let primitive = self.typed.ownership_primitive(call)?;
        if call.source_unit() != self.source_unit
            || primitive.kind() != OwnershipPrimitiveKind::Replace
            || primitive.operands() != [id(place.value), id(replacement.value)]
        {
            return None;
        }
        let operand =
            self.checked_inout_array_element(call, place.value, primitive.value_type())?;
        let replacement = id(replacement.value);
        let dispatches = operand.begin.is_some()
            && self.typed.expression_falls_through(replacement) != Some(false);
        if self.owned.call_may_dispatch(call) != Some(dispatches) {
            return None;
        }
        let mut deliveries = self
            .owned
            .value_deliveries()
            .iter()
            .filter(|delivery| delivery.call() == call && delivery.argument() == replacement);
        match (dispatches, deliveries.next(), deliveries.next()) {
            (true, Some(delivery), None)
                if matches!(
                    delivery.kind(),
                    UnitValueDeliveryKind::Copy | UnitValueDeliveryKind::Temporary
                ) =>
            {
                Some(operand)
            }
            (false, None, None) => Some(operand),
            _ => None,
        }
    }

    fn checked_inout_array_element(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        value_type: UnitTypeId,
    ) -> Option<ElementOperand> {
        let operand = self.checked_element_operand(call, argument, value_type)?;
        let mut target = argument;
        let nodes = self.parsed.ast().expressions();
        while let Expression::Group { expression: child } = nodes.get(target).ok()?.payload() {
            target = *child;
        }
        if self.inout_array_element_formal(UnitExpressionId::new(self.source_unit, target))
            != Some(operand.owner)
        {
            return None;
        }
        Some(operand)
    }

    fn checked_element_operand(
        &self,
        call: UnitExpressionId,
        argument: ExpressionId,
        value_type: UnitTypeId,
    ) -> Option<ElementOperand> {
        let nodes = self.parsed.ast().expressions();
        let id = |expr| UnitExpressionId::new(self.source_unit, expr);
        let ungroup = |mut expression| {
            while let Expression::Group { expression: child } =
                nodes.get(expression).ok()?.payload()
            {
                expression = *child;
            }
            Some(expression)
        };
        let span = nodes.get(call.expression()).ok()?.span();
        let expression = id(ungroup(argument)?);
        let element = self.typed.element_place(expression)?;
        let mut facts = self
            .owned
            .loans()
            .iter()
            .filter(|fact| fact.call() == call && fact.argument() == id(argument));
        let receiver = element.receiver();
        let index = element.index();
        if element.expression() != expression
            || !element.is_mutable()
            || element.element_type() != value_type
            || receiver.source_unit() != self.source_unit
            || index.source_unit() != self.source_unit
            || self.is_narrowed_name(receiver.expression())
            || self.is_field_projection(receiver.expression())
        {
            return None;
        }
        let name = nodes.get(ungroup(receiver.expression())?).ok()?;
        if !matches!(name.payload(), Expression::Name) {
            return None;
        }
        let owner = *self
            .references
            .get(&(name.span().start(), name.span().end()))?;
        let container = self.concrete(self.typed.expression_type(receiver)?)?;
        let begin = if self.typed.expression_falls_through(index) == Some(false) {
            if facts.next().is_some() {
                return None;
            }
            None
        } else {
            let fact = facts.next()?;
            if facts.next().is_some()
                || fact.kind() != LoanKind::Exclusive
                || fact.end_span() != span
                || !matches!(fact.target(), UnitLoanTarget::Place(place)
                    if place.root() == owner
                        && place.as_terminal_element_path().is_some_and(|(fields, _)| fields.is_empty()))
            {
                return None;
            }
            Some(fact.begin_span())
        };
        Some(ElementOperand {
            owner,
            receiver: receiver.expression(),
            container,
            index: index.expression(),
            begin,
        })
    }
}
