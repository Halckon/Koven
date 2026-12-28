//! Settle the two real retained roots of one direct returned Result capture choice.
//! This is ordinary BranchExit cleanup, not an inferred owner phi or layout grant.
use super::*;
use crate::{
    name_resolution::{ScopeKind, SymbolKind, UnitReferenceTarget},
    ownership_checking::{OwnershipBindingKind, UnitDropTarget},
    parser::NameMarker,
    source::Span,
    type_checking::{
        BuiltinType, NominalKind, UnitAggregateProjectionReceiver, UnitConstructionTarget,
    },
};

// Ordinary function parameter capability is published from the typed callable
// signature by collect_callable_bindings, not the body_parameter_modes table
// reserved for lambda/missing-name parameters. Bind that exact descriptor to
// the actual same-source authored ValueParameter record, with no source scan.
fn ordinary_formal(
    checker: &Checker<'_>,
    symbol: UnitSymbolId,
    kind: OwnershipBindingKind,
) -> Option<Span> {
    if symbol.source_unit() != checker.source_unit {
        return None;
    }
    let source = checker
        .names
        .source_units()
        .get(symbol.source_unit().index())?;
    let resolution = source.resolution();
    let formal = resolution.symbols().get(symbol.symbol().index())?;
    let binding = checker.bindings.get(&symbol)?;
    let name = formal.span();
    let declared = binding.declaration_span();
    (source.source_unit() == checker.source_unit
        && resolution.source_id() == checker.parsed.source_id()
        && formal.id() == symbol.symbol()
        && !formal.is_synthetic()
        && formal.kind() == SymbolKind::ValueParameter
        && binding.symbol() == symbol
        && binding.kind() == kind
        && name.source_id() == resolution.source_id()
        && declared.source_id() == name.source_id()
        && declared.start() <= name.start()
        && name.end() <= declared.end())
    .then_some(name)
}

// The active block item may also belong to a member or companion. Authenticate
// its exact authored file-scope function via the source indexes; receiver
// discovery scans all nominal members and is not this source contract.
fn ordinary_file_function(checker: &Checker<'_>, marker: NameMarker) -> Option<()> {
    let NameMarker::Present(name) = marker else {
        return None;
    };
    let symbol = *checker.marker_symbol(marker)?;
    if symbol.source_unit() != checker.source_unit {
        return None;
    }
    let source = checker
        .names
        .source_units()
        .get(symbol.source_unit().index())?;
    let resolution = source.resolution();
    let function = resolution.symbols().get(symbol.symbol().index())?;
    let scope = resolution.scopes().get(function.scope().index())?;
    (source.source_unit() == checker.source_unit
        && resolution.source_id() == checker.parsed.source_id()
        && function.id() == symbol.symbol()
        && !function.is_synthetic()
        && function.kind() == SymbolKind::Function
        && function.span() == name
        && name.source_id() == resolution.source_id()
        && scope.id() == function.scope()
        && scope.kind() == ScopeKind::File
        && scope.parent().is_none())
    .then_some(())
}

impl DropPlanner<'_, '_> {
    pub(super) fn settle_returned_result_capture_choice(
        &mut self,
        id: ExpressionId,
        incoming: &ValueState,
        arms: &mut [ValueState],
        facts_start: usize,
    ) {
        let Some(roots) = self.returned_result_capture_roots(id, incoming, arms, facts_start)
        else {
            return;
        };

        // Only the source-qualified actual surviving original generation can be
        // retired. The selected root has already been removed by the unique
        // Move formation in that arm. Use the normal protected drop path.
        for (index, (state, retained)) in arms.iter_mut().zip(roots).enumerate() {
            let before = self.facts.len();
            self.drop_named(
                PlannerDropPoint::BranchExit {
                    control: id,
                    branch: index,
                },
                retained.symbol,
                state,
            );
            let [row] = &self.facts[before..] else {
                self.defer_resource(id);
                return;
            };
            let actual = row.into_unit(self.checker.source_unit);
            if actual.point()
                != (PlannerDropPoint::BranchExit {
                    control: id,
                    branch: index,
                })
                .into_unit(self.checker.source_unit)
                || actual.target() != UnitDropTarget::Named(retained.symbol)
                || actual.value_origin() != retained.origin
                || !state.values.is_empty()
            {
                // A failed protected drop must never license a partial join.
                self.defer_resource(id);
                return;
            }
        }
    }

