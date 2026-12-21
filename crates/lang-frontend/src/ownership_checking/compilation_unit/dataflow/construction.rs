//! Source-qualified construction ordered-delivery dataflow。

#[cfg(test)]
mod tests;

use crate::{
    name_resolution::{DeclarationId, SourceUnitId},
    ownership_checking::{
        ConstructionDeliveryKind, ConstructionRootKind, UnitConstructionDeliveryEffect,
        UnitConstructionOwnershipPlan, UnitConstructionRootDropObligation,
    },
    parser::{BinaryOperator, Expression, ParsedFile},
    type_checking::{
        BuiltinType, Copyability, ExpressionCategory, NominalKind, UnitConstructionDescriptor,
        UnitConstructionTarget, UnitTypeKind,
    },
};

use super::{Checker, ExpressionUse, Flows, OwnershipCheckingError, State};

pub(super) fn validate_constructions<'descriptor>(
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    typed: &crate::type_checking::CompilationUnitTypes,
    builtin_pair: Option<DeclarationId>,
    descriptors: impl IntoIterator<Item = &'descriptor UnitConstructionDescriptor>,
) -> Result<(), OwnershipCheckingError> {
    for descriptor in descriptors {
        validate_construction(parsed, source_unit, typed, builtin_pair, descriptor)?;
    }
    Ok(())
}

fn validate_construction(
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    typed: &crate::type_checking::CompilationUnitTypes,
    builtin_pair: Option<DeclarationId>,
    descriptor: &UnitConstructionDescriptor,
) -> Result<(), OwnershipCheckingError> {
    let expression = descriptor.expression();
    if expression.source_unit() != source_unit
        || typed.expression_type(expression) != Some(descriptor.result_type())
        || typed.types().get(descriptor.result_type()).is_none()
        || descriptor
            .instance()
            .type_arguments()
            .iter()
            .any(|&ty| typed.types().get(ty).is_none())
    {
        return Err(invalid_construction(source_unit, expression.expression()));
    }

    let node = parsed.ast().expressions().get(expression.expression())?;
    let source_arguments = match node.payload() {
        Expression::Call { arguments, .. } => arguments
            .iter()
            .map(|argument| argument.value)
            .collect::<Vec<_>>(),
        Expression::Binary {
            left,
            operator: BinaryOperator::To,
            right,
            ..
        } if builtin_pair
            .is_some_and(|pair| descriptor.target() == UnitConstructionTarget::Nominal(pair)) =>
        {
            vec![*left, *right]
        }
        Expression::Name | Expression::Member { .. } if descriptor.arguments().is_empty() => {
            Vec::new()
        }
        _ => return Err(invalid_construction(source_unit, expression.expression())),
    };
    let expected_symbols = construction_parameter_symbols(
        typed,
        descriptor.target(),
        source_unit,
        descriptor.expression().expression(),
    )?;
    if source_arguments.len() != descriptor.arguments().len()
        || expected_symbols.len() != descriptor.arguments().len()
    {
        return Err(invalid_construction(source_unit, expression.expression()));
    }

    let mut seen_evaluations = vec![false; source_arguments.len()];
    for (parameter_index, argument) in descriptor.arguments().iter().enumerate() {
        let evaluation_index = argument.evaluation_index();
        if argument.parameter_index() != parameter_index
            || argument.parameter_symbol() != expected_symbols[parameter_index]
            || argument.argument().source_unit() != source_unit
            || evaluation_index >= source_arguments.len()
            || seen_evaluations[evaluation_index]
            || source_arguments[evaluation_index] != argument.argument().expression()
            || typed.expression_category(argument.argument()) != Some(argument.category())
            || typed.types().get(argument.parameter_type()).is_none()
        {
            return Err(invalid_construction(source_unit, expression.expression()));
        }
        seen_evaluations[evaluation_index] = true;
    }
    if descriptor.target() == UnitConstructionTarget::IntrinsicBox
        && descriptor.arguments().first().is_none_or(|argument| {
            argument.parameter_name() != "element" || argument.parameter_symbol().is_some()
        })
    {
        return Err(invalid_construction(source_unit, expression.expression()));
    }
    if descriptor.target() == UnitConstructionTarget::IntrinsicRc
        && descriptor.arguments().first().is_none_or(|argument| {
            argument.parameter_name() != "value" || argument.parameter_symbol().is_some()
        })
    {
        return Err(invalid_construction(source_unit, expression.expression()));
    }
    Ok(())
}

