//! Dormant CF-X03 factory-source and actual constructor handoff proof.
//! This module remains test-only until an authenticated normal prepared
//! receipt is consumed by both Refine and the exact Project source gate.
use super::super::super::ConstructionDescriptors;
use super::*;
use crate::{
    name_resolution::SourceUnitId,
    ownership_checking::{
        ConstructionDeliveryKind, ConstructionRootKind, UnitConstructionOwnershipPlan,
    },
    parser::{FunctionBody, FunctionForm, Item, StringPart},
    type_checking::{
        CallableResultSource, ExpressionCategory, NominalKind, UnitConstructionTarget, UnitTypeId,
        UnitTypeKind,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) struct FactorySource {
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) declaration:
        DeclarationId,
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) call:
        UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) construction:
        UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) literal:
        UnitExpressionId,
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) resource:
        UnitTypeId,
    nominal: DeclarationId,
    field: UnitSymbolId,
}

// The eventual preparation consumer can borrow a single duplicate-free Unit
// construction roster. This staged proof reads the actual registry only;
// it neither enables a site nor establishes ownership by nominal type alone.
pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn checked_factory_source(
    checker: &Checker<'_>,
    call: UnitExpressionId,
    sibling: SourceUnitId,
    resource: UnitTypeId,
    constructions: &ConstructionDescriptors,
) -> Option<FactorySource> {
    if call.source_unit() != checker.source_unit || sibling == checker.source_unit {
        return None;
    }
    let typed = checker.typed;
    let UnitTypeKind::Nominal {
        declaration: nominal,
        arguments,
    } = typed.types().get(resource)?
    else {
        return None;
    };
    if !arguments.is_empty()
        || typed.is_resource_type(resource) != Some(true)
        || typed.signatures().declaration(*nominal)?.nominal()?.kind() != NominalKind::Class
        || checker
            .names
            .index()
            .declarations()
            .get(nominal.index())?
            .source_unit()
            != checker.source_unit
    {
        return None;
    }
    let descriptor = typed.call(call)?;
    let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
        return None;
    };
    let record = checker
        .names
        .index()
        .declarations()
        .get(declaration.index())?;
    let registry = checker.parsed_sources?;
    let source = checker.names.index().source_units().get(sibling.index())?;
    let parsed = registry.get(&source.source_id())?;
    let Expression::Call {
        callee,
        arguments,
        type_arguments,
        ..
    } = checker
        .parsed
        .ast()
        .expressions()
        .get(call.expression())
        .ok()?
        .payload()
    else {
        return None;
    };
    if record.id() != declaration
        || record.source_unit() != sibling
        || source.id() != sibling
        || parsed.source_id() != source.source_id()
        || record.name_span().source_id() != source.source_id()
        || descriptor.expression() != call
        || !matches!(
            checker
                .parsed
                .ast()
                .expressions()
                .get(*callee)
                .ok()?
                .payload(),
            Expression::Name
        )
        || !arguments.is_empty()
        || !type_arguments.is_empty()
        || !descriptor.arguments().is_empty()
        || !descriptor.instance().type_arguments().is_empty()
        || descriptor.receiver().is_some()
        || descriptor.aborts()
        || descriptor.prints_line()
        || descriptor.result_source() != CallableResultSource::Owned
        || descriptor.return_type() != resource
        || typed.expression_type(call) != Some(resource)
        || typed.expression_falls_through(call) != Some(true)
    {
        return None;
    }
    let signature = typed.signatures().declaration(declaration)?.callable()?;
    let ast = parsed.ast();
    let Item::Function {
        extension_receiver: None,
        parameters,
        type_parameters,
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Expression { expression, .. },
                ..
            },
        ..
    } = ast.items().get(record.root()).ok()?.payload()
    else {
        return None;
    };
    if !parameters.is_empty()
        || !type_parameters.is_empty()
        || signature.target() != UnitCallableTarget::Declaration(declaration)
        || !signature.has_body()
        || signature.name_span() != record.name_span()
        || !signature.parameters().is_empty()
        || !signature.type_parameters().is_empty()
        || signature.receiver().is_some()
        || signature.extension_receiver_symbol().is_some()
        || signature.result_source() != CallableResultSource::Owned
        || signature.return_type() != resource
    {
        return None;
    }
    let construction = UnitExpressionId::new(sibling, *expression);
    let ctor = constructions.get(&sibling)?.get(&construction)?;
    let [argument] = ctor.arguments() else {
        return None;
    };
    let literal = argument.argument();
    let field = argument.parameter_symbol()?;
    if ctor.expression() != construction
        || ctor.target() != UnitConstructionTarget::Nominal(*nominal)
        || !ctor.instance().type_arguments().is_empty()
        || ctor.result_type() != resource
        || typed.expression_type(construction) != Some(resource)
        || typed.expression_falls_through(construction) != Some(true)
        || field.source_unit() != checker.source_unit
        || argument.category() != ExpressionCategory::Temporary
        || literal.source_unit() != sibling
        || argument.parameter_index() != 0
        || argument.evaluation_index() != 0
        || Some(argument.parameter_type()) != typed.types().builtin(BuiltinType::String)
        || !matches!(ast.expressions().get(literal.expression()).ok()?.payload(),
            Expression::String { parts, .. } if parts.iter().all(|part| matches!(part, StringPart::Text(_))))
    {
        return None;
    }
    Some(FactorySource {
        declaration,
        call,
        construction,
        literal,
        resource,
        nominal: *nominal,
        field,
    })
}

