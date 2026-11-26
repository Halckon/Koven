//! Exact jointly verified prefix of a plain call with two distinct List sources.
use super::*;

#[cfg(test)]
pub(in crate::ownership_checking::compilation_unit::dataflow) mod work;

#[derive(Clone, Copy)]
pub(in crate::ownership_checking::compilation_unit::dataflow) struct Pair {
    pub operands: [UnitExpressionId; 2],
    pub control: ExpressionId,
    pub exit: ExpressionId,
}

impl Checker<'_> {
    pub(in crate::ownership_checking::compilation_unit::dataflow) fn list_return_pair(
        &self,
        qualified: UnitExpressionId,
    ) -> Option<Pair> {
        if qualified.source_unit() != self.source_unit {
            return None;
        }
        let outer = qualified.expression();
        if !matches!(self.plain_call_arguments(outer), Some([_, _, _])) {
            return None;
        }
        if let Some(cached) = self.list_return_pairs.borrow().get(&qualified).copied() {
            return cached;
        }
        #[cfg(test)]
        work::visit(work::Lane::Qualification);
        let candidate = self.qualify_list_return_pair(outer);
        self.list_return_pairs
            .borrow_mut()
            .insert(qualified, candidate);
        candidate
    }

    fn qualify_list_return_pair(&self, outer: ExpressionId) -> Option<Pair> {
        let [left, right, control] = self.plain_call_arguments(outer)? else {
            return None;
        };
        let call = self.typed.call(self.unit_expression(outer))?;
        let [a, b, c] = call.arguments() else {
            return None;
        };
        if !plain_owned_call(call)
            || !self.builtin_expression(outer, BuiltinType::Unit)
            || a.parameter_type() != b.parameter_type()
            || ![a, b, c]
                .iter()
                .zip([
                    ParameterMode::Borrow,
                    ParameterMode::Borrow,
                    ParameterMode::Value,
                ])
                .enumerate()
                .all(|(i, (mapping, mode))| {
                    mapping.argument_index() == i
                        && mapping.parameter_index() == i
                        && mapping.mode() == mode
                        && !mapping.crosses_thread()
                })
            || self.typed.types().get(c.parameter_type())
                != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }
        let list = a.parameter_type();
        let UnitTypeKind::Intrinsic {
            constructor: IntrinsicTypeConstructor::List,
            arguments,
        } = self.typed.types().get(list)?
        else {
            return None;
        };
        let [element] = arguments.as_slice() else {
            return None;
        };
        if self.typed.types().get(*element) != Some(&UnitTypeKind::Builtin(BuiltinType::Int)) {
            return None;
        }
        let root_for = |inner: ExpressionId, permit_entry: bool| {
            let [source] = self.plain_call_arguments(inner)? else {
                return None;
            };
            let inner_id = self.unit_expression(inner);
            let typed = self.typed.call(inner_id)?;
            let [mapping] = typed.arguments() else {
                return None;
            };
            if typed.aborts()
                || typed.receiver().is_some()
                || !matches!(typed.target(), UnitCallTarget::Declaration(_))
                || typed.borrow_return()?.origin() != BorrowReturnOrigin::Parameter(0)
                || mapping.mode() != ParameterMode::Borrow
                || mapping.crosses_thread()
                || mapping.argument_index() != 0
                || mapping.parameter_index() != 0
                || mapping.parameter_type() != list
                || self.typed.expression_type(inner_id) != Some(list)
                || !matches!(self.probe_expression(source.value), Some(Expression::Name))
            {
                return None;
            }
            let place = self.place(source.value).ok()??;
            let root = place.root();
            let kind = self.symbol_kind(root);
            (place.is_root()
                && (kind == Some(SymbolKind::Variable)
                    || (permit_entry && kind == Some(SymbolKind::ValueParameter)))
                && self.typed.symbol_type(root) == Some(list))
            .then_some(root)
        };
        let (x, y) = (root_for(left.value, true)?, root_for(right.value, false)?);
        if x == y {
            return None;
        }

        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = self.probe_expression(control.value)?
        else {
            return None;
        };
        let (returned, returns_int, dynamic) = self.return_and_integer(*then_branch, *other)?;
        if returns_int
            || dynamic.is_some()
            || !matches!(self.probe_expression(*condition), Some(Expression::Name))
            || !self.builtin_expression(*condition, BuiltinType::Boolean)
        {
            return None;
        }
        let ast = self.parsed.ast();
        let flag_span = ast.expressions().get(*condition).ok()?.span();
        let flag = self.reference_symbol(flag_span)?;
        let valid_tail = |statement: StatementId, owner: UnitSymbolId| {
            let Some(call) = self.probe_expression_statement(statement) else {
                return false;
            };
            let Some([argument]) = self.plain_call_arguments(call) else {
                return false;
            };
            let Some(typed) = self.typed.call(self.unit_expression(call)) else {
                return false;
            };
            plain_owned_call(typed)
                && self.builtin_expression(call, BuiltinType::Unit)
                && matches!(typed.arguments(), [mapping] if mapping.mode() == ParameterMode::Value
                    && mapping.parameter_type() == list && !mapping.crosses_thread()
                    && mapping.argument_index() == 0 && mapping.parameter_index() == 0)
                && matches!(
                    self.probe_expression(argument.value),
                    Some(Expression::Name)
                )
                && self
                    .place(argument.value)
                    .ok()
                    .flatten()
                    .is_some_and(|p| p.is_root() && p.root() == owner)
        };
        let caller_is_exact = (|| {
            let qualified = self.unit_expression(outer);
            let &item = self
                .direct_return_borrow_callers
                .get_or_init(|| self.index_direct_return_callers())
                .get(&qualified)?;
            let item = ast.items().get(item).ok()?;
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
            } = item.payload()
            else {
                return None;
            };
            let Statement::Block { elements } = ast.statements().get(*body).ok()?.payload() else {
                return None;
            };
            let flag_matches = |parameter: &crate::parser::ValueParameter| {
                parameter.mode_marker.is_none()
                    && self.marker_symbol(parameter.name).copied() == Some(flag)
            };
            let (second, call_site, tx, ty) = match (parameters.as_slice(), elements.as_slice()) {
                ([parameter], [first, second, call_site, tx, ty])
                    if flag_matches(parameter)
                        && self.local_return_borrow_owner(
                            *first,
                            x,
                            LocalOwnerForm::LiteralOnly,
                        ) =>
                {
                    (second, call_site, tx, ty)
                }
                ([parameter, left_owner], [second, call_site, tx, ty])
                    if flag_matches(parameter)
                        && matches!(left_owner.mode_marker, Some(ParameterModeMarker::Own(_)))
                        && self.marker_symbol(left_owner.name).copied() == Some(x)
                        && self.symbol_kind(x) == Some(SymbolKind::ValueParameter)
                        && self.typed.type_ref_type(UnitTypeRefId::new(
                            self.source_unit,
                            left_owner.type_ref,
                        )) == Some(list)
                        && self.bindings.get(&x).is_some_and(|binding| {
                            binding.kind() == crate::ownership_checking::OwnershipBindingKind::Owned
                        }) =>
                {
                    (second, call_site, tx, ty)
                }
                _ => return None,
            };
            (type_parameters.is_empty()
                && self.probe_expression_statement(*call_site) == Some(outer)
                && self.local_return_borrow_owner(*second, y, LocalOwnerForm::LiteralOnly)
                && valid_tail(*tx, x)
                && valid_tail(*ty, y))
            .then_some(())
        })();
        caller_is_exact.map(|()| Pair {
            operands: [
                self.unit_expression(left.value),
                self.unit_expression(right.value),
            ],
            control: control.value,
            exit: returned,
        })
    }
}

fn plain_owned_call(call: &crate::type_checking::UnitCallDescriptor) -> bool {
    matches!(call.target(), UnitCallTarget::Declaration(_))
        && call.receiver().is_none()
        && call.instance().type_arguments().is_empty()
        && !call.aborts()
        && call.result_source() == CallableResultSource::Owned
}
