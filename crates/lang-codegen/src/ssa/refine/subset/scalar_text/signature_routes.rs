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