impl FactorySource {
    /// Authenticate the already completed, source-qualified construction plan
    /// selected uniquely by the caller's immutable Unit roster. No scan and no
    /// synthesis: the actual field delivery and heap obligation must match.
    pub(in crate::ownership_checking::compilation_unit::dataflow::drop_planner) fn authenticates_construction_plan(
        self,
        plan: &UnitConstructionOwnershipPlan,
    ) -> bool {
        let Some(obligation) = plan.root_obligation() else {
            return false;
        };
        let [delivery] = plan.deliveries() else {
            return false;
        };
        plan.construction() == self.construction
            && plan.target() == UnitConstructionTarget::Nominal(self.nominal)
            && plan.terminating_operand().is_none()
            && obligation.construction() == self.construction
            && obligation.result_type() == self.resource
            && obligation.kind() == ConstructionRootKind::HeapOwner
            && delivery.construction() == self.construction
            && delivery.argument() == self.literal
            && delivery.parameter_symbol() == Some(self.field)
            && delivery.parameter_index() == 0
            && delivery.evaluation_index() == 0
            && delivery.kind() == ConstructionDeliveryKind::DeliverTemporary
    }
}

// This private Site is only populated by the opt-in actual-planner test.
// It carries the exact first binding and source proof, not an arbitrary
// permission to consider non-construction initializers.
#[derive(Clone, Copy)]
pub(super) struct FactorySite {
    source: FactorySource,
    root: UnitSymbolId,
    marker: crate::source::Span,
}
impl FactorySite {
    pub(super) fn nominate(
        checker: &Checker<'_>,
        declaration: crate::ast::ItemId,
        initializer: ExpressionId,
    ) -> Option<Self> {
        let roster = checker.cf_factory_constructions?;
        if checker.names.index().source_units().len() != 2 {
            return None;
        }
        let Item::Variable {
            kind: crate::parser::VariableKind::Val,
            name: crate::parser::NameMarker::Present(marker),
            initializer: actual,
            ..
        } = checker
            .parsed
            .ast()
            .items()
            .get(declaration)
            .ok()?
            .payload()
        else {
            return None;
        };
        if *actual != initializer {
            return None;
        }
        let root = *checker.marker_symbol(crate::parser::NameMarker::Present(*marker))?;
        let resource = checker.typed.symbol_type(root)?;
        let call = checker.unit_expression(initializer);
        let UnitCallTarget::Declaration(target) = checker.typed.call(call)?.target() else {
            return None;
        };
        let sibling = checker
            .names
            .index()
            .declarations()
            .get(target.index())?
            .source_unit();
        let source = checked_factory_source(checker, call, sibling, resource, roster)?;
        Some(Self {
            source,
            root,
            marker: *marker,
        })
    }

    // Keep the original multi-column predicate authoritative. This gate
    // merely binds its actual first live generation to the factory proof,
    // and rules out same-arm, extra-root, alternate sibling and alias shapes.
    pub(super) fn authenticates_pair(
        self,
        checker: &Checker<'_>,
        incoming: &ValueState,
        edge: &PartialResourceEdges,
    ) -> bool {
        let [first, peer, second] = incoming.values.as_slice() else {
            return false;
        };
        let [unchanged] = edge.unaffected.as_slice() else {
            return false;
        };
        let Some(column) = edge.additional.as_ref() else {
            return false;
        };
        let (Some(first_sink), Some(second_sink)) = (
            edge.transferred.free_declaration(),
            column.transfer.free_declaration(),
        ) else {
            return false;
        };
        let sibling = self.source.construction.source_unit();
        let declared_in = |target: DeclarationId| {
            let row = checker.names.index().declarations().get(target.index())?;
            (row.id() == target).then_some(row.source_unit())
        };
        first.symbol == self.root
            && first.declaration == self.marker
            && first.origin == self.marker
            && checker.formed_owned_locals.contains(&self.root)
            && checker.entered_calls.contains(&self.source.call)
            && checker.call_dispatch.get(&self.source.call) == Some(&true)
            && edge.control.source_unit() == checker.source_unit
            && edge.original_rank == 0
            && edge.absent_arm == 0
            && edge.reinit.is_none()
            && super::peer_exit::same_generation(&edge.retained, first)
            && super::peer_exit::same_generation(unchanged, peer)
            && super::peer_exit::same_generation(&column.retained, second)
            && column.rank == 2
            && column.opposite
            && column.split.is_none()
            && column.error_drop.is_none()
            && column.resource == self.source.resource
            && first_sink != second_sink
            && first_sink != self.source.declaration
            && second_sink != self.source.declaration
            && declared_in(first_sink) == Some(sibling)
            && declared_in(second_sink) == Some(sibling)
    }
}
