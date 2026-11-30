//! Preserve the historical dynamic Map environment oracle under the crate test boundary.
#[path = "../../tests/support/map_replacement_shared.rs"]
mod replacement;
#[path = "../../tests/support/closure_safety.rs"]
mod support;
use crate::{ast::ExpressionId, name_resolution::SymbolKind, ownership_checking::*};
use replacement::{expression, inspect_exit, old_declaration, replacement_body};
use support::Case;

// Single's published dynamic environment contract is checked without manufacturing a Unit analogue.
fn inspect_single_instances(
    owned: &OwnershipCheckedFile,
    old: ExpressionId,
    new: ExpressionId,
    old_root: ClosureCaptureSource,
    new_root: ClosureCaptureSource,
    old_point: DropPoint,
    call: ExpressionId,
) {
    let table = owned.cleanup_conditions();
    let ends=owned.cleanup_steps().iter().filter(|(_,a)|matches!(a,IterationCleanupAction::EndCaptureLoan {closure,..} if *closure==old || *closure==new)).collect::<Vec<_>>();
    assert_eq!(
        ends.len(),
        3,
        "old ASAP once plus new on two disjoint paths: {ends:?}"
    );
    for (closure, root, count) in [(old, old_root, 1), (new, new_root, 2)] {
        let creates = owned
            .cleanup_steps()
            .iter()
            .filter_map(|(p, a)| match a {
                IterationCleanupAction::CreateClosureOwner { owner, closure: c }
                    if *c == closure =>
                {
                    Some((*p, *owner))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(formed_at, formed)] = creates.as_slice() else {
            panic!("one actual closure formation")
        };
        assert_eq!(*formed_at, DropPoint::AfterExpression(closure));
        assert!(
            matches!(table.owner_value(*formed),Some(CleanupOwnerValue::Closure{expression,..}) if *expression==closure)
        );
        let selected=ends.iter().filter(|(_,a)|matches!(a,IterationCleanupAction::EndCaptureLoan{closure:c,..} if *c==closure)).collect::<Vec<_>>();
        assert_eq!(selected.len(), count);
        for (point, action) in selected {
            let IterationCleanupAction::EndCaptureLoan {
                owner,
                instance_address,
                capture_slot,
                condition,
                source,
                value,
                ..
            } = action
            else {
                unreachable!()
            };
            assert_eq!(
                *condition, None,
                "these source branches use actual cleanup points, no conditional bypass"
            );
            assert_eq!(*owner, *formed);
            assert_eq!(*source, root);
            assert_eq!(*value, CleanupCaptureValue::Place(root));
            let address = table.instance_address(*instance_address).unwrap();
            assert_eq!(address.root(), *formed);
            assert!(address.capture_path().is_empty());
            assert_eq!(*capture_slot, table.capture_slot(*formed, root));
            let slot = table
                .capture_slot_value(capture_slot.expect("one real capture slot"))
                .unwrap();
            assert_eq!(slot.environment(), *formed);
            assert_eq!(slot.closure(), closure);
            assert_eq!(slot.source(), root);
            assert_eq!(slot.position(), 0);
            if closure == old {
                assert_eq!(*point, old_point);
            }
            let at_point = owned
                .cleanup_steps()
                .iter()
                .filter(|(p, _)| p == point)
                .map(|(_, a)| a)
                .collect::<Vec<_>>();
            let drop_at=at_point.iter().position(|a|matches!(a,IterationCleanupAction::Drop(d) if d.owner()==Some(*formed)&&d.condition().is_none())).expect("same current environment is dropped before its capture ends");
            let end_at = at_point
                .iter()
                .position(|a| std::ptr::eq(*a, action))
                .unwrap();
            assert!(drop_at < end_at);
        }
        if closure == new {
            assert_eq!(ends.iter().filter(|(p,a)|*p==DropPoint::CallReturn(call)&&matches!(a,IterationCleanupAction::EndCaptureLoan{closure:c,..} if *c==new)).count(),1);
        }
    }
}

// Keep the unavailable dynamic environment identity oracle local to this one
// matrix; the shared safety harness and other suites use only Unit.
fn inspect_legacy_replacement(case: &Case, component: &str, transfer: &str) -> Result<(), String> {
    use lang_frontend::{
        name_resolution::resolve_names,
        type_checking::{check_types, complete_file_types, standard_environments},
    };
    assert!(case.rejected.is_none());
    let (sources, _, file, _) = support::prepare(case)?;
    let (name_environment, environment) = standard_environments();
    let names = resolve_names(&sources, &file, &name_environment)
        .map_err(|e| format!("legacy names {e:?}"))?;
    assert!(names.diagnostics().is_empty());
    let typed = check_types(&sources, &file, &names, &environment)
        .map_err(|e| format!("legacy raw {e:?}"))?;
    assert!(typed.diagnostics().is_empty());
    let complete = complete_file_types(&sources, &file, &names, &environment, &typed)
        .map_err(|e| format!("legacy complete {e:?}"))?;
    assert!(complete.is_same_analysis(&typed));
    let owned = check_ownership(&sources, &file, &names, complete.types())
        .map_err(|e| format!("legacy ownership {e:?}"))?;
    assert!(owned.is_compatible_with(&names, &typed));
    assert!(owned.diagnostics().is_empty());
    assert!(owned.deferred().is_empty());
    assert!(!owned.captures().is_empty());
    validate_iteration_facts(&file, &names, &typed, &owned)
        .map_err(|e| format!("legacy facts {e:?}"))?;
    let (sources, file, names, owned) = (&sources, &file, &names, &owned);
    let (old_text, new_text) = if component == "value" {
        ("{ read(key) }", "{ read(value) }")
    } else {
        ("{ read(value) }", "{ read(key) }")
    };
    let symbol = |name| {
        let items = names
            .symbols()
            .iter()
            .filter(|s| s.name() == name && (name == "saved" || s.kind() == SymbolKind::ForBinding))
            .collect::<Vec<_>>();
        let [item] = items.as_slice() else {
            panic!("unique real For binding {name}")
        };
        item.id()
    };
    let old = expression(sources, file, old_text);
    let new = expression(sources, file, new_text);
    let old_root =
        ClosureCaptureSource::Symbol(symbol(if component == "value" { "key" } else { "value" }));
    let new_root = ClosureCaptureSource::Symbol(symbol(component));
    inspect_single_instances(
        owned,
        old,
        new,
        old_root,
        new_root,
        DropPoint::AfterStatement(old_declaration(sources, file)),
        expression(sources, file, "saved()"),
    );
    inspect_exit!(
        owned,
        expression(sources, file, new_text),
        expression(sources, file, old_text),
        symbol("key"),
        symbol("value"),
        ClosureCaptureSource::Symbol,
        IterationCleanupAction,
        IterationExitKind,
        DropPoint,
        component,
        transfer,
        symbol("saved"),
        DropPoint::AfterStatement(old_declaration(sources, file)),
        expression(sources, file, "saved()"),
        DropTarget
    );
    Ok(())
}

#[test]
fn replacement_capture_keeps_original_dynamic_slot_and_exit_addresses() {
    for component in ["key", "value"] {
        for transfer in ["break", "continue", "return"] {
            let case = Case {
                body: replacement_body(component, transfer),
                rejected: None,
            };
            let result = inspect_legacy_replacement(&case, component, transfer);
            assert!(
                matches!(result, Ok(())),
                "legacy instance slot/address {component} {transfer}: {result:#?}"
            );
        }
    }
}
