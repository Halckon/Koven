//! Indexed mutable lexical pointer evidence.
use super::*;
#[derive(Default)]
pub(super) struct MutablePointerLayoutFacts {
    pub(super) references: BTreeMap<UnitSymbolId, Vec<Span>>,
    pub(super) writes: BTreeMap<(SourceUnitId, (usize, usize)), Option<UnitExpressionId>>,
    active_for: BTreeMap<SourceUnitId, BTreeMap<usize, Option<Span>>>,
}

impl MutablePointerLayoutFacts {
    pub(super) fn index(
        names: &ValidatedCompilationUnitNames,
        typed: &lang_frontend::type_checking::CompilationUnitTypes,
        parsed: &[&lang_frontend::parser::ParsedFile],
    ) -> Self {
        let mut result = Self::default();
        for reference in names.names().references() {
            if let lang_frontend::name_resolution::UnitReferenceTarget::Symbol(symbol) =
                reference.target()
                && reference.source_unit() == symbol.source_unit()
            {
                // Three records already disqualify a slot. Do not allow a
                // frequently referenced slot to make each query linear.
                let spans = result.references.entry(*symbol).or_default();
                if spans.len() < 3 {
                    spans.push(reference.span());
                }
            }
        }
        for write in typed.assignments() {
            let target = write.target();
            let Some(node) = parsed
                .get(target.source_unit().index())
                .and_then(|file| file.ast().expressions().get(target.expression()).ok())
            else {
                continue;
            };
            if !matches!(node.payload(), Expression::Name) {
                continue;
            }
            result
                .writes
                .entry((target.source_unit(), span_key(node.span())))
                .and_modify(|value| *value = None)
                .or_insert(Some(write.expression()));
        }
        result
    }

    pub(super) fn containing_for(
        &mut self,
        source: SourceUnitId,
        parsed: &lang_frontend::parser::ParsedFile,
        capture: Span,
    ) -> Option<Span> {
        let boundaries = self.active_for.entry(source).or_insert_with(|| {
            let mut loops = parsed
                .ast()
                .statements()
                .iter()
                .filter(|(_, node)| matches!(node.payload(), Statement::For { .. }))
                .map(|(_, node)| node.span())
                .collect::<Vec<_>>();
            loops.sort_unstable_by_key(|span| (span.start(), std::cmp::Reverse(span.end())));
            let mut stack: Vec<Span> = Vec::new();
            let mut events = BTreeMap::new();
            for span in loops {
                while stack.last().is_some_and(|top| top.end() <= span.start()) {
                    let end = stack.pop().unwrap().end();
                    events.insert(end, stack.last().copied());
                }
                stack.push(span);
                events.insert(span.start(), Some(span));
            }
            while let Some(span) = stack.pop() {
                events.insert(span.end(), stack.last().copied());
            }
            events
        });
        boundaries
            .range(..=capture.start())
            .next_back()?
            .1
            .as_ref()
            .copied()
    }
}
