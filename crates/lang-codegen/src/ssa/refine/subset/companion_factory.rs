//! Ordinary nullary companion factory of a concrete one-Int-field class.
//! Only nominate the existing body/constructor/call builder after typed source
//! identity checks; the general signature, body, cleanup and SSA gates remain.
use super::*;
use lang_frontend::{
    name_resolution::{DeclarationId, Namespace, ScopeKind, SymbolKind, UnitReferenceTarget},
    parser::{FunctionBody, FunctionForm, NameMarker},
    type_checking::{
        CallableResultSource, ExpressionCategory, UnitCallableSignature, UnitCallableTarget,
    },
};

impl Checker<'_, '_> {
    // The result class and the companion's authored owner are independent
    // identities. Check the actual selected member, not a result-type lookup.
    fn companion_factory_signature(
        &self,
        owner: DeclarationId,
        ty: UnitTypeId,
        target: UnitCallableTarget,
    ) -> Option<&UnitCallableSignature> {
        let inputs = self.inputs;
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let (result, arguments) = self.class_signature(ty)?;
        if !self.closed_nonresource_class(ty)
            || !arguments.is_empty()
            || result.ty() != ty
            || !matches!(self.class_fields(ty).as_deref(), Some([field]) if *field == int)
        {
            return None;
        }
        let UnitCallableTarget::Symbol(symbol) = target else {
            return None;
        };
        let names = inputs.names.names();
        let record = names.index().declarations().get(owner.index())?;
        let nominal = inputs.typed.signatures().declaration(owner)?.nominal()?;
        if record.id() != owner
            || record.kind() != SymbolKind::Classifier
            || record.source_unit() != symbol.source_unit()
            || nominal.declaration() != owner
            || nominal.kind() != NominalKind::Class
            || !nominal.type_parameters().is_empty()
            || nominal.symbol().source_unit() != symbol.source_unit()
            || names.declaration_symbol(owner) != Some(nominal.symbol())
        {
            return None;
        }
        let member = inputs
            .drop_index?
            .companion_member(inputs.typed, owner, symbol)?;
        if !member.has_body()
            || member.receiver().is_some()
            || member.extension_receiver_symbol().is_some()
            || !member.type_parameters().is_empty()
            || !member.parameters().is_empty()
            || member.return_type() != ty
            || member.result_source() != CallableResultSource::Owned
        {
            return None;
        }
        let source = names.source_units().get(symbol.source_unit().index())?;
        let registered = names
            .index()
            .source_units()
            .get(symbol.source_unit().index())?;
        let resolution = source.resolution();
        let authored = resolution.symbols().get(symbol.symbol().index())?;
        let scope = resolution.scopes().get(authored.scope().index())?;
        (source.source_unit() == symbol.source_unit()
            && registered.id() == symbol.source_unit()
            && registered.source_id() == resolution.source_id()
            && record.name_span().source_id() == registered.source_id()
            && member.name_span().source_id() == registered.source_id()
            && authored.id() == symbol.symbol()
            && !authored.is_synthetic()
            && authored.kind() == SymbolKind::Function
            && authored.span() == member.name_span()
            && scope.id() == authored.scope()
            && scope.kind() == ScopeKind::Companion)
            .then_some(member)
    }

    // Call only once a complete construction has already authenticated its
    // ordered argument delivery and heap root. Do not nominate other bodies.
    pub(super) fn direct_companion_factory_construction(&self, expression: ExpressionId) -> bool {
        let inputs = self.inputs;
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.parameters.is_empty()
            || !inputs.modes.is_empty()
            || !inputs.substitutions.is_empty()
            || !matches!(inputs.body, RefineBody::Expression(root) if root == expression)
        {
            return false;
        }
        let Some(key) = inputs.source_plan.source(inputs.source_token) else {
            return false;
        };
        let Some(owner) = inputs.function_owner else {
            return false;
        };
        let Some(member) =
            self.companion_factory_signature(owner, inputs.return_type, key.target())
        else {
            return false;
        };
        let Some(item) = inputs.function_item else {
            return false;
        };
        let Ok(node) = inputs.parsed.ast().items().get(item) else {
            return false;
        };
        if !matches!(key.target(), UnitCallableTarget::Symbol(symbol)
            if symbol.source_unit() == inputs.source_unit)
            || member.name_span().source_id() != inputs.parsed.source_id()
            || !matches!(node.payload(),
                Item::Function {
                    name: NameMarker::Present(name),
                    form: FunctionForm::Explicit {
                        body: FunctionBody::Expression { expression: body, .. },
                        ..
                    },
                    ..
                } if *name == member.name_span() && *body == expression)
        {
            return false;
        }
        let Some(descriptor) = inputs.typed.construction(self.id(expression)) else {
            return false;
        };
        let [argument] = descriptor.arguments() else {
            return false;
        };
        let value = argument.argument();
        key.static_self().is_none()
            && key.deinit_owner().is_none()
            && key.type_arguments().is_empty()
            && key.callable_arguments().is_empty()
            && self.c(descriptor.result_type()) == inputs.return_type
            && value.source_unit() == inputs.source_unit
            && inputs
                .parsed
                .ast()
                .expressions()
                .get(value.expression())
                .is_ok_and(|node| {
                    matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
                })
            && inputs.typed.expression_falls_through(value) == Some(true)
            && inputs.typed.expression_falls_through(self.id(expression)) == Some(true)
    }

