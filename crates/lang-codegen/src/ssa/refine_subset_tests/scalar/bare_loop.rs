use crate::ssa::refine_subset_tests::route;

#[test]
fn ordinary_scalar_bare_loop_routes_without_nullable_anchor() {
    use crate::ssa::model::{Operation, TerminatorKind};

    const BODY: &str = "var i = 0; loop { i = i + 1; if (i >= limit) { break } }; return i";
    let plain = format!("fun f(limit: Int): Int {{ {BODY} }}");
    let anchored = format!("fun f(limit: Int): Int {{ val anchor: Int? = null; {BODY} }}");
    for source in [&anchored, &plain] {
        let (result, routed) = route(source);
        let program = result.expect("ordinary Unit must lower");
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert!(
            routed,
            "the scalar-only loop does not require an unrelated anchor: {source}"
        );
        let function = program.modules[0]
            .functions
            .iter()
            .find(|f| f.name.contains(".f.d"))
            .unwrap();
        assert!(
            function
                .instructions
                .iter()
                .any(|i| matches!(i.operation, Operation::CheckedArithmetic { .. }))
        );
        assert!(function.blocks.iter().any(|block| matches!(
            block.terminator.as_ref().map(|term| &term.kind),
            Some(TerminatorKind::Conditional { .. })
        )));
    }
    let source = format!(
        "{plain}\nfun main(): Unit {{ if (f(5) == 5 && f(0) == 1) {{ println(\"ok\") }} }}"
    );
    let output = crate::native_tests::emit_link_and_run("scalar-bare-loop.ko", &source, "main");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"ok\n");

    let non_scalar = format!("fun f(limit: Int, text: String): Int {{ {BODY} }}");
    super::unused_shared_block::assert_refine(&non_scalar, "i + 1");
}

// L01: same ordinary scalar loop contract, with the Int control kept distinct
// from the carried result. These are diagnostic probes until measured; no
// route override, synthetic proof or additional production admission.
fn check_copyable_loop(long: bool, bare: bool, rooted: bool) {
    let (ty, zero, step, early) = if long {
        ("Long", "0L", "3L", "9L")
    } else {
        ("Float", "0.0f", "1.5f", "9.0f")
    };
    let (head, tail) = if bare {
        ("loop", "if (i >= limit) { break }")
    } else {
        ("while (i < limit)", "")
    };
    // For limit=4: break mode=1 returns step, return mode=2 returns
    // step+early, otherwise continue skips iteration 2 and returns 3*step.
    // This is a static strict SSA/LLVM route census, not a native result test.
    let source = format!(
        "fun f(limit: Int, mode: Int): {ty} {{\n\
         var i = 0\n\
         var total = {zero}\n\
         {head} {{\n\
             i = i + 1\n\
             if (i == 2) {{ continue }}\n\
             total = total + {step}\n\
             if (mode == 2) {{ return total + {early} }}\n\
             if (mode == 1) {{ break }}\n\
             {tail}\n\
         }}\n\
         return total\n\
         }}\n"
    );
    check_copyable_loop_source(&source, long, head, step, early, rooted);
}