fn construction_parameter_symbols(
    typed: &crate::type_checking::CompilationUnitTypes,
    target: UnitConstructionTarget,
    source_unit: SourceUnitId,
    expression: crate::ast::ExpressionId,
) -> Result<Vec<Option<crate::name_resolution::UnitSymbolId>>, OwnershipCheckingError> {
    let symbols = match target {
        UnitConstructionTarget::Nominal(declaration) => typed
            .signatures()
            .declaration(declaration)
            .and_then(|signature| signature.nominal())
            .filter(|nominal| {
                matches!(nominal.kind(), NominalKind::Class | NominalKind::ValueClass)
            })
            .map(|nominal| {
                nominal
                    .fields()
                    .iter()
                    .map(|field| Some(field.symbol()))
                    .collect()
            }),
        UnitConstructionTarget::EnumCase(target) => typed
            .signatures()
            .declarations()
            .iter()
            .filter_map(|signature| signature.nominal())
            .flat_map(|nominal| nominal.enum_cases())
            .find(|case| case.value_symbol() == target)
            .map(|case| {
                case.payloads()
                    .iter()
                    .map(|payload| Some(payload.symbol()))
                    .collect()
            }),
        UnitConstructionTarget::IntrinsicBox | UnitConstructionTarget::IntrinsicRc => {
            Some(vec![None])
        }
    };
    symbols.ok_or_else(|| invalid_construction(source_unit, expression))
}

const fn invalid_construction(
    source_unit: SourceUnitId,
    expression: crate::ast::ExpressionId,
) -> OwnershipCheckingError {
    OwnershipCheckingError::InvalidUnitConstruction {
        source_unit: source_unit.index(),
        expression: expression.index(),
    }
}