    // Qualify the exact static call selected by the frontend and source plan,
    // not an instance receiver, a different qualifier, or a same-named function.
    pub(super) fn direct_companion_factory_call(&self, expression: ExpressionId) -> bool {
        let inputs = self.inputs;
        let id = self.id(expression);
        let Some(descriptor) = inputs.typed.call(id) else {
            return false;
        };
        let UnitCallTarget::Symbol(symbol) = descriptor.target() else {
            return false;
        };
        let ty = self.c(descriptor.return_type());
        if descriptor.expression() != id
            || descriptor.receiver().is_some()
            || !descriptor.arguments().is_empty()
            || !descriptor.instance().type_arguments().is_empty()
            || descriptor.result_source() != CallableResultSource::Owned
            || descriptor.aborts()
            || inputs.typed.expression_category(id) != Some(ExpressionCategory::Temporary)
            || inputs.typed.expression_falls_through(id) != Some(true)
            || !inputs.owned.call_site_was_entered(id)
            || inputs.owned.call_may_dispatch(id) != Some(true)
        {
            return false;
        }
        let ast = inputs.parsed.ast().expressions();
        let Ok(call) = ast.get(expression) else {
            return false;
        };
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = call.payload()
        else {
            return false;
        };
        if !arguments.is_empty() || !type_arguments.is_empty() {
            return false;
        }
        let Ok(callee) = ast.get(*callee) else {
            return false;
        };
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = callee.payload()
        else {
            return false;
        };
        let Ok(qualifier) = ast.get(*receiver) else {
            return false;
        };
        if !matches!(qualifier.payload(), Expression::Name) {
            return false;
        }
        // A static type qualifier need not participate in runtime expression
        // checking. Bind the unique authored Type reference; if a typed row
        // exists, it must agree, not substitute another owner.
        let mut rows = self.references_at(qualifier.span()).iter().filter(|row| {
            row.source_unit() == inputs.source_unit
                && row.span() == qualifier.span()
                && row.namespace() == Some(Namespace::Type)
        });
        let Some(row) = rows.next() else {
            return false;
        };
        let UnitReferenceTarget::Declaration(owner) = *row.target() else {
            return false;
        };
        if rows.next().is_some() {
            return false;
        }
        let Some(nominal) = inputs
            .typed
            .signatures()
            .declaration(owner)
            .and_then(|row| row.nominal())
        else {
            return false;
        };
        if nominal.declaration() != owner
            || nominal.kind() != NominalKind::Class
            || !nominal.type_parameters().is_empty()
            || !matches!(inputs.typed.types().get(nominal.ty()),
                Some(UnitTypeKind::Nominal { declaration, arguments })
                    if *declaration == owner && arguments.is_empty())
            || inputs
                .typed
                .expression_type(self.id(*receiver))
                .is_some_and(|ty| ty != nominal.ty())
            || self
                .companion_factory_signature(owner, ty, UnitCallableTarget::Symbol(symbol))
                .is_none()
        {
            return false;
        }
        let Some(site) = inputs.source_plan.call_site(inputs.source_token, id) else {
            return false;
        };
        let Some(key) = site.dispatch_key() else {
            return false;
        };
        let Some(index) = inputs.drop_index else {
            return false;
        };
        key.target() == UnitCallableTarget::Symbol(symbol)
            && site.delegation().is_empty()
            && key.static_self().is_none()
            && key.deinit_owner().is_none()
            && key.type_arguments().is_empty()
            && key.callable_arguments().is_empty()
            && inputs.function_ids.contains_key(key)
            && index.call_loan_count(id, inputs.owned.loans()) == 0
            && index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) == 0
    }
}
