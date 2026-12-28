//! Scalar callable signature and exact owned-entry retirement qualification.
use super::{Checker, RefineBody};
use lang_frontend::{
    parser::{Expression, Statement},
    type_checking::{ParameterMode, UnitTypeId, UnitTypeKind},
};

impl Checker<'_, '_> {
    pub(super) fn linear_scalar_parameters(&self) -> bool {
        use lang_frontend::ownership_checking::OwnershipBindingKind;

        let inputs = self.inputs;
        let mut entry_owner = None;
        for (symbol, mode) in inputs.parameters.iter().zip(&inputs.modes) {
            let Some(ty) = self.symbol_type(*symbol) else {
                return false;
            };
            if !matches!(mode, ParameterMode::Value | ParameterMode::Borrow) {
                return false;
            }
            // SPEC-0962：Char 与浮点和整数一样是按 copy 读取的内建标量。
            if self.nullable_scalar_inner(ty) {
                continue;
            }
            // The shared entry-drop emitter retires one unused pure owner
            // before the scalar body. Do not let a reference to an observed
            // resource (including one contained in a class) qualify this.
            if *mode != ParameterMode::Value
                || !(self.string(ty) || self.closed_nonresource_class(ty))
                || inputs.owned.binding_kind(*symbol) != Some(OwnershipBindingKind::Owned)
                || entry_owner.replace(*symbol).is_some()
            {
                return false;
            }
        }
        entry_owner.is_none_or(|owner| {
            inputs.substitutions.is_empty()
                && inputs
                    .function_item
                    .is_some_and(|item| self.unique_owned_entry_drop(item, owner))
        })
    }

    /// An empty ordinary sink needs only the already checked entry drop.
    pub(in crate::ssa::refine::subset) fn empty_owned_class_sink(&self) -> bool {
        use lang_frontend::ownership_checking::OwnershipBindingKind;

        let inputs = self.inputs;
        let (RefineBody::Block(body), Some(item), [parameter]) = (
            &inputs.body,
            inputs.function_item,
            inputs.parameters.as_slice(),
        ) else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.modes.as_slice() != [ParameterMode::Value]
            || !self.unit(inputs.return_type)
            || inputs.owned.binding_kind(*parameter) != Some(OwnershipBindingKind::Owned)
            || !inputs.parsed.ast().statements().get(*body).is_ok_and(|node| {
                matches!(node.payload(), Statement::Block { elements } if elements.is_empty())
            })
        {
            return false;
        }
        let Some(ty) = self.symbol_type(*parameter) else {
            return false;
        };
        self.closed_nonresource_class(ty) && self.unique_owned_entry_drop(item, *parameter)
    }

