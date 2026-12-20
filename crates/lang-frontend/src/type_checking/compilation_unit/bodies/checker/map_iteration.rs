use super::*;
use crate::type_checking::{
    IntrinsicTypeConstructor, MapIterationKind, UnitMapIterationDescriptor,
};

impl BodyChecker<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_map_iteration(
        &mut self,
        source_unit: SourceUnitId,
        statement: StatementId,
        binding: &ForBinding,
        source: ExpressionId,
        body: StatementId,
        return_type: UnitTypeId,
        return_span: Option<Span>,
        source_type: UnitTypeId,
        constructor: IntrinsicTypeConstructor,
        key_type: UnitTypeId,
        value_type: UnitTypeId,
        diagnostic_start: usize,
        source_pending: bool,
    ) -> Result<(), CompilationUnitTypeError> {
        let type_status = self.iteration_type_status([source_type]);
        let symbols = if type_status != IterationTypeStatus::Ready {
            None
        } else {
            self.map_iteration_symbols(source_unit, binding)?
        };
        if let Some([key, value]) = symbols {
            self.record_symbol_type(key, key_type);
            self.record_symbol_type(value, value_type);
            self.set_immutable_binding_pending(key, source_pending);
            self.set_immutable_binding_pending(value, source_pending);
        } else {
            let error = self.error_type();
            match binding {
                ForBinding::Name(marker) => self.set_marker_symbol(source_unit, *marker, error),
                ForBinding::Destructuring { names, .. } => {
                    for marker in names {
                        self.set_marker_symbol(source_unit, *marker, error);
                    }
                }
            }
        }
        let header_is_valid = self.can_publish_iteration(binding, diagnostic_start, source_pending);
        if self.iteration_header_rejected(binding, type_status, diagnostic_start) {
            self.parts
                .rejected_iteration_headers
                .push(UnitStatementId::new(source_unit, statement));
        }
        let descriptor = match (
            header_is_valid,
            symbols,
            MapIterationKind::from_constructor(constructor),
        ) {
            (true, Some([key_binding, value_binding]), Some(kind)) => {
                Some(UnitMapIterationDescriptor {
                    statement: UnitStatementId::new(source_unit, statement),
                    source: UnitExpressionId::new(source_unit, source),
                    source_type,
                    kind,
                    key_type,
                    value_type,
                    key_binding,
                    value_binding,
                })
            }
            _ => None,
        };
        if let Some(descriptor) = &descriptor {
            self.active_map_presence.push((
                *descriptor,
                self.callable_loop_bases.len(),
                self.loop_depth + 1,
            ));
        }
        let checked =
            self.check_repeating_flow(source_unit, None, body, return_type, return_span, true);
        if let Some(descriptor) = descriptor {
            self.active_map_presence.pop();
            checked?;
            self.parts.map_descriptors.iterations.push(descriptor);
        } else {
            checked?;
        }
        Ok(())
    }

    fn map_iteration_symbols(
        &mut self,
        source: SourceUnitId,
        binding: &ForBinding,
    ) -> Result<Option<[UnitSymbolId; 2]>, CompilationUnitTypeError> {
        let (markers, span) = match binding {
            ForBinding::Name(NameMarker::Present(span)) => (Vec::new(), *span),
            ForBinding::Name(_) => return Ok(None),
            ForBinding::Destructuring {
                names,
                left_paren_span,
                right_paren_span,
            } => {
                let span = self
                    .sources
                    .span(
                        left_paren_span.source_id(),
                        left_paren_span.start(),
                        right_paren_span.map_or(left_paren_span.end(), |end| end.end()),
                    )
                    .map_err(TypeCheckingError::from)?;
                (names.clone(), span)
            }
        };
        if markers
            .iter()
            .any(|marker| !matches!(marker, NameMarker::Present(_)))
        {
            return Ok(None);
        }
        let mut named = Vec::new();
        let mut invalid = markers.len() != 2;
        for marker in markers {
            if let NameMarker::Present(name) = marker {
                if self.sources.slice(name).map_err(TypeCheckingError::from)? == "_" {
                    invalid = true;
                }
                named.push(self.symbol_at(source, name, Namespace::Value));
            }
        }
        if invalid {
            self.emit(
                codes::INVALID_ITERATION_PATTERN,
                "Map iteration requires exactly two named bindings (key, value)",
                span,
            )?;
            return Ok(None);
        }
        Ok(match named.as_slice() {
            [Some(key), Some(value)] if key != value => Some([*key, *value]),
            _ => None,
        })
    }
}
