//! Lazy physical-source index for ordinary Refine Borrow-result syntax guards.
//! Range/provider guards keep their typed policy, callbacks and admitted scopes.
use super::*;
use crate::ssa::refine::RefineInputs;
use lang_frontend::source::SourceId;

#[cfg(test)]
mod work;

#[derive(Clone, Copy)]
struct Row<T> {
    span: Span,
    order: usize,
    value: T,
}

struct Scope {
    span: Span,
    order: usize,
    max_end: usize,
}

#[derive(Default)]
pub(in crate::ssa) struct Frontier {
    functions: Vec<Scope>,
    controls: Vec<Row<ExpressionId>>,
    loops: Vec<Row<()>>,
    argument_checks: Vec<Row<()>>,
}

impl Frontier {
    pub(in crate::ssa) fn build(parsed: &ParsedFile, physical: SourceId) -> Self {
        let mut index = Self::default();
        for (order, (_, item)) in parsed.ast().items().iter().enumerate() {
            #[cfg(test)]
            work::add(0, 1);
            if item.span().source_id() == physical
                && matches!(item.payload(), Item::Function { .. })
            {
                index.functions.push(Scope {
                    span: item.span(),
                    order,
                    max_end: 0,
                });
            }
        }
        index
            .functions
            .sort_unstable_by_key(|row| (row.span.start(), row.order));
        let mut max_end = 0;
        for row in &mut index.functions {
            max_end = max_end.max(row.span.end());
            row.max_end = max_end;
        }
        for (order, (id, node)) in parsed.ast().expressions().iter().enumerate() {
            #[cfg(test)]
            work::add(1, 1);
            let span = node.span();
            if span.source_id() != physical {
                continue;
            }
            if matches!(
                node.payload(),
                Expression::If { .. }
                    | Expression::When { .. }
                    | Expression::Return { .. }
                    | Expression::Binary { .. }
            ) {
                index.controls.push(Row {
                    span,
                    order,
                    value: id,
                });
            }
            if matches!(
                node.payload(),
                Expression::NonNullAssert { .. }
                    | Expression::Prefix {
                        operator: lang_frontend::parser::PrefixOperator::Minus,
                        ..
                    }
            ) {
                index.argument_checks.push(Row {
                    span,
                    order,
                    value: (),
                });
            }
        }
        for (order, (_, node)) in parsed.ast().statements().iter().enumerate() {
            #[cfg(test)]
            work::add(2, 1);
            if node.span().source_id() == physical
                && matches!(
                    node.payload(),
                    Statement::Loop { .. } | Statement::While { .. } | Statement::For { .. }
                )
            {
                index.loops.push(Row {
                    span: node.span(),
                    order,
                    value: (),
                });
            }
        }
        index.controls.sort_unstable_by_key(|row| row.span.start());
        index.loops.sort_unstable_by_key(|row| row.span.start());
        index
            .argument_checks
            .sort_unstable_by_key(|row| row.span.start());
        index
    }

    fn containing_function(&self, marker: Span) -> Option<Span> {
        let end = self
            .functions
            .partition_point(|row| row.span.start() <= marker.start());
        let first = self.functions[..end].partition_point(|row| row.max_end < marker.end());
        let matched = self.functions[first..end].iter().filter(|row| {
            #[cfg(test)]
            work::add(3, 1);
            contains(row.span, marker)
        });
        // Keep the original smallest-covering function, with first AST
        // ordinal on identical lengths. A nested function may differ from
        // the active builder's scope, so resolve the actual marker.
        matched
            .min_by_key(|row| (row.span.end() - row.span.start(), row.order))
            .map(|row| row.span)
    }

    fn ordinary_binding(
        &self,
        marker: Span,
        controls: Option<&BTreeSet<usize>>,
    ) -> Result<(), LoweringError> {
        let scope = self
            .containing_function(marker)
            .ok_or_else(|| error(LoweringErrorKind::UnsupportedNode, marker))?;
        if let Some(span) = first_offender(
            &self.controls,
            scope,
            |id| controls.is_none_or(|set| !set.contains(&id.index())),
            4,
        ) {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        if let Some(span) = first_offender(&self.loops, scope, |_| true, 4) {
            return Err(error(LoweringErrorKind::UnsupportedNode, span));
        }
        Ok(())
    }

    fn argument(&self, span: Span) -> Result<(), LoweringError> {
        #[cfg(test)]
        work::add(5, 1);
        if let Some(bad) = first_offender(&self.argument_checks, span, |_| true, 6) {
            return Err(error(LoweringErrorKind::UnsupportedNode, bad));
        }
        Ok(())
    }
}

fn first_offender<T: Copy>(
    rows: &[Row<T>],
    scope: Span,
    rejects: impl Fn(T) -> bool,
    _probe: usize,
) -> Option<Span> {
    let start = rows.partition_point(|row| row.span.start() < scope.start());
    let end = rows.partition_point(|row| row.span.start() <= scope.end());
    rows[start..end]
        .iter()
        .filter(|row| {
            #[cfg(test)]
            work::add(_probe, 1);
            contains(scope, row.span) && rejects(row.value)
        })
        .min_by_key(|row| row.order)
        .map(|row| row.span)
}

impl RefineInputs<'_> {
    pub(in crate::ssa) fn check_ordinary_result_binding(
        &self,
        span: Span,
        controls: Option<&BTreeSet<usize>>,
    ) -> Result<(), LoweringError> {
        if let Some(index) = self.drop_index {
            return index.with_borrow_frontier(
                self.source_unit,
                span.source_id(),
                self.parsed,
                |index| index.ordinary_binding(span, controls),
            );
        }
        super::binding(
            self.parsed,
            span,
            false,
            &[],
            &[],
            controls,
            None,
            |_| None,
            |_, _| false,
            |_| false,
        )
    }

    pub(in crate::ssa) fn check_ordinary_result_argument(
        &self,
        span: Span,
    ) -> Result<(), LoweringError> {
        if let Some(index) = self.drop_index {
            return index.with_borrow_frontier(
                self.source_unit,
                span.source_id(),
                self.parsed,
                |index| index.argument(span),
            );
        }
        super::argument(self.parsed, span)
    }
}