impl Checker<'_> {
    pub(super) fn check_construction(
        &mut self,
        descriptor: UnitConstructionDescriptor,
        state: State,
        _usage: ExpressionUse,
    ) -> Result<Flows, OwnershipCheckingError> {
        let diagnostic_count = self.diagnostics.len();
        let mut flows = Flows::next(state);
        let mut arguments = descriptor.arguments().to_vec();
        arguments.sort_by_key(|argument| argument.evaluation_index());
        let mut deliveries = Vec::with_capacity(arguments.len());
        let mut deliveries_complete = true;

        for argument in arguments {
            if flows.next.is_none() {
                break;
            }
            let parameter_span = argument
                .parameter_symbol()
                .map(|symbol| self.symbol_span(symbol))
                .transpose()?;
            let argument_diagnostics = self.diagnostics.len();
            if let Some(next) = flows.next.as_ref() {
                self.reject_borrowed_closure_escape(argument.argument().expression(), next)?;
            }
            let mut actual = argument.argument().expression();
            let elvis = loop {
                match self.parsed.ast().expressions().get(actual)?.payload() {
                    Expression::Group { expression } => actual = *expression,
                    Expression::Binary {
                        operator: crate::parser::BinaryOperator::Elvis,
                        ..
                    } => break true,
                    _ => break false,
                }
            };
            if elvis && self.diagnostics.len() == argument_diagnostics {
                if let Some(next) = flows.next.take() {
                    flows.merge(self.check_escaping_expression(
                        argument.argument().expression(),
                        next,
                        ExpressionUse::Consume { parameter_span },
                    )?);
                }
            } else {
                flows = self.chain_expression(
                    flows,
                    argument.argument().expression(),
                    ExpressionUse::Consume { parameter_span },
                )?;
            }

            if flows.next.is_none() || self.is_nothing_expression(argument.argument()) {
                flows.next = None;
                if deliveries_complete && self.diagnostics.len() == diagnostic_count {
                    self.construction_plans
                        .push(UnitConstructionOwnershipPlan::new(
                            descriptor.expression(),
                            descriptor.target(),
                            deliveries,
                            None,
                            Some(argument.argument()),
                        ));
                }
                return Ok(flows);
            }
            if self.diagnostics.len() != argument_diagnostics || flows.next.is_none() {
                continue;
            }
            if let Some(next) = flows.next.as_ref() {
                self.reject_borrowed_closure_escape(argument.argument().expression(), next)?;
                if self.diagnostics.len() == argument_diagnostics
                    && let Some(witnesses) = next.escape_witnesses.results.get(&argument.argument())
                    && !witnesses.is_empty()
                {
                    self.reject_borrowed_closure_roots(
                        argument.argument().expression(),
                        next,
                        witnesses.clone(),
                    )?;
                }
            }
            if self.diagnostics.len() != argument_diagnostics {
                continue;
            }
            let Some(kind) =
                self.construction_delivery_kind(argument.argument(), argument.category())?
            else {
                deliveries_complete = false;
                continue;
            };
            deliveries.push(UnitConstructionDeliveryEffect::new(
                descriptor.expression(),
                argument.argument(),
                argument.parameter_index(),
                argument.parameter_symbol(),
                argument.evaluation_index(),
                kind,
            ));
        }

        if flows.next.is_some()
            && deliveries_complete
            && self.diagnostics.len() == diagnostic_count
            && !self
                .typed
                .is_diagnostic_error_type(descriptor.result_type())
        {
            // The exact typed constructor proof governs native delivery, not
            // the conservative ownership walk above. Publish its checked
            // prefix only after checking every ordinary successor.
            if let Some(terminating) = self
                .typed
                .constructor_return_operand(descriptor.expression())
                && let Some(stop) = deliveries
                    .iter()
                    .position(|delivery| delivery.argument() == terminating)
            {
                deliveries.truncate(stop);
                self.construction_plans
                    .push(UnitConstructionOwnershipPlan::new(
                        descriptor.expression(),
                        descriptor.target(),
                        deliveries,
                        None,
                        Some(terminating),
                    ));
                return Ok(flows);
            }
            let root_obligation = match self.typed.copyability(descriptor.result_type()) {
                Copyability::Copyable => None,
                Copyability::MoveOnly => Some(UnitConstructionRootDropObligation::new(
                    descriptor.expression(),
                    descriptor.result_type(),
                    self.construction_root_kind(
                        descriptor.target(),
                        descriptor.expression().expression(),
                    )?,
                )),
                Copyability::Error
                    if self
                        .typed
                        .copyability_error_is_diagnostic(descriptor.result_type()) =>
                {
                    return Ok(flows);
                }
                Copyability::Unknown | Copyability::Error => {
                    return Err(self.invalid_construction(descriptor.expression().expression()));
                }
            };
            self.construction_plans
                .push(UnitConstructionOwnershipPlan::new(
                    descriptor.expression(),
                    descriptor.target(),
                    deliveries,
                    root_obligation,
                    None,
                ));
        }
        Ok(flows)
    }

    fn construction_delivery_kind(
        &self,
        expression: crate::type_checking::UnitExpressionId,
        category: ExpressionCategory,
    ) -> Result<Option<ConstructionDeliveryKind>, OwnershipCheckingError> {
        let Some(ty) = self.typed.expression_type(expression) else {
            return Err(self.invalid_construction(expression.expression()));
        };
        if self.typed.is_diagnostic_error_type(ty) {
            return Ok(None);
        }
        if category == ExpressionCategory::Temporary {
            return Ok(Some(ConstructionDeliveryKind::DeliverTemporary));
        }
        match self.typed.copyability(ty) {
            Copyability::Copyable => Ok(Some(ConstructionDeliveryKind::Copy)),
            Copyability::MoveOnly => Ok(Some(ConstructionDeliveryKind::Move)),
            Copyability::Error if self.typed.copyability_error_is_diagnostic(ty) => Ok(None),
            Copyability::Unknown | Copyability::Error => {
                Err(self.invalid_construction(expression.expression()))
            }
        }
    }

    fn construction_root_kind(
        &self,
        target: UnitConstructionTarget,
        expression: crate::ast::ExpressionId,
    ) -> Result<ConstructionRootKind, OwnershipCheckingError> {
        match target {
            UnitConstructionTarget::IntrinsicBox => Ok(ConstructionRootKind::HeapOwner),
            UnitConstructionTarget::IntrinsicRc => Ok(ConstructionRootKind::SharedOwner),
            UnitConstructionTarget::EnumCase(_) => Ok(ConstructionRootKind::Inline),
            UnitConstructionTarget::Nominal(declaration) => self
                .typed
                .signatures()
                .declaration(declaration)
                .and_then(|signature| signature.nominal())
                .and_then(|nominal| match nominal.kind() {
                    NominalKind::Class => Some(ConstructionRootKind::HeapOwner),
                    NominalKind::ValueClass => Some(ConstructionRootKind::Inline),
                    NominalKind::Interface | NominalKind::EnumClass | NominalKind::Object => None,
                })
                .ok_or_else(|| self.invalid_construction(expression)),
        }
    }

    pub(super) fn is_nothing_expression(
        &self,
        expression: crate::type_checking::UnitExpressionId,
    ) -> bool {
        self.typed
            .expression_type(expression)
            .and_then(|ty| self.typed.types().get(ty))
            == Some(&UnitTypeKind::Builtin(BuiltinType::Nothing))
    }

    fn invalid_construction(&self, expression: crate::ast::ExpressionId) -> OwnershipCheckingError {
        OwnershipCheckingError::InvalidUnitConstruction {
            source_unit: self.source_unit.index(),
            expression: expression.index(),
        }
    }
}

