//! Ordinary nullary companion factory of a concrete one-Int-field class.
//! Only nominate the existing body/constructor/call builder after typed source
//! identity checks; the general signature, body, cleanup and SSA gates remain.
use super::*;
use lang_frontend::{
    name_resolution::{Namespace, UnitReferenceTarget},
    type_checking::{CallableResultSource, ExpressionCategory, UnitCallableTarget},
};

impl Checker<'_, '_> {
    fn companion_factory_signature(&self, ty: UnitTypeId, target: UnitCallableTarget) -> bool {
        let Some(int) = self.inputs.typed.types().builtin(BuiltinType::Int) else {
            return false;
        };
        let Some((nominal, arguments)) = self.class_signature(ty) else {
            return false;
        };
        self.closed_nonresource_class(ty)
            && arguments.is_empty()
            && nominal.ty() == ty
            && matches!(self.class_fields(ty).as_deref(), Some([field]) if *field == int)
            && matches!(target, UnitCallableTarget::Symbol(_))
            && nominal.companion_members().iter().any(|member| {
                member.target() == target
                    && member.has_body()
                    && member.receiver().is_none()
                    && member.type_parameters().is_empty()
                    && member.parameters().is_empty()
                    && member.return_type() == ty
                    && member.result_source() == CallableResultSource::Owned
            })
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
        let Some(descriptor) = inputs.typed.construction(self.id(expression)) else {
            return false;
        };
        let [argument] = descriptor.arguments() else {
            return false;
        };
        let value = argument.argument();
        self.companion_factory_signature(inputs.return_type, key.target())
            && key.static_self().is_none()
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
    // not an instance receiver, an unrelated companion, or a same-named function.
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
            || !self.companion_factory_signature(ty, UnitCallableTarget::Symbol(symbol))
        {
            return false;
        }
        let Some((nominal, _)) = self.class_signature(ty) else {
            return false;
        };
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
        if !matches!(qualifier.payload(), Expression::Name)
            || !self.references_at(qualifier.span()).iter().any(|row| {
                row.source_unit() == inputs.source_unit
                    && row.namespace() == Some(Namespace::Type)
                    && row.target() == &UnitReferenceTarget::Declaration(nominal.declaration())
            })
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
            && key.type_arguments().is_empty()
            && key.callable_arguments().is_empty()
            && inputs.function_ids.contains_key(key)
            && index.call_loan_count(id, inputs.owned.loans()) == 0
            && index.direct_call_end_count(id, inputs.owned.direct_call_loan_ends()) == 0
    }
}
