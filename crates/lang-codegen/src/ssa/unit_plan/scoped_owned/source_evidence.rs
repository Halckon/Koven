//! Unit-local indexes for the original scoped callback proof inputs.
use super::*;
use lang_frontend::ownership_checking::{UnitCallableOriginFact, UnitClosureDescriptor};

type SnapshotBindings = HashMap<UnitSymbolId, Vec<(usize, UnitExpressionId)>>;

#[derive(Default)]
pub(in crate::ssa::unit_plan) struct SourceEvidence {
    origins: OnceCell<HashMap<UnitExpressionId, UnitCallableOriginFact>>,
    closures: OnceCell<HashMap<UnitExpressionId, UnitClosureDescriptor>>,
    snapshot_bindings: RefCell<HashMap<(SourceUnitId, UnitTypeId), SnapshotBindings>>,
    prints_by_source: OnceCell<HashMap<SourceUnitId, Vec<usize>>>,
    print_ranges: RefCell<HashMap<SourceUnitId, PrintRanges>>,
    call_drops: OnceCell<HashMap<UnitExpressionId, Option<UnitDropFact>>>,
}

impl SourceEvidence {
    pub(in crate::ssa::unit_plan) fn callable_origin(
        &self,
        owned: &dyn UnitLoweringFacts,
        expression: UnitExpressionId,
    ) -> Option<UnitCallableOriginFact> {
        let Some(rows) = owned.callable_origins() else {
            return owned.callable_origin(expression);
        };
        self.origins
            .get_or_init(|| {
                let mut index = HashMap::new();
                for &row in rows {
                    // Match the original provider's first UExpr match.
                    index.entry(row.expression()).or_insert(row);
                }
                index
            })
            .get(&expression)
            .copied()
    }

    pub(in crate::ssa::unit_plan) fn closure(
        &self,
        owned: &dyn UnitLoweringFacts,
        expression: UnitExpressionId,
    ) -> Option<UnitClosureDescriptor> {
        let Some(rows) = owned.closures() else {
            return owned.closure(expression);
        };
        self.closures
            .get_or_init(|| {
                let mut index = HashMap::new();
                for &row in rows {
                    index.entry(row.expression()).or_insert(row);
                }
                index
            })
            .get(&expression)
            .copied()
    }

    pub(super) fn snapshot_initializer(
        &self,
        proof: &CheckedSource<'_>,
        names: &swap::Names,
        backing: UnitSymbolId,
        formation_start: usize,
        int: UnitTypeId,
    ) -> Option<UnitExpressionId> {
        let mut all = self.snapshot_bindings.borrow_mut();
        let bindings = all
            .entry((proof.source, int))
            .or_insert_with(|| collect_snapshot_bindings(proof, names, int));
        let candidates = bindings.get(&backing)?;
        // Candidates are strict prefix minima of declaration end, representing
        // exactly the original AST-order first candidate which precedes formation.
        let ordinal = candidates.partition_point(|&(end, _)| end > formation_start);
        candidates.get(ordinal).map(|&(_, candidate)| candidate)
    }

    pub(super) fn unique_print<'a>(
        &self,
        proof: &CheckedSource<'a>,
        bounds: Span,
    ) -> Option<Option<&'a UnitCallDescriptor>> {
        let by_source = self.prints_by_source.get_or_init(|| {
            let mut index: HashMap<_, Vec<_>> = HashMap::new();
            for (ordinal, call) in proof.typed.calls().iter().enumerate() {
                if call.prints_line() {
                    index
                        .entry(call.expression().source_unit())
                        .or_default()
                        .push(ordinal);
                }
            }
            index
        });
        let Some(ordinals) = by_source.get(&proof.source) else {
            return Some(None);
        };
        let mut ranges = self.print_ranges.borrow_mut();
        let ranges = ranges.entry(proof.source).or_insert_with(|| {
            let ast = proof.parsed.ast();
            PrintRanges::build(ordinals.iter().filter_map(|&ordinal| {
                let call = proof.typed.calls().get(ordinal)?;
                let node = ast.expressions().get(call.expression().expression()).ok()?;
                Some((node.span(), ordinal))
            }))
        });
        Some(
            ranges
                .unique(bounds)?
                .map(|ordinal| &proof.typed.calls()[ordinal]),
        )
    }

    pub(super) fn unique_call_return_drop(
        &self,
        owned: &dyn UnitLoweringFacts,
        call: UnitExpressionId,
    ) -> Option<UnitDropFact> {
        self.call_drops
            .get_or_init(|| {
                let mut index = HashMap::new();
                for &drop in owned.drops() {
                    if let UnitDropPoint::CallReturn(call) = drop.point() {
                        index
                            .entry(call)
                            .and_modify(|slot| *slot = None)
                            .or_insert(Some(drop));
                    }
                }
                index
            })
            .get(&call)
            .copied()
            .flatten()
    }
}