pub(super) fn collect_validated(
    inputs: &[super::SourceUnitInput<'_>],
    names: &super::CompilationUnitNames,
    typed: &super::CompilationUnitTypes,
) -> Result<super::ConstructionDescriptors, OwnershipCheckingError> {
    let construction_descriptors = collect_construction_descriptors(
        typed.constructions(),
        names.index().source_units().len(),
    )?;
    for source in names.index().source_units() {
        let input = inputs
            .iter()
            .copied()
            .find(|input| input.source_id() == source.source_id())
            .ok_or(OwnershipCheckingError::InvalidUnitSource {
                source_unit: source.id().index(),
            })?;
        if let Some(descriptors) = construction_descriptors.get(&source.id()) {
            validate_constructions(
                input.parsed(),
                source.id(),
                typed,
                names.builtin_pair_declaration(),
                descriptors.values(),
            )?;
        }
    }
    Ok(construction_descriptors)
}

pub(super) fn collect_construction_descriptors(
    descriptors: &[UnitConstructionDescriptor],
    source_count: usize,
) -> Result<super::ConstructionDescriptors, OwnershipCheckingError> {
    let mut by_source = super::ConstructionDescriptors::new();
    for descriptor in descriptors {
        let expression = descriptor.expression();
        if expression.source_unit().index() >= source_count {
            return Err(OwnershipCheckingError::InvalidUnitConstruction {
                source_unit: expression.source_unit().index(),
                expression: expression.expression().index(),
            });
        }
        if by_source
            .entry(expression.source_unit())
            .or_default()
            .insert(expression, descriptor.clone())
            .is_some()
        {
            return Err(OwnershipCheckingError::InvalidUnitConstruction {
                source_unit: expression.source_unit().index(),
                expression: expression.expression().index(),
            });
        }
    }
    Ok(by_source)
}
