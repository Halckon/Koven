//! Index borrowed-call cleanup at actual branch entry.
use super::*;

pub(in super::super) fn index_if_entry_drops(
    inputs: &super::super::RefineInputs<'_>,
) -> BTreeMap<(UnitExpressionId, usize), Vec<usize>> {
    if !inputs.callables.values().any(|callable| {
        callable.captures.iter().any(|capture| {
            capture.mode == lang_frontend::ownership_checking::ClosureCaptureMode::Shared
        })
    }) {
        return BTreeMap::new();
    }
    let drops = inputs.owned.drops();
    let candidates = inputs.drop_index.and_then(|index| {
        index.candidates(
            inputs.names,
            inputs.source_unit,
            inputs.scope_span()?,
            drops,
        )
    });
    let mut points = BTreeMap::<_, Vec<_>>::new();
    let mut index = |ordinal: usize| {
        if let UnitDropPoint::BranchEntry { control, branch } = drops[ordinal].point()
            && control.source_unit() == inputs.source_unit
        {
            points.entry((control, branch)).or_default().push(ordinal);
        }
    };
    if let Some(candidates) = candidates {
        candidates.into_iter().for_each(&mut index);
    } else {
        (0..drops.len()).for_each(index);
    }
    points
}