fn collect_snapshot_bindings(
    proof: &CheckedSource<'_>,
    names: &swap::Names,
    int: UnitTypeId,
) -> SnapshotBindings {
    let mut bindings = SnapshotBindings::new();
    let ast = proof.parsed.ast();
    for (_, statement) in ast.statements().iter() {
        let Statement::LocalVariable { declaration } = statement.payload() else {
            continue;
        };
        let Ok(declaration) = ast.items().get(*declaration) else {
            continue;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = declaration.payload()
        else {
            continue;
        };
        let Some(backing) = names.binder(*marker) else {
            continue;
        };
        let initializer = UnitExpressionId::new(proof.source, *initializer);
        let Some(call) = proof.typed.call(initializer) else {
            continue;
        };
        if !matches!(call.target(), UnitCallTarget::Declaration(_))
            || !call.arguments().is_empty()
            || call.receiver().is_some()
            || call.borrow_return().is_some()
            || call.aborts()
            || call.return_type() != int
            || proof.owned.call_may_dispatch(initializer) != Some(true)
        {
            continue;
        }
        let rows = bindings.entry(backing).or_default();
        let end = declaration.span().end();
        if rows.last().is_none_or(|&(previous, _)| end < previous) {
            rows.push((end, initializer));
        }
    }
    bindings
}

/// Query whether zero, one or multiple original print descriptors are fully
/// contained in an arbitrary AST span, including nested and equal starts.
struct PrintRanges {
    starts: Vec<usize>,
    // Each suffix keeps the two least (end, ordinal) occurrences. A query
    // first excludes starts before its range, then tests both end bounds.
    ends: Vec<[Option<(usize, usize)>; 2]>,
}

impl PrintRanges {
    fn build(rows: impl Iterator<Item = (Span, usize)>) -> Self {
        let mut rows: Vec<_> = rows.collect();
        rows.sort_unstable_by_key(|(span, ordinal)| (span.start(), *ordinal));
        let starts = rows.iter().map(|(span, _)| span.start()).collect();
        let mut ends = vec![[None, None]; rows.len() + 1];
        for (i, (span, ordinal)) in rows.into_iter().enumerate().rev() {
            let row = (span.end(), ordinal);
            let [first, second] = ends[i + 1];
            ends[i] = if first.is_none_or(|first| row < first) {
                [Some(row), first]
            } else if second.is_none_or(|second| row < second) {
                [first, Some(row)]
            } else {
                [first, second]
            };
        }
        Self { starts, ends }
    }

    fn unique(&self, bounds: Span) -> Option<Option<usize>> {
        let start = self.starts.partition_point(|&start| start < bounds.start());
        let [first, second] = self.ends[start];
        if second.is_some_and(|(end, _)| end <= bounds.end()) {
            return None;
        }
        Some(
            first
                .filter(|(end, _)| *end <= bounds.end())
                .map(|(_, ordinal)| ordinal),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lang_frontend::source::SourceMap;

    #[test]
    fn scoped_print_range_index_matches_exact_containment() {
        let mut sources = SourceMap::new();
        let source = sources
            .add_source("print-ranges.ko", "01234567890123456789")
            .unwrap();
        let span = |start, end| sources.span(source, start, end).unwrap();
        let rows = [
            (span(1, 19), 8),
            (span(1, 3), 2),
            (span(2, 3), 1),
            (span(2, 6), 7),
            (span(5, 11), 9),
            (span(5, 11), 12),
            (span(12, 13), 32),
        ];
        let index = PrintRanges::build(rows.into_iter());
        for start in 0..=20 {
            for end in start..=20 {
                let expected: Vec<_> = rows
                    .iter()
                    .filter(|(row, _)| start <= row.start() && row.end() <= end)
                    .map(|&(_, ordinal)| ordinal)
                    .collect();
                let expected = match expected.as_slice() {
                    [] => Some(None),
                    [one] => Some(Some(*one)),
                    _ => None,
                };
                assert_eq!(index.unique(span(start, end)), expected);
            }
        }
    }
}
