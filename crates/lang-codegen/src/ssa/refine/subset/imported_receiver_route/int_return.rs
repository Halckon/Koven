//! Exact ordinary Borrow entry-loan forwarding to an already proved direct Int getter.
use super::*;
use lang_frontend::{
    name_resolution::SymbolKind,
    parser::{FunctionBody, FunctionForm, NameMarker},
    type_checking::UnitItemId,
};

impl Checker<'_, '_> {
    pub(super) fn imported_receiver_int_return(&self) -> Option<()> {
        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return None;
        };
        let [root] = inputs.parameters.as_slice() else {
            return None;
        };
        let int = inputs.typed.types().builtin(BuiltinType::Int)?;
        let item = inputs.function_item?;
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return None;
        };
        if inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs.modes.as_slice() != [ParameterMode::Borrow]
            || inputs.return_type != int
            || key.is_specialized()
            || key.deinit_owner().is_some()
            || !inputs.function_ids.contains_key(key)
        {
            return None;
        }
        let names = inputs.names.names();
        let record = names.index().declarations().get(declaration.index())?;
        let source = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        if record.id() != declaration
            || record.kind() != SymbolKind::Function
            || record.source_unit() != inputs.source_unit
            || source.id() != inputs.source_unit
            || source.source_id() != inputs.parsed.source_id()
            || super::super::source_function_identity::source_function_item(
                inputs.parsed,
                record.root(),
                record.name_span(),
                item,
                &inputs.body,
            )?
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let function = ast.items().get(item).ok()?;
        let Item::Function {
            parameters,
            type_parameters,
            extension_receiver: None,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    ..
                },
            ..
        } = function.payload()
        else {
            return None;
        };
        let [parameter] = parameters.as_slice() else {
            return None;
        };
        let NameMarker::Present(parameter_name) = parameter.name else {
            return None;
        };
        let ty = self.symbol_type(*root)?;
        let signature = inputs
            .typed
            .signatures()
            .declaration(declaration)?
            .callable()?;
        let [formal] = signature.parameters() else {
            return None;
        };
        let index = inputs.single_receiver_facts?;
        if parameter.mode_marker.is_some()
            || !type_parameters.is_empty()
            || formal.symbol() != Some(*root)
            || formal.mode() != ParameterMode::Borrow
            || formal.ty() != ty
            || formal.name()? != inputs.sources.slice(parameter_name).ok()?
            || signature.target() != key.target()
            || signature.name_span() != record.name_span()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || !signature.type_parameters().is_empty()
            || !signature.has_body()
            || signature.result_source() != CallableResultSource::Owned
            || signature.return_type() != int
            || index.binding(inputs.owned, *root)?.kind() != OwnershipBindingKind::Shared
            || !self.closed_nonresource_class(ty)
            || self.copyability_of(ty) != Copyability::MoveOnly
        {
            return None;
        }
        let call_node = ast.expressions().get(expression).ok()?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = call_node.payload()
        else {
            return None;
        };
        let Expression::Member {
            receiver: actual,
            name_span,
            safe: false,
            ..
        } = ast.expressions().get(*callee).ok()?.payload()
        else {
            return None;
        };
        let root_node = ast.expressions().get(*actual).ok()?;
        let root_id = self.id(*actual);
        let call_id = self.id(expression);
        let call = inputs.typed.call(call_id)?;
        let receiver = call.receiver()?;
        let UnitCallTarget::Symbol(member) = call.target() else {
            return None;
        };
        let site = inputs.source_plan.call_site(inputs.source_token, call_id)?;
        let dispatch = site.dispatch_key()?;
        if !matches!(root_node.payload(), Expression::Name)
            || self.reference(*actual) != Some(*root)
            || !arguments.is_empty()
            || !type_arguments.is_empty()
            || !call.arguments().is_empty()
            || call.expression() != call_id
            || !call.instance().type_arguments().is_empty()
            || call.aborts()
            || call.prints_line()
            || call.text_primitive().is_some()
            || call.result_source() != CallableResultSource::Owned
            || call.return_type() != int
            || self.expression_type(expression) != Some(int)
            || receiver.mode() != ParameterMode::Borrow
            || receiver.category() != ExpressionCategory::Place
            || receiver.origin() != UnitCallReceiverOrigin::Expression(root_id)
            || receiver.is_qualified_super()
            || receiver.ty() != ty
            || inputs.typed.expression_type(root_id) != Some(ty)
            || inputs.owned.call_may_dispatch(call_id) != Some(true)
            || dispatch.target() != UnitCallableTarget::Symbol(member)
            || dispatch.is_specialized()
            || dispatch.deinit_owner().is_some()
            || !inputs.function_ids.contains_key(dispatch)
            || !site.delegation().is_empty()
        {
            return None;
        }
        // Resolve the selected target within the bounded authored nominal.
        // The getter proof independently checks the whole approved shape.
        let (nominal, _) = self.class_signature(ty)?;
        let owner = nominal.declaration();
        let owner_record = names.index().declarations().get(owner.index())?;
        if owner_record.source_unit() != inputs.source_unit
            || member.source_unit() != inputs.source_unit
            || !matches!(
                (nominal.fields().len(), nominal.members().len()),
                (1 | 2, 1) | (1, 2)
            )
        {
            return None;
        }
        let Item::Classifier(class) = ast.items().get(owner_record.root()).ok()?.payload() else {
            return None;
        };
        let signature = nominal
            .members()
            .iter()
            .find(|candidate| candidate.target() == UnitCallableTarget::Symbol(member))?;
        let roots = &class.body.as_ref()?.members;
        if roots.len() != nominal.members().len() {
            return None;
        }
        let mut matching = roots.iter().filter(|&&root| {
            ast.items().get(root).is_ok_and(|node| {
                matches!(node.payload(), Item::Function { name: NameMarker::Present(at), .. } if *at == signature.name_span())
            })
        });
        let member_root = matching.next()?;
        if matching.next().is_some() {
            return None;
        }
        let Item::Function {
            name: NameMarker::Present(method_name),
            form:
                FunctionForm::Explicit {
                    body:
                        FunctionBody::Expression {
                            expression: field, ..
                        },
                    ..
                },
            ..
        } = ast.items().get(*member_root).ok()?.payload()
        else {
            return None;
        };
        if inputs.sources.slice(*name_span).ok()? != inputs.sources.slice(*method_name).ok()? {
            return None;
        }
        self.prove_direct_int_getter(member, owner, ty, *member_root, *field)?;

        // A CallReturn certificate identifies the shared *use* of the
        // imported entry loan, never a new loan or a physical retirement.
        let fact = index.receiver(inputs.owned, call_id)?;
        let end = index.unique_call_return_end(inputs.owned, call_id)?;
        let point = UnitDropPoint::CallReturn(call_id);
        if fact.call() != call_id
            || fact.kind() != UnitReceiverOwnershipKind::SharedLoan
            || fact.source() != receiver.origin()
            || fact.receiver_type() != ty
            || fact.is_receiver_reservation()
            || fact.activation_point().is_some()
            || !matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place)
                if place.is_root() && place.root() == *root)
            || fact.begin_span() != root_node.span()
            || fact.end_span() != call_node.span()
            || end.receiver() != fact
            || end.point() != point
        {
            return None;
        }
        let drops = inputs.drop_index?;
        let facts = inputs.owned.drops();
        let ends = inputs.owned.direct_call_loan_ends();
        let binding_ends = inputs.owned.borrow_results().ends();
        (drops.call_loan_count(call_id, inputs.owned.loans()) == 0
            && drops
                .candidates(inputs.names, inputs.source_unit, function.span(), facts)?
                .is_empty()
            && drops
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    function.span(),
                    inputs.owned.conditional_receiver_drops(),
                )?
                .is_empty()
            && [
                UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item)),
                point,
                UnitDropPoint::AfterExpression(call_id),
                UnitDropPoint::AfterExpression(root_id),
            ]
            .into_iter()
            .all(|point| {
                drops.emission_rows(point, facts).is_empty()
                    && drops.direct_call_end_rows(point, ends).is_empty()
                    && drops.binding_end_rows(point, binding_ends).is_empty()
            }))
        .then_some(())
    }
}
