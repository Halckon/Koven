//! Feature-test-only observation of the exact lawful CF-X03 neighbors after
//! SPEC-1576. Never nominates or changes admission; no alternate build.
use super::*;
use crate::{MessageFormat, format::CommandOutput};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitSymbolId},
    ownership_checking::{
        UnitConditionalOwnerEdge, UnitConditionalOwnerState, UnitDropPoint, UnitDropTarget,
    },
    parser::Expression,
    type_checking::UnitExpressionId,
};
use std::{cell::RefCell, ffi::OsString};

struct Capture {
    roots: Vec<String>,
    selected: Option<Result<(), String>>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        ACTIVE.with(|slot| {
            slot.borrow_mut().take();
        });
    }
}

pub(crate) fn observe_cf_x03_neighbor_build(
    arguments: &[OsString],
    roots: &[&str],
) -> (CommandOutput, Result<(), String>) {
    assert!((1..=3).contains(&roots.len()));
    ACTIVE.with(|slot| {
        assert!(slot.borrow().is_none());
        *slot.borrow_mut() = Some(Capture {
            roots: roots.iter().map(|text| (*text).to_owned()).collect(),
            selected: None,
        });
    });
    let _reset = Reset;
    let output = crate::native_command::execute_build(arguments, MessageFormat::Human);
    let result = ACTIVE.with(|slot| {
        slot.borrow_mut()
            .take()
            .unwrap()
            .selected
            .unwrap_or_else(|| Err("actual final entry was never emitted".into()))
    });
    (output, result)
}

pub(super) fn selected_entry(
    snapshot: &UnitNameSnapshot,
    checked: &CheckedUnit<'_>,
    selection: UnitEntrySelection<'_>,
    entry: NativeUnitEntry,
    admission: ProjectAdmission,
) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(capture) = slot.as_mut() else {
            return;
        };
        if capture.selected.is_some() {
            capture.selected = Some(Err("duplicate actual entry observation".into()));
            return;
        }
        capture.selected = Some(authenticate(
            snapshot,
            checked,
            selection,
            entry,
            admission,
            &capture.roots,
        ));
    });
}

