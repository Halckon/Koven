//! Exact generic conditional owned return for the bounded Float and String
//! specializations. The ordinary builder and ADR-0053 retirement rules are unchanged.
use super::{Checker, RefineBody, source_function_identity::source_function_item};
mod explicit_worker;
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        OwnershipBindingKind, UnitConditionalOwnerEdge, UnitConditionalOwnerState, UnitDropPoint,
        UnitDropTarget,
    },
    parser::{
        Expression, FunctionBody, FunctionForm, Item, NameMarker, ParameterModeMarker, Statement,
    },
    type_checking::{
        BuiltinType, CallableResultSource, Copyability, ExpressionCategory, ParameterMode,
        UnitCallableTarget, UnitItemId, UnitStatementId, UnitTypeKind, UnitTypeParameterBound,
    },
};

impl Checker<'_, '_> {
    pub(super) fn tm_x01_conditional(&self) -> bool {
        self.tm_x01_proof().is_some()
    }

    fn tm_x01_proof(&self) -> Option<()> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let names = inputs.names.names();
        let float = typed.types().builtin(BuiltinType::Float)?;
        let string = typed.types().builtin(BuiltinType::String)?;
        let concrete = inputs.return_type;
        if !((concrete == float && typed.copyability(concrete) == Copyability::Copyable)
            || (concrete == string && typed.copyability(concrete) == Copyability::MoveOnly))
        {
            return None;
        }
        let boolean = typed.types().builtin(BuiltinType::Boolean)?;
        if !matches!(
            inputs.body,
            RefineBody::Expression(_) | RefineBody::Block(_)
        ) {
            return None;
        }
        let [flag, left, right] = inputs.parameters.as_slice() else {
            return None;
        };
        let item = inputs.function_item?;
        let index = inputs.drop_index?;
        if inputs.modes.as_slice()
            != [
                ParameterMode::Borrow,
                ParameterMode::Value,
                ParameterMode::Value,
            ]
            || inputs.receiver.is_some()
            || inputs.function_owner.is_some()
            || inputs.static_self.is_some()
            || inputs.borrow_return.is_some()
            || inputs.carrier_return.is_some()
            || inputs.constant_owned.is_some()
            || !inputs.callables.is_empty()
            || inputs.direct_capture_worker.is_some()
            || inputs.substitutions.len() != 1
            || flag == left
            || flag == right
            || left == right
        {
            return None;
        }
        let key = inputs.source_plan.source(inputs.source_token)?;
        let UnitCallableTarget::Declaration(decl) = key.target() else {
            return None;
        };
        let row = names.index().declarations().get(decl.index())?;
        let unit = names
            .index()
            .source_units()
            .get(inputs.source_unit.index())?;
        let name_unit = names.source_units().get(inputs.source_unit.index())?;
        let scope = inputs.scope_span()?;
        if row.id() != decl
            || row.kind() != SymbolKind::Function
            || row.source_unit() != inputs.source_unit
            || unit.id() != inputs.source_unit
            || unit.source_id() != inputs.parsed.source_id()
            || name_unit.source_unit() != inputs.source_unit
            || row.name_span().source_id() != unit.source_id()
            || source_function_item(
                inputs.parsed,
                row.root(),
                row.name_span(),
                item,
                &inputs.body,
            )?
            || key.type_arguments() != [concrete]
            || key.static_self().is_some()
            || key.deinit_owner().is_some()
            || !key.callable_arguments().is_empty()
            || inputs.function_ids.get(key).is_none()
        {
            return None;
        }
        let signature = typed.signatures().declaration(decl)?.callable()?;
        let [parameter] = signature.type_parameters() else {
            return None;
        };
        let [f, a, b] = signature.parameters() else {
            return None;
        };
        let generic = typed.symbol_type(*left)?;
        if signature.target() != UnitCallableTarget::Declaration(decl)
            || signature.name_span() != row.name_span()
            || !signature.has_body()
            || signature.receiver().is_some()
            || signature.extension_receiver_symbol().is_some()
            || signature.result_source() != CallableResultSource::Owned
            || signature.return_type() != generic
            || typed.types().get(generic) != Some(&UnitTypeKind::TypeParameter(*parameter))
            || parameter.source_unit() != inputs.source_unit
            || inputs.substitutions.get(parameter) != Some(&concrete)
            || typed.signatures().type_parameter(*parameter)?.bound() != UnitTypeParameterBound::Any
            || f.ty() != boolean
            || a.ty() != generic
            || b.ty() != generic
        {
            return None;
        }
        let ast = inputs.parsed.ast();
        let Item::Function {
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: source_body,
                    ..
                },
            ..
        } = ast.items().get(item).ok()?.payload()
        else {
            return None;
        };
        let same_body = match (source_body, &inputs.body) {
            (FunctionBody::Expression { expression, .. }, RefineBody::Expression(control)) => {
                expression == control
            }
            (FunctionBody::Block(actual), RefineBody::Block(body)) => actual == body,
            _ => false,
        };
        if !same_body || !matches!(type_parameters.as_slice(), [p] if p.bound.is_none()) {
            return None;
        }
        let [sf, sa, sb] = parameters.as_slice() else {
            return None;
        };
        for (actual, checked, syntax, mode, ownership, ty) in [
            (
                *flag,
                f,
                sf,
                ParameterMode::Borrow,
                OwnershipBindingKind::Shared,
                boolean,
            ),
            (
                *left,
                a,
                sa,
                ParameterMode::Value,
                OwnershipBindingKind::Owned,
                concrete,
            ),
            (
                *right,
                b,
                sb,
                ParameterMode::Value,
                OwnershipBindingKind::Owned,
                concrete,
            ),
        ] {
            let NameMarker::Present(marker) = syntax.name else {
                return None;
            };
            let symbol = name_unit
                .resolution()
                .symbols()
                .get(actual.symbol().index())?;
            if actual.source_unit() != inputs.source_unit
                || symbol.id() != actual.symbol()
                || symbol.kind() != SymbolKind::ValueParameter
                || symbol.is_synthetic()
                || symbol.span() != marker
                || marker.source_id() != unit.source_id()
                || checked.symbol() != Some(actual)
                || checked.span() != syntax.span
                || checked.mode() != mode
                || inputs.owned.binding_kind(actual) != Some(ownership)
                || self.symbol_type(actual) != Some(ty)
                || !matches!(
                    (mode, syntax.mode_marker),
                    (ParameterMode::Borrow, None)
                        | (ParameterMode::Value, Some(ParameterModeMarker::Own(_)))
                )
            {
                return None;
            }
        }
        let control = match inputs.body {
            RefineBody::Expression(control) => control,
            RefineBody::Block(body) => {
                return self.tm_x01_explicit_worker(body, [*flag, *left, *right], boolean, generic);
            }
            _ => return None,
        };
        let node = ast.expressions().get(control).ok()?;
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = node.payload()
        else {
            return None;
        };
        let Statement::Expression { expression: yes } =
            ast.statements().get(*then_branch).ok()?.payload()
        else {
            return None;
        };
        let Statement::Expression { expression: no } = ast.statements().get(*other).ok()?.payload()
        else {
            return None;
        };
        if inputs.typed.expression_type(self.id(control)) != Some(generic)
            || self.expression_type(control) != Some(concrete)
            || typed.expression_category(self.id(control)) != Some(ExpressionCategory::Temporary)
            || typed.ordinary_boolean_outcomes(self.id(*condition)) != (true, true)
            || typed.syntactic_if_outcomes(self.id(control)) != (true, true)
        {
            return None;
        }
        self.tm_x01_source_permutation(
            control,
            [*condition, *yes, *no],
            [*flag, *left, *right],
            boolean,
            generic,
        )?;
        let conditional = inputs.owned.conditional_owners()?;
        let control_id = self.id(control);
        let drops = inputs.owned.drops();
        let point = UnitDropPoint::ControlTransfer(control_id);
        let rows = index.candidates(inputs.names, inputs.source_unit, scope, drops)?;
        let [_, _] = rows.as_slice() else { return None };
        let [a_drop, b_drop] = index.emission_rows(point, drops) else {
            return None;
        };
        if !rows.contains(a_drop) || !rows.contains(b_drop) {
            return None;
        }
        for (id, actual, origin) in [
            (
                *a_drop,
                *right,
                name_unit
                    .resolution()
                    .symbols()
                    .get(right.symbol().index())?
                    .span(),
            ),
            (
                *b_drop,
                *left,
                name_unit
                    .resolution()
                    .symbols()
                    .get(left.symbol().index())?
                    .span(),
            ),
        ] {
            let drop = drops.get(id)?;
            if drop.target() != UnitDropTarget::Named(actual)
                || drop.point() != point
                || drop.value_origin() != origin
                || drop.is_conditional_temporary()
                || !conditional.drops_at(point, actual)
            {
                return None;
            }
        }
        self.tm_x01_closed_worker_points(
            scope,
            item,
            [*then_branch, *other],
            [control, *condition, *yes, *no],
        )
    }

    /// The two authored conditional arms must select a permutation of the
    /// original two owned formals. Source polarity determines each edge's
    /// custody; declaration order still determines retirement order.
    pub(in crate::ssa::refine::subset) fn tm_x01_source_permutation(
        &self,
        control: lang_frontend::ast::ExpressionId,
        expressions: [lang_frontend::ast::ExpressionId; 3],
        roots: [UnitSymbolId; 3],
        boolean: lang_frontend::type_checking::UnitTypeId,
        generic: lang_frontend::type_checking::UnitTypeId,
    ) -> Option<()> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let ast = inputs.parsed.ast();
        let [condition, yes, no] = expressions;
        let [flag, left, right] = roots;
        if left == right
            || flag == left
            || flag == right
            || roots
                .iter()
                .any(|root| root.source_unit() != inputs.source_unit)
        {
            return None;
        }
        let read_root = |expr, template| {
            let node = ast.expressions().get(expr).ok()?;
            let [reference] = self.references_at(node.span()) else {
                return None;
            };
            let UnitReferenceTarget::Symbol(actual) = reference.target() else {
                return None;
            };
            (matches!(node.payload(), Expression::Name)
                && node.span().source_id() == inputs.parsed.source_id()
                && reference.source_unit() == inputs.source_unit
                && actual.source_unit() == inputs.source_unit
                && typed.expression_type(self.id(expr)) == Some(template)
                && typed.expression_category(self.id(expr)) == Some(ExpressionCategory::Place))
            .then_some(*actual)
        };
        let selected = [read_root(yes, generic)?, read_root(no, generic)?];
        if read_root(condition, boolean)? != flag
            || (selected != [left, right] && selected != [right, left])
        {
            return None;
        }
        let conditional = inputs.owned.conditional_owners()?;
        let control_id = self.id(control);
        let first = conditional.edge(UnitConditionalOwnerEdge::Branch {
            control: control_id,
            branch: 0,
        });
        let second = conditional.edge(UnitConditionalOwnerEdge::Branch {
            control: control_id,
            branch: 1,
        });
        if !custody_matches(left, right, selected[0], first, second) {
            return None;
        }
        #[cfg(test)]
        {
            // Even for a reversed source, swapping the actual edges alone
            // cannot satisfy the source-qualified selection proof.
            assert!(!custody_matches(left, right, selected[0], second, first));
            assert!(!custody_matches(left, right, selected[1], first, second));
            assert!(!custody_matches(left, left, selected[0], first, second));
            assert!(!custody_matches(left, flag, selected[0], first, second));
            if let Some(other) = inputs
                .names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|u| u.id() != inputs.source_unit)
            {
                let foreign = UnitSymbolId::new(other.id(), right.symbol());
                assert!(!custody_matches(left, foreign, selected[0], first, second));
            }
        }
        Some(())
    }

    /// Shared source-qualified worker guard, also required by the R08 caller.
    /// Only the independently authenticated expression worker is eligible.
    pub(in crate::ssa::refine::subset) fn tm_x01_closed_worker_points(
        &self,
        scope: lang_frontend::source::Span,
        item: lang_frontend::ast::ItemId,
        branches: [lang_frontend::ast::StatementId; 2],
        expressions: [lang_frontend::ast::ExpressionId; 4],
    ) -> Option<()> {
        self.tm_x01_closed_points(
            scope,
            item,
            &branches,
            &expressions.map(|expr| (expr, true)),
            &[UnitDropPoint::ControlTransfer(self.id(expressions[0]))],
        )
    }

    /// Prove the closed set of authored statement/expression cleanup points.
    /// Expression selection has one transfer; explicit returns have two.
    fn tm_x01_closed_points(
        &self,
        scope: lang_frontend::source::Span,
        item: lang_frontend::ast::ItemId,
        statements: &[lang_frontend::ast::StatementId],
        expressions: &[(lang_frontend::ast::ExpressionId, bool)],
        allowed: &[UnitDropPoint],
    ) -> Option<()> {
        let inputs = self.inputs;
        let typed = inputs.typed;
        let index = inputs.drop_index?;
        let drops = inputs.owned.drops();
        let receiver_drops = inputs.owned.conditional_receiver_drops();
        if !index
            .conditional_candidates(inputs.names, inputs.source_unit, scope, receiver_drops)?
            .is_empty()
        {
            return None;
        }
        let mut points = vec![UnitDropPoint::FunctionEntry(UnitItemId::new(
            inputs.source_unit,
            item,
        ))];
        for &stmt in statements {
            let id = UnitStatementId::new(inputs.source_unit, stmt);
            points.extend([
                UnitDropPoint::AfterStatement(id),
                UnitDropPoint::LoopExit(id),
            ]);
        }
        for &(expr, falls_through) in expressions {
            let id = self.id(expr);
            if typed.expression_falls_through(id) != Some(falls_through)
                || typed.call(id).is_some()
                || typed.result_propagation(id).is_some()
                || index.r05_typed_effect_present(typed, id)
                || index.call_loan_count(id, inputs.owned.loans()) != 0
            {
                return None;
            }
            points.extend([
                UnitDropPoint::AfterExpression(id),
                UnitDropPoint::AfterBinaryOperands(id),
                UnitDropPoint::CallReturn(id),
                UnitDropPoint::ControlTransfer(id),
                UnitDropPoint::LambdaEntry(id),
                UnitDropPoint::BeforeReplacement(id),
                UnitDropPoint::AfterReplacement(id),
            ]);
            for branch in 0..2 {
                points.extend([
                    UnitDropPoint::BranchEntry {
                        control: id,
                        branch,
                    },
                    UnitDropPoint::BranchExit {
                        control: id,
                        branch,
                    },
                ]);
            }
        }
        points
            .into_iter()
            .all(|p| {
                (allowed.contains(&p) || index.emission_rows(p, drops).is_empty())
                    && index
                        .first_conditional_emission(p, receiver_drops)
                        .is_none()
                    && index
                        .direct_call_end_rows(p, inputs.owned.direct_call_loan_ends())
                        .is_empty()
                    && index
                        .binding_end_rows(p, inputs.owned.borrow_results().ends())
                        .is_empty()
            })
            .then_some(())
    }
}

fn custody_matches(
    left: UnitSymbolId,
    right: UnitSymbolId,
    selected_true: UnitSymbolId,
    first: &[(UnitSymbolId, UnitConditionalOwnerState)],
    second: &[(UnitSymbolId, UnitConditionalOwnerState)],
) -> bool {
    use UnitConditionalOwnerState::{Held, Moved};
    left != right
        && left.source_unit() == right.source_unit()
        && (selected_true == left || selected_true == right)
        && if selected_true == left {
            first == [(left, Moved), (right, Held)] && second == [(left, Held), (right, Moved)]
        } else {
            first == [(left, Held), (right, Moved)] && second == [(left, Moved), (right, Held)]
        }
}