fn check_copyable_loop_source(
    source: &str,
    long: bool,
    head: &str,
    step: &str,
    early: &str,
    rooted: bool,
) {
    use crate::ssa::{
        model::{
            CheckedArithmeticOperator, EntityId, FloatOperator, Operation, Origin, SsaTypeKind,
            TerminatorKind,
        },
        refine::observe_routing,
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, parsed},
        verify::verify_program,
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };

    let (ty, expected) = if long {
        (
            "Long",
            SsaTypeKind::Integer {
                bits: 64,
                signed: true,
            },
        )
    } else {
        ("Float", SsaTypeKind::Float32)
    };
    let layout = if rooted { "rooted" } else { "memory" };
    let mut sources = SourceMap::new();
    let (sid, file) = parsed(&mut sources, "copyable-loop.ko", source);
    assert_eq!(sources.source_text(sid), Ok(source));
    let input = if rooted {
        SourceUnitInput::new("root", "copyable-loop.ko", sid, &file)
    } else {
        SourceUnitInput::memory_document(sid, &file)
    };
    let inputs = [input];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let [decl] = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|d| d.name() == "f")
        .collect::<Vec<_>>()[..]
    else {
        panic!("one source-qualified f")
    };
    assert_eq!(decl.name_span().source_id(), sid);
    let span = file.ast().items().get(decl.root()).unwrap().span();
    let lower = || {
        observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &types,
                &typed,
                &owned,
                decl.id(),
            )
        })
    };
    let ((lowered, routes), completed) = if long {
        (lower(), None)
    } else {
        // The prior strict Float probe verified the artifact but had no
        // Refine completion names. Observe the *same* actual ordinary attempt
        // and distinguish an explicit fallback from a missing observer row.
        let ((result, completed), visited) =
            crate::ssa::refine::route_gate_trace::observe_partial(&[span], || {
                let result = crate::ssa::unit_lower::compatibility_census::observe(lower);
                crate::ssa::refine::route_gate_trace::assert_l01_float_loop(span, true);
                result
            });
        println!(
            "L01 {ty}/{head}/{layout}: actual gate entry visited={visited}; completed={completed:?}"
        );
        (result, Some(completed))
    };
    let (program, entry) = lowered
        .unwrap_or_else(|error| panic!("L01 {ty}/{head}/{layout}: {error:?}; routes={routes:?}"));
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = program.module(entry.module()).unwrap();
    let function = module.function(entry).unwrap();
    assert_eq!(function.origin, Origin::Source(span));
    if let Some(completed) = completed {
        let key = (function.name.clone(), span.start(), span.end());
        let paths = completed
            .iter()
            .filter_map(|(&path, rows)| rows.contains(&key).then_some(path))
            .collect::<Vec<_>>();
        let [path] = paths.as_slice() else {
            panic!(
                "L01 {ty}/{head}/{layout}: missing or ambiguous actual completed route for {key:?}: {completed:?}"
            );
        };
        println!(
            "L01 {ty}/{head}/{layout}: actual completed entry={entry:?} span={span:?} route={path}"
        );
        assert_eq!(
            *path == "refine",
            routes.contains(&function.name),
            "refine observation and completed path disagree"
        );
    }
    assert!(
        routes.contains(&function.name),
        "L01 {ty}/{head}/{layout}: {routes:?}"
    );
    let [result] = function.return_types.as_slice() else {
        panic!("one carried scalar result")
    };
    assert_eq!(module.type_kind(*result), Some(&expected));
    let scalar_kind = |value| {
        module.type_kind(
            function
                .entity(EntityId::Value(value))
                .unwrap()
                .ty
                .semantic_type(),
        )
    };
    let int = SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    };
    let mut control_updates = 0;
    let mut carrier_updates = 0;
    let mut early_updates = 0;
    let add_step = format!("total + {step}");
    let add_early = format!("total + {early}");
    for row in &function.instructions {
        let (left, right, float) = match row.operation {
            Operation::CheckedArithmetic {
                operator: CheckedArithmeticOperator::Add,
                left,
                right,
            } => (left, right, false),
            Operation::FloatArithmetic {
                operator: FloatOperator::Add,
                left,
                right: Some(right),
            } => (left, right, true),
            Operation::Drop { .. } => panic!("Copyable scalar loop must not drop an owner"),
            _ => continue,
        };
        let at = row.origin.span();
        assert_eq!(at.source_id(), sid);
        let spelling = sources.slice(at).unwrap();
        if spelling == "i + 1" {
            assert!(!float);
            assert_eq!(scalar_kind(left), Some(&int));
            assert_eq!(scalar_kind(right), Some(&int));
            control_updates += 1;
        } else if spelling == add_step || spelling == add_early {
            assert_eq!(float, !long);
            assert_eq!(scalar_kind(left), Some(&expected));
            assert_eq!(scalar_kind(right), Some(&expected));
            if spelling == add_step {
                carrier_updates += 1;
            } else {
                early_updates += 1;
            }
        }
    }
    assert_eq!(
        (control_updates, carrier_updates, early_updates),
        (1, 1, 1),
        "separate source-qualified control, body carrier and early-return arithmetic"
    );
    let mut returns = 0;
    let mut branches = 0;
    for block in &function.blocks {
        match &block.terminator.as_ref().unwrap().kind {
            TerminatorKind::Return { values } => {
                let [value] = values.as_slice() else {
                    panic!("one actual scalar return")
                };
                assert_eq!(scalar_kind(*value), Some(&expected));
                returns += 1;
            }
            TerminatorKind::Conditional { .. } => branches += 1,
            _ => {}
        }
    }
    assert!(
        returns >= 1 && branches >= 3,
        "actual conditional loop and normal returns"
    );
    println!(
        "L01 {ty}/{head}/{layout}: actual source={span:?}; Refine, SSA/LLVM verified; returns={returns}, conditional={branches}"
    );
}

macro_rules! copyable_loop_probe {
    ($test:ident, $long:expr, $bare:expr, $rooted:expr) => {
        #[test]
        #[ignore = "L01 explicit ordinary scalar-loop carrier route census; no native execution"]
        fn $test() {
            check_copyable_loop($long, $bare, $rooted);
        }
    };
}
copyable_loop_probe!(l01_long_while_memory, true, false, false);
copyable_loop_probe!(l01_long_while_rooted, true, false, true);
copyable_loop_probe!(l01_long_bare_memory, true, true, false);
copyable_loop_probe!(l01_long_bare_rooted, true, true, true);
copyable_loop_probe!(l01_float_while_memory, false, false, false);
copyable_loop_probe!(l01_float_while_rooted, false, false, true);
copyable_loop_probe!(l01_float_bare_memory, false, true, false);
copyable_loop_probe!(l01_float_bare_rooted, false, true, true);

