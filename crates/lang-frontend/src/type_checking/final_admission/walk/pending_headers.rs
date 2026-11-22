//! Report a derivative iterator read only if its concrete writes do not explain it.
use super::*;

pub(super) struct PendingHeader {
    reads: Vec<Span>,
    writes: Vec<Span>,
}

impl<F: Facts> Checker<'_, F> {
    pub(super) fn iteration_source(&mut self, expression: ExpressionId) -> Result<bool> {
        let arena = self.parsed.ast().expressions();
        let node = arena.get(expression).map_err(TypeCheckingError::from)?;
        if matches!(node.payload(), Expression::Name)
            && self.facts.is_pending_storage_value(expression)
            && !self.existing_error(node.span())
            && self.expressions[expression.index()].is_none()
            && let Some(symbol) = self.facts.referenced_symbol(node.span())
        {
            let header = match self.pending_headers.entry(symbol) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let writes = self
                        .facts
                        .pending_mutable_origins(symbol)
                        .into_iter()
                        .map(|id| {
                            arena
                                .get(id)
                                .map(|node| node.span())
                                .map_err(TypeCheckingError::from)
                        })
                        .collect::<std::result::Result<_, _>>()?;
                    entry.insert(PendingHeader {
                        reads: Vec::new(),
                        writes,
                    })
                }
            };
            if !header.writes.is_empty() {
                header.reads.push(node.span());
                self.expressions[expression.index()] = Some(false);
                return Ok(false);
            }
        }
        self.expression(expression, false)
    }
}

pub(super) fn report_unexplained<S: Ord>(
    sources: &SourceMap,
    diagnostics: &mut Vec<Diagnostic>,
    reads: BTreeMap<S, PendingHeader>,
) -> Result<()> {
    if reads.is_empty() {
        return Ok(());
    }
    let mut errors = diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity() == Severity::Error)
        .map(Diagnostic::primary_span)
        .collect::<Vec<_>>();
    errors.sort_unstable_by_key(|span| span.start());
    let code = codes::catalog()
        .and_then(|catalog| catalog.resolve(codes::FINAL_TYPE_ANALYSIS_INCOMPLETE))
        .map_err(TypeCheckingError::from)?;
    for read in reads.into_values() {
        let explained = read.writes.iter().all(|write| {
            let start = errors.partition_point(|span| span.start() < write.start());
            errors[start..]
                .iter()
                .take_while(|span| span.start() <= write.end())
                .any(|span| span.source_id() == write.source_id() && span.end() <= write.end())
        });
        if !explained {
            for span in read.reads {
                diagnostics.push(
                    Diagnostic::new(
                        sources,
                        Severity::Error,
                        code,
                        super::super::message::deferred_message(DeferredReason::ContextualArgument),
                        span,
                    )
                    .map_err(TypeCheckingError::from)?,
                );
            }
        }
    }
    Ok(())
}
