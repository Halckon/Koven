//! Direct borrowed scalar reads through the imported owner.
use super::*;
use lang_frontend::{
    ast::ItemId,
    name_resolution::{DeclarationId, ScopeKind, SymbolKind, UnitSymbolId},
    parser::{FunctionBody, FunctionForm, Item, NameMarker, Statement},
    type_checking::{BuiltinType, CallableResultSource, UnitCallableTarget},
};

impl Checker<'_, '_> {
    /// `field` is a field of the plain class `owner`.
    /// An ordinary scalar getter can read directly through its sole imported loan.
    /// The usual projection check still validates the field and receiver layout.
    pub(super) fn direct_borrowed_scalar_field(
        &self,
        expression: ExpressionId,
        receiver: UnitAggregateProjectionReceiver,
        owner: UnitTypeId,
        field: UnitTypeId,
    ) -> bool {
        let inputs = self.inputs;
        let UnitAggregateProjectionReceiver::Expression(receiver) = receiver else {
            return false;
        };
        let [parameter] = inputs.parameters.as_slice() else {
            return false;
        };
        // An explicit Return wrapper projects exactly the same physical
        // field as an expression body, with no extra statement or operation.
        let direct_return = match inputs.body {
            super::super::RefineBody::Expression(body) => body == expression,
            super::super::RefineBody::Block(body) => (|| {
                let ast = inputs.parsed.ast();
                let Statement::Block { elements } = ast.statements().get(body).ok()?.payload()
                else {
                    return None;
                };
                let [only] = elements.as_slice() else {
                    return None;
                };
                let Statement::Expression {
                    expression: returned,
                } = ast.statements().get(*only).ok()?.payload()
                else {
                    return None;
                };
                matches!(ast.expressions().get(*returned).ok()?.payload(),
                    Expression::Return { value: Some(value), .. } if *value == expression)
                .then_some(())
            })()
            .is_some(),
            super::super::RefineBody::Lambda(_) => false,
        };
        inputs.function_item.is_some()
            && inputs.receiver.is_none()
            && inputs.static_self.is_none()
            && inputs.borrow_return.is_none()
            && inputs.carrier_return.is_none()
            && inputs.substitutions.is_empty()
            && direct_return
            && inputs.modes.as_slice() == [ParameterMode::Borrow]
            && inputs.owned.binding_kind(*parameter) == Some(OwnershipBindingKind::Shared)
            && receiver.source_unit() == inputs.source_unit
            && self.reference(self.ungrouped(receiver.expression())) == Some(*parameter)
            && self.symbol_type(*parameter) == Some(owner)
            && inputs.typed.is_resource_type(owner) == Some(false)
            && matches!(
                self.kind(owner),
                Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty()
            )
            && self.scalar(field)
            && inputs.return_type == field
    }

    /// SPEC-0341: migrate the closed expression-body member that reads its
    /// own concrete Int field through the already imported Shared receiver.
    /// No receiver transport, End, Drop, or backend ABI is introduced.
    pub(super) fn direct_borrowed_this_int_field(&self, expression: ExpressionId) -> Option<()> {
        let inputs = self.inputs;
        let receiver = inputs.receiver?;
        let owner = inputs.function_owner?;
        let item = inputs.function_item?;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        if receiver.owner != owner
            || receiver.mode != ParameterMode::Borrow
            || inputs.return_type != int
            || !inputs.parameters.is_empty()
            || !inputs.modes.is_empty()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || !matches!(inputs.body, super::super::RefineBody::Expression(body) if body == expression)
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Symbol(method) = key.target() else {
            return None;
        };
        if key.is_specialized()
            || key.deinit_owner().is_some()
            || method.source_unit() != inputs.source_unit
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        self.prove_direct_int_getter(method, owner, receiver.ty, item, expression)
    }