#[test]
#[ignore = "L01 same source as native rounding control, actual strict route and physical width"]
fn l01_float_rounding_controls_both_layouts() {
    let source = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/l01-float32-rounding.ko.in"
    ));
    for rooted in [false, true] {
        check_copyable_loop_source(source, false, "while (i < limit)", "1.0f", "1f", rooted);
    }
}

// Names and literal values are deliberately different from the original
// witnesses. Check the new family's actual decision, not just route names.
const RENAMED_FLOAT_LOOP: &str = r#"fun f(bound: Int, choice: Int): Float {
    var cursor = 0
    var sum = 0.0f
    while (cursor < bound) {
        cursor = cursor + 1
        if (cursor == 3) { continue }
        sum = sum + 2.5f
        if (choice == 7) { return sum + 8.0f }
        if (choice == 5) { break }
    }
    return sum
}"#;

fn l01_family_trial(source: &str, rooted: bool, expected: bool) {
    use crate::ssa::{
        LoweringErrorKind,
        model::Origin,
        refine::{observe_routing, route_gate_trace},
        unit_lower::lower_scalar_unit_with_entry,
        unit_lower_test_support::{analyze, parsed},
    };
    use lang_frontend::{
        name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
    };
    let mut sources = SourceMap::new();
    let (id, file) = parsed(&mut sources, "float-loop-neighbor.ko", source);
    let input = if rooted {
        SourceUnitInput::new("root", "float-loop-neighbor.ko", id, &file)
    } else {
        SourceUnitInput::memory_document(id, &file)
    };
    let inputs = [input];
    let (environment, types) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &environment, &types);
    let [decl] = names
        .names()
        .index()
        .declarations()
        .iter()
        .filter(|d| d.name() == "f")
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact one f");
    };
    assert_eq!(decl.name_span().source_id(), id);
    let span = file.ast().items().get(decl.root()).unwrap().span();
    let ((lowered, routes), _) = route_gate_trace::observe_partial(&[span], || {
        let result = observe_routing(|| {
            lower_scalar_unit_with_entry(
                &sources,
                &inputs,
                &names,
                &types,
                &typed,
                &owned,
                decl.id(),
            )
        });
        route_gate_trace::assert_l01_float_loop(span, expected);
        result
    });
    match lowered {
        Ok((program, entry)) => {
            crate::ssa::verify::verify_program(&program).unwrap();
            crate::llvm::render_verified_program(&program).unwrap();
            let function = program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap();
            assert_eq!(function.origin, Origin::Source(span));
            if expected {
                assert!(routes.contains(&function.name));
            }
        }
        Err(error) => assert!(
            !expected && error.kind == LoweringErrorKind::UnsupportedNode,
            "unexpected ordinary lowering: {error:?}"
        ),
    }
}

#[test]
#[ignore = "L01 actual renamed-symbol narrow family verification"]
fn l01_float_renamed_symbols_both_layouts() {
    for rooted in [false, true] {
        l01_family_trial(RENAMED_FLOAT_LOOP, rooted, true);
    }
}

#[test]
#[ignore = "L01 narrow family exclusions; other existing routes are not forbidden"]
fn l01_float_adjacency_does_not_open_wider_families() {
    let nonloop = "fun f(bound: Int, choice: Int): Float { return 1.5f }";
    let double = RENAMED_FLOAT_LOOP
        .replace("Float", "Double")
        .replace("0.0f", "0.0")
        .replace("2.5f", "2.5")
        .replace("8.0f", "8.0");
    let nested = RENAMED_FLOAT_LOOP.replace(
        "cursor = cursor + 1",
        "while (cursor < bound) { break }; cursor = cursor + 1",
    );
    let call = RENAMED_FLOAT_LOOP.replace("cursor = cursor + 1", "ping(); cursor = cursor + 1")
        + "\nfun ping(): Unit {}";
    let extra_owner = RENAMED_FLOAT_LOOP.replace(
        "var sum =",
        "val text = \"extra\"; println(text); var sum =",
    );
    let inout = RENAMED_FLOAT_LOOP.replace("bound: Int", "inout bound: Int");
    for rooted in [false, true] {
        for source in [
            nonloop,
            double.as_str(),
            nested.as_str(),
            call.as_str(),
            extra_owner.as_str(),
            inout.as_str(),
        ] {
            l01_family_trial(source, rooted, false);
        }
    }
}