    fn returned_result_capture_roots(
        &self,
        id: ExpressionId,
        incoming: &ValueState,
        arms: &[ValueState],
        facts_start: usize,
    ) -> Option<[OwnedValue; 2]> {
        let checker = self.checker;
        let typed = checker.typed;
        let q = |e| checker.unit_expression(e);
        let ast = checker.parsed.ast();
        if checker.constant_control
            || !checker.diagnostics.is_empty()
            || !self.loop_boundaries.is_empty()
            || !self.facts.get(facts_start..)?.is_empty()
            || self.control_result_usage(id) != DropExpressionUse::Consume
            || !super::super::partial_resource::settled(incoming)
            || incoming.lambda.is_some()
        {
            return None;
        }
        let [left, right] = incoming.values.as_slice() else {
            return None;
        };
        let [then, otherwise] = arms else { return None };
        if left.symbol == right.symbol
            || [left, right].iter().any(|owner| {
                owner.scope_depth != 0
                    || owner.indexed_generation.is_some()
                    || ordinary_formal(checker, owner.symbol, OwnershipBindingKind::Owned)
                        != Some(owner.declaration)
                    || owner.origin != owner.declaration
            })
            || ![then, otherwise].iter().all(|state| {
                super::super::partial_resource::settled(state) && state.lambda.is_none()
            })
            || then.values.as_slice() != std::slice::from_ref(right)
            || otherwise.values.as_slice() != std::slice::from_ref(left)
        {
            return None;
        }

        // Authenticate that the actual direct function exit returns the very
        // Ok construction containing this split, with no later suffix.
        let tail = self.function_tail?;
        let Expression::Return {
            value: Some(value), ..
        } = ast.expressions().get(tail).ok()?.payload()
        else {
            return None;
        };
        let construction = typed.construction(q(*value))?;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(construction.result_type())?
        else {
            return None;
        };
        let [success, error] = arguments.as_slice() else {
            return None;
        };
        if checker.names.builtin_result_declaration()? != *declaration
            || typed.types().get(*error) != Some(&UnitTypeKind::Builtin(BuiltinType::String))
        {
            return None;
        }
        let UnitConstructionTarget::EnumCase(target) = construction.target() else {
            return None;
        };
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        let [success_parameter, _] = nominal.type_parameters() else {
            return None;
        };
        let success_case = nominal
            .enum_cases()
            .iter()
            .find(|case| case.value_symbol() == target)?;
        let [field] = success_case.payloads() else {
            return None;
        };
        let [operand] = construction.arguments() else {
            return None;
        };
        if !matches!(typed.types().get(field.ty()), Some(UnitTypeKind::TypeParameter(p)) if p == success_parameter)
            || operand.parameter_symbol() != Some(field.symbol())
            || operand.argument() != q(id)
            || operand.parameter_type() != *success
            || operand.parameter_index() != 0
            || operand.evaluation_index() != 0
            || typed.expression_type(q(id))? != *success
        {
            return None;
        }
        let UnitTypeKind::Function {
            move_only: true,
            parameters,
            return_type,
        } = typed.types().get(*success)?
        else {
            return None;
        };
        if !parameters.is_empty()
            || typed.types().get(*return_type) != Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        {
            return None;
        }

        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(else_branch),
            ..
        } = ast.expressions().get(id).ok()?.payload()
        else {
            return None;
        };
        let condition_node = ast.expressions().get(*condition).ok()?;
        if !matches!(condition_node.payload(), Expression::Name)
            || checker.is_constant_use(*condition)
            || checker.ordinary_condition_outcomes(*condition) != (true, true)
            || typed.expression_type(q(*condition))
                != Some(typed.types().builtin(BuiltinType::Boolean)?)
        {
            return None;
        }
        let [reference] = checker
            .names
            .references_at(checker.source_unit, condition_node.span())
        else {
            return None;
        };
        let UnitReferenceTarget::Symbol(selector_symbol) = *reference.target() else {
            return None;
        };
        let selector = checker.place(*condition).ok()??;
        if reference.source_unit() != checker.source_unit
            || reference.span() != condition_node.span()
            || checker.reference_symbol(condition_node.span()) != Some(selector_symbol)
            || !selector.is_root()
            || selector.root() != selector_symbol
            || ordinary_formal(checker, selector_symbol, OwnershipBindingKind::Shared).is_none()
            || [left.symbol, right.symbol].contains(&selector_symbol)
        {
            return None;
        }
        // All three identities belong to the exact current block function,
        // not an enclosing or unrelated same-spelled formal.
        let Item::Function {
            name,
            extension_receiver: None,
            parameters,
            type_parameters,
            ..
        } = ast.items().get(self.function_block_item?).ok()?.payload()
        else {
            return None;
        };
        let [p0, p1, p2] = parameters.as_slice() else {
            return None;
        };
        if !type_parameters.is_empty() {
            return None;
        }
        ordinary_file_function(checker, *name)?;
        let authored = [
            *checker.marker_symbol(p0.name)?,
            *checker.marker_symbol(p1.name)?,
            *checker.marker_symbol(p2.name)?,
        ];
        if ![selector_symbol, left.symbol, right.symbol]
            .iter()
            .all(|symbol| authored.contains(symbol))
        {
            return None;
        }