    /// The same source/typed getter proof is shared by the ordinary imported
    /// entry-loan forwarder. It authenticates the target, not its caller.
    pub(in crate::ssa::refine::subset) fn prove_direct_int_getter(
        &self,
        method: UnitSymbolId,
        owner: DeclarationId,
        receiver_ty: UnitTypeId,
        item: ItemId,
        expression: ExpressionId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let names = inputs.names.names();
        let record = names.index().declarations().get(owner.index())?;
        let source = names.source_units().get(inputs.source_unit.index())?;
        let registered = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        let resolution = source.resolution();
        let symbol = resolution.symbols().get(method.symbol().index())?;
        let scope = resolution.scopes().get(symbol.scope().index())?;
        if record.id() != owner
            || record.source_unit() != inputs.source_unit
            || record.kind() != SymbolKind::Classifier
            || source.source_unit() != inputs.source_unit
            || registered.id() != inputs.source_unit
            || registered.source_id() != inputs.parsed.source_id()
            || resolution.source_id() != registered.source_id()
            || symbol.id() != method.symbol()
            || symbol.kind() != SymbolKind::Function
            || symbol.is_synthetic()
            || scope.id() != symbol.scope()
            || scope.kind() != ScopeKind::Classifier
        {
            return None;
        }
        let (nominal, arguments) = self.class_signature(receiver_ty)?;
        // The original one-field, one-member nominal is deliberately closed.
        // Selection needs neither a whole-Unit scan nor a per-member linear scan.
        let [field] = nominal.fields() else {
            return None;
        };
        let [signature] = nominal.members() else {
            return None;
        };
        let checked_receiver = signature.receiver()?;
        let field_symbol = resolution.symbols().get(field.symbol().symbol().index())?;
        if nominal.declaration() != owner
            || nominal.ty() != receiver_ty
            || nominal.symbol().source_unit() != inputs.source_unit
            || names.declaration_symbol(owner) != Some(nominal.symbol())
            || !arguments.is_empty()
            || !nominal.type_parameters().is_empty()
            || !self.closed_nonresource_class(receiver_ty)
            || inputs.typed.copyability(receiver_ty) != Copyability::MoveOnly
            || inputs.typed.copyability(int) != Copyability::Copyable
            || field.ty() != int
            || field.symbol().source_unit() != inputs.source_unit
            || field_symbol.id() != field.symbol().symbol()
            || field_symbol.is_synthetic()
            || field_symbol.kind() != SymbolKind::Field
            || field_symbol.span().source_id() != registered.source_id()
            || inputs.sources.slice(field_symbol.span()).ok()? != field.name()
            || signature.target() != UnitCallableTarget::Symbol(method)
            || signature.name_span() != symbol.span()
            || signature.return_type() != int
            || signature.result_source() != CallableResultSource::Owned
            || signature.extension_receiver_symbol().is_some()
            || !signature.has_body()
            || !signature.parameters().is_empty()
            || !signature.type_parameters().is_empty()
            || checked_receiver.mode() != ParameterMode::Borrow
            || checked_receiver.ty() != receiver_ty
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let function = ast.items().get(item).ok()?;
        let owner_item = ast.items().get(record.root()).ok()?;
        let Item::Function {
            name: NameMarker::Present(name),
            extension_receiver: None,
            parameters,
            type_parameters,
            form:
                FunctionForm::Explicit {
                    body:
                        FunctionBody::Expression {
                            expression: body, ..
                        },
                    result_source: None,
                    ..
                },
            ..
        } = function.payload()
        else {
            return None;
        };
        let owner_span = owner_item.span();
        let function_span = function.span();
        if *name != signature.name_span()
            || *body != expression
            || !parameters.is_empty()
            || !type_parameters.is_empty()
            || owner_span.source_id() != registered.source_id()
            || function_span.source_id() != registered.source_id()
            || owner_span.start() > function_span.start()
            || owner_span.end() < function_span.end()
        {
            return None;
        }
        let node = ast.expressions().get(expression).ok()?;
        let Expression::Member {
            receiver: actual,
            name_span,
            safe: false,
            ..
        } = node.payload()
        else {
            return None;
        };
        let this = ast.expressions().get(*actual).ok()?;
        if !matches!(this.payload(), Expression::This)
            || inputs.sources.slice(*name_span).ok()? != field.name()
            || node.span().source_id() != registered.source_id()
            || this.span().source_id() != registered.source_id()
            || node.span().start() < function_span.start()
            || node.span().end() > function_span.end()
            || this.span().start() < node.span().start()
            || this.span().end() > node.span().end()
        {
            return None;
        }
        let index = inputs.drop_index?;
        let id = self.id(expression);
        let this_id = self.id(*actual);
        let projection = index.r06_projection(inputs.typed, id)?;
        let receiver_matches = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(declaration) => declaration == owner,
            UnitAggregateProjectionReceiver::Expression(actual) => actual == this_id,
        };
        (receiver_matches
            && projection.expression() == id
            && projection.kind() == UnitAggregateProjectionKind::Field
            && projection.field() == field.symbol()
            && projection.ty() == int
            && inputs.typed.expression_type(id) == Some(int)
            && inputs.typed.expression_type(this_id) == Some(receiver_ty)
            && inputs.typed.expression_falls_through(id) == Some(true)
            && inputs.typed.expression_falls_through(this_id) == Some(true)
            && !index.r05_typed_effect_present(inputs.typed, id)
            && !index.r05_typed_effect_present(inputs.typed, this_id)
            && !index.r06_projection_present(inputs.typed, this_id))
        .then_some(())
    }
}
