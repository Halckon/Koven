//! Report a derivative read only if its concrete writes do not explain it.
use super::*;
use std::collections::VecDeque;

pub(super) struct PendingHeader {
    reads: Vec<Span>,
    writes: Vec<Span>,
}

impl<F: Facts> Checker<'_, F> {
    pub(super) fn iteration_source(&mut self, expression: ExpressionId) -> Result<bool> {
        if self.defer_pending_read(expression)? {
            Ok(false)
        } else {
            self.expression(expression, false)
        }
    }

    pub(super) fn assignment_value(
        &mut self,
        target: ExpressionId,
        value: ExpressionId,
    ) -> Result<bool> {
        if self.facts.is_pending_storage_value(value) {
            let arena = self.parsed.ast().expressions();
            let target = arena.get(target).map_err(TypeCheckingError::from)?;
            let value_span = arena.get(value).map_err(TypeCheckingError::from)?.span();
            if matches!(target.payload(), Expression::Name)
                && let Some(symbol) = self.facts.referenced_symbol(target.span())
                && self
                    .pending_writes(symbol)?
                    .writes
                    .binary_search_by_key(&span_key(value_span), |span| span_key(*span))
                    .is_ok()
                && self.defer_pending_read(value)?
            {
                return Ok(false);
            }
        }
        self.expression(value, false)
    }

    fn pending_writes(&mut self, symbol: F::Symbol) -> Result<&mut PendingHeader> {
        let arena = self.parsed.ast().expressions();
        Ok(match self.pending_headers.entry(symbol) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let mut writes = self
                    .facts
                    .pending_mutable_origins(symbol)
                    .into_iter()
                    .map(|id| {
                        arena
                            .get(id)
                            .map(|node| node.span())
                            .map_err(TypeCheckingError::from)
                    })
                    .collect::<std::result::Result<Vec<_>, _>>()?;
                writes.sort_unstable_by_key(|span| span_key(*span));
                entry.insert(PendingHeader {
                    reads: Vec::new(),
                    writes,
                })
            }
        })
    }

    fn defer_pending_read(&mut self, expression: ExpressionId) -> Result<bool> {
        let node = self
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .map_err(TypeCheckingError::from)?;
        if matches!(node.payload(), Expression::Name)
            && self.facts.is_pending_storage_value(expression)
            && !self.existing_error(node.span())
            && self.expressions[expression.index()].is_none()
            && let Some(symbol) = self.facts.referenced_symbol(node.span())
        {
            let span = node.span();
            let header = self.pending_writes(symbol)?;
            if !header.writes.is_empty() {
                header.reads.push(span);
                self.expressions[expression.index()] = Some(false);
                return Ok(true);
            }
        }
        Ok(false)
    }
}

fn span_key(span: Span) -> (usize, usize) {
    (span.start(), span.end())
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
    let groups = reads.into_values().collect::<Vec<_>>();
    let mut by_read = BTreeMap::<_, Vec<_>>::new();
    for (group, entry) in groups.iter().enumerate() {
        for &read in &entry.reads {
            by_read
                .entry(span_key(read))
                .or_default()
                .push((read.source_id(), group));
        }
    }
    let mut waits = vec![0; groups.len()];
    let mut dependents = vec![Vec::new(); groups.len()];
    let mut ready = VecDeque::new();
    for (group, entry) in groups.iter().enumerate() {
        for write in &entry.writes {
            let start = errors.partition_point(|span| span.start() < write.start());
            if errors[start..]
                .iter()
                .take_while(|span| span.start() <= write.end())
                .any(|span| span.source_id() == write.source_id() && span.end() <= write.end())
            {
                continue;
            }
            waits[group] += 1;
            if let Some(dependency) = by_read.get(&span_key(*write)).and_then(|matches| {
                matches
                    .iter()
                    .find_map(|&(source, index)| (source == write.source_id()).then_some(index))
            }) {
                dependents[dependency].push(group);
            }
        }
        if waits[group] == 0 {
            ready.push_back(group);
        }
    }
    // Only roots already diagnosed can start the proof. A cycle or an unknown
    // origin cannot explain its own diagnostic, nor explain a downstream alias.
    while let Some(proved) = ready.pop_front() {
        for &group in &dependents[proved] {
            waits[group] -= 1;
            if waits[group] == 0 {
                ready.push_back(group);
            }
        }
    }
    let code = codes::catalog()
        .and_then(|catalog| catalog.resolve(codes::FINAL_TYPE_ANALYSIS_INCOMPLETE))
        .map_err(TypeCheckingError::from)?;
    for (read, unresolved) in groups.into_iter().zip(waits) {
        if unresolved != 0 {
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