fn authenticate(
    snapshot: &UnitNameSnapshot,
    checked: &CheckedUnit<'_>,
    selection: UnitEntrySelection<'_>,
    entry: NativeUnitEntry,
    admission: ProjectAdmission,
    roots: &[String],
) -> Result<(), String> {
    if admission != ProjectAdmission::Basic {
        return Err(format!(
            "expected distinct ordinary conditional product, actual {admission:?}"
        ));
    }
    let CheckedProducts::Basic { owned, .. } = &checked.products else {
        return Err("actual prepared CF authority is not an alternate Basic product".into());
    };
    let NativeUnitEntry::NoArguments(declaration) = entry else {
        return Err("actual no-argument main missing".into());
    };
    let names = checked.names.names();
    let index = names.index();
    let selected = index
        .declarations()
        .get(declaration.index())
        .ok_or("actual entry declaration missing")?;
    let source = selected.name_span().source_id();
    let source_unit = selected.source_unit();
    if selected.id() != declaration
        || selected.kind() != SymbolKind::Function
        || snapshot.sources().slice(selected.name_span()) != Ok("main")
        || snapshot.sources().source_text(source).ok() != Some(roots[0].as_str())
    {
        return Err("actual selected main/source differs from frozen root".into());
    }
    let actual_roots = match selection {
        UnitEntrySelection::Single { source: actual, .. }
            if roots.len() == 1 && actual == source =>
        {
            vec![actual]
        }
        UnitEntrySelection::Project {
            selector,
            root_sources,
            ..
        } if roots.len() > 1
            && selector == ["main"]
            && root_sources.len() == roots.len()
            && root_sources.contains(&source) =>
        {
            root_sources.to_vec()
        }
        _ => return Err("wrong actual host or selected roots".into()),
    };
    let mut actual = actual_roots
        .iter()
        .map(|&id| {
            snapshot
                .sources()
                .source_text(id)
                .map_err(|_| "actual source text unavailable")
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut expected = roots.iter().map(String::as_str).collect::<Vec<_>>();
    actual.sort_unstable();
    expected.sort_unstable();
    if actual != expected {
        return Err("actual root roster differs from frozen legal neighbor".into());
    }
    let source_row = index
        .source_units()
        .get(source_unit.index())
        .ok_or("actual source unit missing")?;
    let parsed = snapshot
        .parsed_files()
        .get(source_unit.index())
        .ok_or("actual parsed source missing")?;
    if source_row.source_id() != source || parsed.source_id() != source {
        return Err("foreign actual source unit".into());
    }
    let resolution = names
        .source_units()
        .iter()
        .find(|row| row.source_unit() == source_unit)
        .ok_or("actual source name resolution missing")?
        .resolution();
    let symbols = resolution.symbols();
    let conditional = owned.ownership().conditional_owners();
    let actual_symbols = conditional.symbols();
    if actual_symbols.len() != 2 {
        return Err(format!(
            "expected exact two conditional owners, actual {actual_symbols:?}"
        ));
    }
    let symbol = |spelling: &str| -> Result<UnitSymbolId, String> {
        let rows = actual_symbols
            .iter()
            .copied()
            .filter(|id| {
                id.source_unit() == source_unit
                    && symbols.iter().any(|row| {
                        row.id() == id.symbol()
                            && row.kind() == SymbolKind::Variable
                            && row.span().source_id() == source
                            && snapshot.sources().slice(row.span()) == Ok(spelling)
                    })
            })
            .collect::<Vec<_>>();
        let [id] = rows.as_slice() else {
            return Err(format!("expected one actual conditional owner {spelling}"));
        };
        Ok(*id)
    };
    let first = symbol("first")?;
    let second = symbol("second")?;
    if first == second {
        return Err("conditional owners were aliased".into());
    }
    let controls = parsed
        .ast()
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            (matches!(node.payload(), Expression::If { .. })
                && snapshot.sources().slice(node.span())
                    == Ok("if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }"))
            .then_some(UnitExpressionId::new(source_unit, id))
        })
        .collect::<Vec<_>>();
    let [control] = controls.as_slice() else {
        return Err("actual complementary source If missing/ambiguous".into());
    };
    use UnitConditionalOwnerState::{Held, Moved};
    for (branch, states) in [
        (0, [(first, Moved), (second, Held)]),
        (1, [(first, Held), (second, Moved)]),
    ] {
        let actual = conditional.edge(UnitConditionalOwnerEdge::Branch {
            control: *control,
            branch,
        });
        if actual.len() != 2 || !states.iter().all(|row| actual.contains(row)) {
            return Err(format!(
                "actual conditional slot branch {branch}: {actual:?}"
            ));
        }
    }
    for id in [first, second] {
        let rows = owned
            .ownership()
            .drops()
            .iter()
            .filter(|drop| {
                drop.target() == UnitDropTarget::Named(id) && conditional.drops_at(drop.point(), id)
            })
            .collect::<Vec<_>>();
        let [drop] = rows.as_slice() else {
            return Err(format!(
                "one actual conditional cleanup required for {id:?}"
            ));
        };
        let declaration = symbols
            .iter()
            .find(|row| row.id() == id.symbol())
            .ok_or("conditional declaration absent")?;
        let UnitDropPoint::ControlTransfer(ret) = drop.point() else {
            return Err(format!(
                "actual conditional cleanup is not a source control transfer: {drop:?}"
            ));
        };
        let ret_node = parsed
            .ast()
            .expressions()
            .get(ret.expression())
            .map_err(|_| "actual cleanup return missing")?;
        if drop.value_origin() != declaration.span()
            || ret.source_unit() != source_unit
            || !matches!(ret_node.payload(), Expression::Return { value: None, .. })
            || snapshot.sources().slice(ret_node.span()) != Ok("return")
        {
            return Err("conditional cleanup not its own owner at the authored work return".into());
        }
        println!("CF-X03 alternate actual conditional cleanup {id:?} {drop:?}");
    }
    println!(
        "CF-X03 alternate actual Basic conditional source={source:?} unit={source_unit:?} first={first:?} second={second:?} control={control:?} roots={actual_roots:?}"
    );
    Ok(())
}