    /// An untouched incoming Shared loan needs no local owner retirement.
    /// Only an authenticated ordinary, closed empty block is a new trigger.
    pub(in crate::ssa::refine::subset) fn empty_shared_class_body(&self) -> bool {
        use lang_frontend::{
            name_resolution::SymbolKind,
            ownership_checking::{OwnershipBindingKind, UnitDropPoint},
            parser::{FunctionBody, FunctionForm, Item, NameMarker, ParameterModeMarker},
            type_checking::{
                BuiltinType, Copyability, UnitCallableTarget, UnitItemId, UnitStatementId,
            },
        };

        let inputs = self.inputs;
        let (RefineBody::Block(body), Some(item), [formal], [ParameterMode::Borrow]) = (
            &inputs.body,
            inputs.function_item,
            inputs.parameters.as_slice(),
            inputs.modes.as_slice(),
        ) else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || !inputs.substitutions.is_empty()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || formal.source_unit() != inputs.source_unit
            || inputs.owned.binding_kind(*formal) != Some(OwnershipBindingKind::Shared)
            || inputs.typed.types().get(inputs.return_type)
                != Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        {
            return false;
        }
        let Some(key) = inputs.source_plan.source(inputs.source_token) else {
            return false;
        };
        let UnitCallableTarget::Declaration(declaration) = key.target() else {
            return false;
        };
        if key.is_specialized() || key.deinit_owner().is_some() {
            return false;
        }
        let names = inputs.names.names();
        let Some(selected) = names.index().declarations().get(declaration.index()) else {
            return false;
        };
        if selected.id() != declaration
            || selected.source_unit() != inputs.source_unit
            || selected.root() != item
            || selected.kind() != SymbolKind::Function
        {
            return false;
        }
        let ast = inputs.parsed.ast();
        let (Ok(function), Ok(block)) = (ast.items().get(item), ast.statements().get(*body)) else {
            return false;
        };
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(actual),
                    ..
                },
            ..
        } = function.payload()
        else {
            return false;
        };
        let [parameter] = parameters.as_slice() else {
            return false;
        };
        let NameMarker::Present(marker) = parameter.name else {
            return false;
        };
        if actual != body
            || !type_parameters.is_empty()
            || !matches!(
                parameter.mode_marker,
                None | Some(ParameterModeMarker::Borrow(_))
            )
            || !matches!(block.payload(), Statement::Block { elements } if elements.is_empty())
        {
            return false;
        }
        let Some(source) = names.source_units().get(inputs.source_unit.index()) else {
            return false;
        };
        let Some(indexed_source) = names.index().source_units().get(inputs.source_unit.index())
        else {
            return false;
        };
        let (function_span, block_span) = (function.span(), block.span());
        if source.source_unit() != inputs.source_unit
            || indexed_source.id() != inputs.source_unit
            || indexed_source.source_id() != inputs.parsed.source_id()
            || function_span.source_id() != indexed_source.source_id()
            || block_span.source_id() != indexed_source.source_id()
            || block_span.start() < function_span.start()
            || block_span.end() > function_span.end()
            || inputs
                .references
                .range((block_span.start(), 0)..=(block_span.end(), usize::MAX))
                .next()
                .is_some()
        {
            return false;
        }
        let Some(symbol) = source.resolution().symbols().get(formal.symbol().index()) else {
            return false;
        };
        let Some(ty) = self.symbol_type(*formal) else {
            return false;
        };
        let Some(signature) = inputs
            .typed
            .signatures()
            .declaration(declaration)
            .and_then(|row| row.callable())
        else {
            return false;
        };
        let [checked] = signature.parameters() else {
            return false;
        };
        if symbol.id() != formal.symbol()
            || symbol.kind() != SymbolKind::ValueParameter
            || symbol.span() != marker
            || symbol.is_synthetic()
            || inputs.typed.symbol_type(*formal) != Some(ty)
            || inputs.typed.copyability(ty) != Copyability::MoveOnly
            || !self.closed_nonresource_class(ty)
            || !self.class_signature(ty).is_some_and(|(nominal, args)| {
                args.is_empty() && nominal.type_parameters().is_empty()
            })
            || signature.receiver().is_some()
            || checked.symbol() != Some(*formal)
            || checked.mode() != ParameterMode::Borrow
            || checked.ty() != ty
            || signature.return_type() != inputs.return_type
        {
            return false;
        }

        // Unlike the owned sink, the incoming Shared loan is not ended by
        // the callee. The real ordinary emitter retains its ABI and returns
        // normally; the surrounding signature, body and drop gates still apply.
        let Some(index) = inputs.drop_index else {
            return false;
        };
        let facts = inputs.owned.drops();
        let end_rows = inputs.owned.direct_call_loan_ends();
        let entry = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        let exit = UnitDropPoint::AfterStatement(UnitStatementId::new(inputs.source_unit, *body));
        index
            .candidates(inputs.names, inputs.source_unit, function_span, facts)
            .is_some_and(|rows| rows.is_empty())
            && index
                .conditional_candidates(
                    inputs.names,
                    inputs.source_unit,
                    function_span,
                    inputs.owned.conditional_receiver_drops(),
                )
                .is_some_and(|rows| rows.is_empty())
            && [entry, exit].into_iter().all(|point| {
                index.emission_rows(point, facts).is_empty()
                    && index.direct_call_end_rows(point, end_rows).is_empty()
            })
    }

    pub(in crate::ssa::refine::subset) fn closed_nonresource_class(&self, ty: UnitTypeId) -> bool {
        self.class(ty)
            && self.inputs.typed.is_resource_type(ty) == Some(false)
            && matches!(self.inputs.typed.types().get(ty),
                Some(UnitTypeKind::Nominal { arguments, .. }) if arguments.is_empty())
    }

    fn unique_owned_entry_drop(
        &self,
        item: lang_frontend::ast::ItemId,
        parameter: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{UnitDropPoint, UnitDropTarget},
            type_checking::UnitItemId,
        };
        let inputs = self.inputs;
        let point = UnitDropPoint::FunctionEntry(UnitItemId::new(inputs.source_unit, item));
        let facts = inputs.owned.drops();
        let (rows, fallback) = match inputs.drop_index {
            Some(index) => (index.emission_rows(point, facts), &[][..]),
            None => (&[][..], facts),
        };
        let mut entry = rows
            .iter()
            .filter_map(|&row| facts.get(row))
            .chain(fallback)
            .filter(|fact| fact.point() == point);
        entry.next().is_some_and(|drop| {
            drop.target() == UnitDropTarget::Named(parameter) && !drop.is_conditional_temporary()
        }) && entry.next().is_none()
    }

    /// Direct owner transfer requires no ambient route trigger. The
    /// ordinary body/signature and drop checks remain authoritative. A concrete
    /// class may also coexist with a distinct, exactly retired entry owner.
    pub(in crate::ssa::refine::subset) fn direct_owned_parameter_identity(&self) -> bool {
        use lang_frontend::{
            ownership_checking::OwnershipBindingKind, type_checking::ExpressionCategory,
        };

        let inputs = self.inputs;
        let RefineBody::Expression(expression) = inputs.body else {
            return false;
        };
        let Some(parameter) = self.reference(expression) else {
            return false;
        };
        let Some(item) = inputs.function_item else {
            return false;
        };
        if inputs.receiver.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.parameters.len() != inputs.modes.len()
            || !inputs
                .parameters
                .iter()
                .zip(&inputs.modes)
                .all(|(&symbol, &mode)| {
                    mode == ParameterMode::Value
                        && inputs.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Owned)
                })
            || inputs.typed.expression_category(self.id(expression))
                != Some(ExpressionCategory::Place)
            || !matches!(
                inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(expression)
                    .ok()
                    .map(|node| node.payload()),
                Some(Expression::Name)
            )
        {
            return false;
        }
        let Some(original) = inputs.typed.symbol_type(parameter) else {
            return false;
        };
        let concrete = inputs.return_type;
        if inputs.typed.expression_type(self.id(expression)) != Some(original)
            || self.symbol_type(parameter) != Some(concrete)
        {
            return false;
        }
        if inputs.substitutions.is_empty() {
            if original != concrete {
                return false;
            }
            return match inputs.parameters.as_slice() {
                [only] => {
                    *only == parameter
                        && (self.string(concrete) || self.closed_nonresource_class(concrete))
                }
                [first, second] if self.closed_nonresource_class(concrete) => {
                    let retired = match (*first == parameter, *second == parameter) {
                        (true, false) => *second,
                        (false, true) => *first,
                        _ => return false,
                    };
                    self.symbol_type(retired)
                        .is_some_and(|ty| self.closed_nonresource_class(ty))
                        && self.unique_owned_entry_drop(item, retired)
                }
                _ => false,
            };
        }
        let Some(UnitTypeKind::TypeParameter(type_parameter)) = inputs.typed.types().get(original)
        else {
            return false;
        };
        inputs.parameters.as_slice() == [parameter]
            && inputs.substitutions.len() == 1
            && inputs.substitutions.get(type_parameter) == Some(&concrete)
            && (self.string(concrete) || self.closed_nonresource_class(concrete))
    }
}
