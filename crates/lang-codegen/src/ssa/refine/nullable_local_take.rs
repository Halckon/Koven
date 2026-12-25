//! Match a checked non-null use against a whole owned local, never a projection.
use super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{
        Copyability, ExpressionCategory, UnitExpressionId, UnitStatementId, UnitTypeId,
        UnitTypeKind,
    },
};

pub(super) fn source(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    declared: UnitTypeId,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    let ast = inputs.parsed.ast();
    let mut root = expression;
    let node = loop {
        let node = ast.expressions().get(root).ok()?;
        match node.payload() {
            Expression::Group { expression } => root = *expression,
            Expression::Name => break node,
            _ => return None,
        }
    };
    let span = node.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    if !inputs.parameters.contains(&symbol)
        && inputs
            .owned
            .formed_owned_locals()
            .binary_search(&symbol)
            .is_err()
    {
        return None;
    }
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let fact = inputs.typed.non_null_use(at(root))?;
    if inputs.scoped_when_use(at(root)).is_some() {
        return None;
    }
    let inner = inputs.concrete(declared)?;
    let wrapper = inputs.concrete(inputs.typed.symbol_type(symbol)?)?;
    let types = inputs.typed.types();
    (symbol == fact.symbol()
        && inputs.concrete(fact.declared_type())? == wrapper
        && inputs.concrete(fact.narrowed_type())? == inner
        && inputs.concrete(inputs.typed.expression_type(at(expression))?)? == inner
        && types.get(wrapper) == Some(&UnitTypeKind::Nullable(inner))
        && inputs.typed.copyability(inner) == Copyability::MoveOnly)
        .then_some((symbol, inner))
}

impl RefineInputs<'_> {
    /// The active proof may be consumed only for the frontend's exact whole-root move.
    pub(super) fn narrowed_owner_delivery(
        &self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        parameter: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        use lang_frontend::ownership_checking::{
            UnitCallArgumentOwnershipKind, UnitValueDeliveryKind,
        };

        if call.source_unit() != self.source_unit
            || argument.source_unit() != self.source_unit
            || self.typed.copyability(parameter) != Copyability::MoveOnly
            || self.scoped_when_use(argument).is_some()
        {
            return None;
        }
        let expressions = self.parsed.ast().expressions();
        let span = expressions.get(argument.expression()).ok()?.span();
        let root =
            crate::ssa::borrow_result_support::ungroup(self.parsed, argument.expression(), span)
                .ok()?;
        let node = expressions.get(root).ok()?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let symbol = *self
            .references
            .get(&(node.span().start(), node.span().end()))?;
        let proof = self
            .typed
            .non_null_use(UnitExpressionId::new(self.source_unit, root))?;
        if proof.symbol() != symbol
            || self.concrete(proof.narrowed_type()) != Some(parameter)
            || self.typed.symbol_type(symbol) != Some(proof.declared_type())
            || self
                .concrete(proof.declared_type())
                .and_then(|ty| self.typed.types().get(ty))
                != Some(&UnitTypeKind::Nullable(parameter))
        {
            return None;
        }
        let mut contracts = self
            .owned
            .call_argument_contracts_for(call)
            .filter(|contract| contract.argument() == argument);
        let contract = contracts.next()?;
        if contracts.next().is_some()
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.category() != ExpressionCategory::Place
            || self.concrete(contract.parameter_type()) != Some(parameter)
            || contract.crosses_thread()
        {
            return None;
        }
        let mut deliveries = self
            .owned
            .value_deliveries()
            .iter()
            .filter(|delivery| delivery.call() == call && delivery.argument() == argument);
        let delivery = deliveries.next()?;
        (deliveries.next().is_none()
            && delivery.kind() == UnitValueDeliveryKind::Move
            && delivery.span() == span
            && delivery.parameter_span() == contract.parameter_span()
            && delivery
                .place()
                .is_some_and(|place| place.is_root() && place.root() == symbol))
        .then_some(symbol)
    }

    /// SPEC-1334：捕获在 lambda 形成时已收窄且 body 依赖该收窄时，返回其可复制的内值类型。
    /// MoveOnly 内值不在入口展开，由体内首次读取重新取得判空视图（SPEC-1378）。
    pub(super) fn thunk_entry_narrowing(
        &self,
        thunk: &super::RefineThunk,
        capture: &super::RefineThunkCapture,
    ) -> Option<UnitTypeId> {
        let body = UnitStatementId::new(self.source_unit, thunk.body);
        if capture.captured_view
            || capture.callable_view.is_some()
            || !self.typed.lambda_entry_non_null(body, capture.symbol)
        {
            return None;
        }
        let nullable = self.concrete(capture.ty)?;
        let UnitTypeKind::Nullable(inner) = *self.typed.types().get(nullable)? else {
            return None;
        };
        (self.typed.copyability(inner) == Copyability::Copyable).then_some(inner)
    }
}
