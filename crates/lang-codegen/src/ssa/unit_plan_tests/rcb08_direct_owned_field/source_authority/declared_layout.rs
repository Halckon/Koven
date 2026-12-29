//! Real source, actual complete callable worklist and actual declarations.
use super::*;
use crate::ssa::{unit_lower::direct_field_probe, unit_plan::direct_owned_field::Request};

#[test]
#[ignore = "RCB08 dormant actual complete ordinary plan and nominal field declaration"]
fn rcb08_direct_owned_field_actual_complete_plan_and_declarations() {
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "rcb08-layout.ko", SOURCE);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "rcb08-layout.ko", source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (ne, te) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &ne, &te);
        let view = owned_compilation_unit_view(&sources, &inputs, &names, &te, &typed, &owned)
            .expect("genuine ordinary view");
        let caller = declaration(&names, "main");
        let seal = authenticate(&file, &names, &typed, &owned, caller)
            .expect("exact authored source seal");
        let request = Request {
            caller,
            captured: seal.captured,
            resource_ctor: seal.resource_ctor,
            holder: seal.holder,
            holder_type: seal.holder_type,
            holder_declaration: seal.holder_declaration,
            field: seal.field,
            formation: seal.formation,
            constructor: seal.constructor,
            projection: seal.projection,
            invoke: seal.invoke,
            lexical_exit: seal.lexical_exit,
        };
        direct_field_probe::observe(&view, request)
            .expect("actual private complete worklist and exact field/closure/deinit declaration");
        let ordinary = plan_unit_instances(&sources, &inputs, &names, &te, &typed, &owned, caller)
            .expect_err("private declarations never enable public plan");
        assert_eq!(ordinary.kind, LoweringErrorKind::UnsupportedNode);
        assert_eq!(
            sources.slice(ordinary.span.expect("actual original source gate")),
            Ok("d")
        );
    }
}

#[test]
#[ignore = "RCB08 private actual complete Refine body and immutable field replay"]
fn rcb08_direct_owned_field_actual_private_body() {
    exercise_private_body(false);
}

#[test]
#[ignore = "RCB08 actual restored private body emits, links and runs, not public admission"]
fn rcb08_direct_owned_field_actual_private_native() {
    exercise_private_body(true);
}

fn exercise_private_body(native: bool) {
    assert_eq!(SOURCE.len(), 238);
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "rcb08-layout.ko", SOURCE);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "rcb08-layout.ko", source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (ne, te) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &ne, &te);
        let view = owned_compilation_unit_view(&sources, &inputs, &names, &te, &typed, &owned)
            .expect("genuine ordinary view");
        let caller = declaration(&names, "main");
        let seal = authenticate(&file, &names, &typed, &owned, caller)
            .expect("exact authored source seal");
        let request = Request {
            caller,
            captured: seal.captured,
            resource_ctor: seal.resource_ctor,
            holder: seal.holder,
            holder_type: seal.holder_type,
            holder_declaration: seal.holder_declaration,
            field: seal.field,
            formation: seal.formation,
            constructor: seal.constructor,
            projection: seal.projection,
            invoke: seal.invoke,
            lexical_exit: seal.lexical_exit,
        };
        direct_field_probe::exercise(&view, request, native)
            .expect("actual private Refine body, immutable ordinary/independent replay and LLVM");
        let ordinary = plan_unit_instances(&sources, &inputs, &names, &te, &typed, &owned, caller)
            .expect_err("private body never enables public plan");
        assert_eq!(ordinary.kind, LoweringErrorKind::UnsupportedNode);
        assert_eq!(sources.slice(ordinary.span.unwrap()), Ok("d"));
    }
}