        let root_type = typed.symbol_type(left.symbol)?;
        if typed.symbol_type(right.symbol)? != root_type
            || typed.is_resource_type(root_type) != Some(true)
        {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(root_type)?
        else {
            return None;
        };
        if !arguments.is_empty()
            || typed
                .signatures()
                .declaration(*declaration)?
                .nominal()?
                .kind()
                != NominalKind::Class
        {
            return None;
        }

        // A single actual capture of the same concrete class and the identical
        // field read; equal function signatures alone do not certify an env.
        let mut reader_field = None;
        for (branch, root) in [*then_branch, *else_branch].into_iter().zip([left, right]) {
            let Statement::ControlBody { elements } = ast.statements().get(branch).ok()?.payload()
            else {
                return None;
            };
            let [only] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression {
                expression: formation,
            } = ast.statements().get(*only).ok()?.payload()
            else {
                return None;
            };
            let Expression::Lambda {
                move_span: Some(_),
                parameters,
                body,
                ..
            } = ast.expressions().get(*formation).ok()?.payload()
            else {
                return None;
            };
            if !parameters.is_empty() || typed.expression_type(q(*formation))? != *success {
                return None;
            }
            let mut captures = checker.captures_of(*formation);
            let capture = captures.next()?;
            if captures.next().is_some()
                || capture.source() != UnitClosureCaptureSource::Symbol(root.symbol)
                || capture.ty() != root_type
                || capture.mode() != ClosureCaptureMode::Owned
                || capture.effect() != ClosureCaptureEffect::Move
                || capture.borrow_kind().is_some()
            {
                return None;
            }
            let Statement::LambdaBody { elements } = ast.statements().get(*body).ok()?.payload()
            else {
                return None;
            };
            let [reader] = elements.as_slice() else {
                return None;
            };
            let Statement::Expression { expression } =
                ast.statements().get(*reader).ok()?.payload()
            else {
                return None;
            };
            let projection = typed.aggregate_projection(q(*expression))?;
            let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver()
            else {
                return None;
            };
            if receiver.source_unit() != checker.source_unit
                || typed.expression_type(receiver)? != root_type
                || projection.ty() != *return_type
                || !matches!(
                    ast.expressions().get(receiver.expression()).ok()?.payload(),
                    Expression::Name
                )
                || ast.expressions().get(receiver.expression()).ok()?.span()
                    != capture.reference_span()
                || checker.reference_symbol(capture.reference_span())? != root.symbol
                || reader_field
                    .replace(projection.field())
                    .is_some_and(|field| field != projection.field())
            {
                return None;
            }
        }

        Some([right.clone(), left.clone()])
    }
}
