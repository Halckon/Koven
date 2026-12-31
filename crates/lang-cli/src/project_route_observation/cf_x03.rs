//! Exact two-source test-only CF-X03 registry.
use super::*;

pub(super) fn root_registry(
    snapshot: &UnitNameSnapshot,
    names: &ValidatedCompilationUnitNames,
    root_sources: &[SourceId],
    entry: SourceId,
) -> Result<[SourceReceipt; 2], String> {
    let [a, b] = root_sources else {
        return Err("CF-X03 requires exactly two actual Project roots".into());
    };
    let roots = [*a, *b];
    if roots
        .iter()
        .enumerate()
        .any(|(i, id)| roots[..i].contains(id))
    {
        return Err("ambiguous CF-X03 Project roots".into());
    }
    let inputs = snapshot.inputs();
    let index = names.names().index();
    let mut result = Vec::with_capacity(2);
    for (path, expected) in [
        (
            "Main.ko",
            include_str!("../frozen_project_routes/cf_x03/Main.ko.in"),
        ),
        (
            "Sink.ko",
            include_str!("../frozen_project_routes/cf_x03/Sink.ko.in"),
        ),
    ] {
        let [input] = inputs
            .iter()
            .filter(|input| {
                roots.contains(&input.source_id())
                    && input.root_identity() == Some("src")
                    && input.logical_path() == Some(path)
            })
            .collect::<Vec<_>>()[..]
        else {
            return Err(format!("missing or ambiguous CF-X03 root {path}"));
        };
        let id = input.source_id();
        let actual = snapshot
            .sources()
            .source_text(id)
            .map_err(|e| format!("CF-X03 source: {e:?}"))?;
        if input.parsed().source_id() != id
            || actual != expected
            || (path == "Main.ko") != (id == entry)
        {
            return Err(format!("incorrect CF-X03 source/entry identity {path}"));
        }
        let mut matching = index
            .source_units()
            .iter()
            .filter(|row| row.source_id() == id);
        let unit = matching.next().ok_or("missing CF-X03 source unit")?;
        if matching.next().is_some()
            || index.source_units().get(unit.id().index()) != Some(unit)
            || unit.project_name().is_some()
            || result
                .iter()
                .any(|row: &SourceReceipt| row.source_unit == unit.id() || row.source_id == id)
        {
            return Err("ambiguous CF-X03 source unit or dependency graph".into());
        }
        result.push(SourceReceipt {
            source_id: id,
            source_unit: unit.id(),
            root_identity: Some("src".into()),
            logical_path: Some(path.into()),
            text: actual.into(),
        });
    }
    result
        .try_into()
        .map_err(|_| "incorrect CF-X03 registry cardinality".into())
}
