//! Exact mixed plain-List and authorized Carrier prefix.
use super::*;

#[derive(Clone, Debug)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct MixedRangeSite {
    pub outer: UnitExpressionId,
    pub left: UnitExpressionId,
    pub carrier: UnitExpressionId,
    pub upstream: UnitExpressionId,
    pub control: UnitExpressionId,
    pub exit: UnitExpressionId,
    pub origins: [UnitSymbolId; 2],
    pub moves: Option<[UnitExpressionId; 2]>,
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn consider_mixed_range_return(
        &mut self,
        outer: ExpressionId,
        state: &State,
    ) {
        let Some(site) = self.mixed_return_candidate(outer, state) else {
            return;
        };
        if site.moves.is_none() {
            self.mixed_single_backing_sites
                .entry(site.outer)
                .and_modify(|prior| *prior = None)
                .or_insert(Some(site));
            return;
        }
        self.mixed_range_returns
            .entry(site.outer)
            .and_modify(|row| *row = None)
            .or_insert(Some(site));
    }

    pub(in crate::ownership_checking::compilation_unit::dataflow) fn mixed_site(
        &self,
        outer: UnitExpressionId,
    ) -> Option<&MixedRangeSite> {
        self.mixed_single_backing_sites
            .get(&outer)
            .and_then(Option::as_ref)
            .or_else(|| {
                self.mixed_range_returns
                    .get(&outer)
                    .and_then(Option::as_ref)
            })
    }

    fn mixed_return_candidate(&self, outer: ExpressionId, state: &State) -> Option<MixedRangeSite> {
        // The paired Range selector is an exact typed control/parameter-mode
        // classifier. Its separate homogeneous-source gate is not used here.
        let ([a, b], control, exit) = self.paired_range_return_site(outer)?;
        let call = self.unit_expression(outer);
        let typed = self.typed.call(call)?;
        let [left, right, _] = typed.arguments() else {
            return None;
        };
        let int_shape = |ty, family| {
            let Some(UnitTypeKind::Intrinsic {
                constructor,
                arguments,
            }) = self.typed.types().get(ty)
            else {
                return false;
            };
            *constructor == family
                && matches!(arguments.as_slice(), [element]
                if self.typed.types().get(*element) == Some(&UnitTypeKind::Builtin(BuiltinType::Int)))
        };
        if !int_shape(left.parameter_type(), IntrinsicTypeConstructor::List)
            || !int_shape(right.parameter_type(), IntrinsicTypeConstructor::View)
            || self.typed.expression_type(self.unit_expression(b.value))
                != Some(right.parameter_type())
            || self
                .typed
                .call(self.unit_expression(b.value))?
                .range_construction()
                .is_some()
        {
            return None;
        }
        let first = self.qualified_list_return_root(a.value, left.parameter_type())?;
        let right_carrier = self.inline_range_carrier(b.value, Destination::Call(outer), None)?;
        let root = self
            .place(self.borrowed_call_source(right_carrier.producer)?)
            .ok()??;
        let second = root.root();
        if !root.is_root()
            || [first, second].iter().any(|root| {
                !self.formed_owned_locals.contains(root)
                    || state.moved.contains_key(root)
                    || state.non_owning.contains_key(root)
                    || state.borrow_bindings.contains_key(root)
            })
        {
            return None;
        }
        let moves = if first == second {
            let scope = self
                .active_same_backing_scope()
                .filter(|scope| scope.mixed() && scope.consumer() == call)?;
            if !scope.bind_owner(first) {
                return None;
            }
            None
        } else {
            Some(self.mixed_range_tail(call, [first, second], left.parameter_type())?)
        };
        Some(MixedRangeSite {
            outer: call,
            left: self.unit_expression(a.value),
            carrier: self.unit_expression(b.value),
            upstream: self.unit_expression(right_carrier.producer),
            control,
            exit,
            origins: [first, second],
            moves,
        })
    }
    pub(super) fn mixed_range_tail(
        &self,
        outer: UnitExpressionId,
        roots: [UnitSymbolId; 2],
        list: UnitTypeId,
    ) -> Option<[UnitExpressionId; 2]> {
        use crate::parser::{FunctionBody, FunctionForm, Item, Statement};
        let ast = self.parsed.ast();
        let expression = |statement| match ast.statements().get(statement).ok()?.payload() {
            Statement::Expression { expression } => Some(*expression),
            _ => None,
        };
        let sites = self.mixed_range_tails.get_or_init(|| {
            self.parsed
                .roots()
                .iter()
                .filter_map(|&item| {
                    let Item::Function {
                        extension_receiver: None,
                        type_parameters,
                        parameters,
                        form:
                            FunctionForm::Explicit {
                                body: FunctionBody::Block(body),
                                ..
                            },
                        ..
                    } = ast.items().get(item).ok()?.payload()
                    else {
                        return None;
                    };
                    if !type_parameters.is_empty() || parameters.len() != 1 {
                        return None;
                    }
                    let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload()
                    else {
                        return None;
                    };
                    let [_, _, _, call, left, right] = elements.as_slice() else {
                        return None;
                    };
                    Some((
                        self.unit_expression(expression(*call)?),
                        [expression(*left)?, expression(*right)?],
                    ))
                })
                .collect()
        });
        let [left, right] = *sites.get(&outer)?;
        let exact = |call, root| {
            let Expression::Call { arguments, .. } = ast.expressions().get(call).ok()?.payload()
            else {
                return None;
            };
            let [argument] = arguments.as_slice() else {
                return None;
            };
            let typed = self.typed.call(self.unit_expression(call))?;
            let [mapping] = typed.arguments() else {
                return None;
            };
            let place = self.place(argument.value).ok()??;
            (matches!(typed.target(), UnitCallTarget::Declaration(_))
                && !typed.aborts()
                && typed.instance().type_arguments().is_empty()
                && typed.receiver().is_none()
                && typed.result_source() == CallableResultSource::Owned
                && self.typed.types().get(typed.return_type())
                    == Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
                && mapping.argument_index() == 0
                && mapping.parameter_index() == 0
                && mapping.mode() == ParameterMode::Value
                && !mapping.crosses_thread()
                && mapping.parameter_type() == list
                && argument.named_prefix.is_none()
                && argument.mode_marker.is_none()
                && matches!(
                    ast.expressions().get(argument.value).ok()?.payload(),
                    Expression::Name
                )
                && place.is_root()
                && place.root() == root)
                .then(|| self.unit_expression(argument.value))
        };
        Some([exact(left, roots[0])?, exact(right, roots[1])?])
    }
}
