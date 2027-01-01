//! TM03b: the unchanged SPEC-0276 presence/empty-container body, with concrete
//! capability representatives. Opt-in until real ordinary routing is measured.
use super::*;
use crate::ssa::model::LoanKind;

#[derive(Clone, Copy)]
enum Case {
    Long,
    Float,
    String,
    Resource,
}

impl Case {
    fn input(self) -> (&'static str, &'static str, Option<BuiltinType>) {
        match self {
            Self::Long => ("Long", "7L", Some(BuiltinType::Long)),
            Self::Float => ("Float", "7.0f", Some(BuiltinType::Float)),
            Self::String => ("String", r#""fresh""#, Some(BuiltinType::String)),
            Self::Resource => ("Resource", r#"Resource("nullable-resource")"#, None),
        }
    }

    fn move_only(self) -> bool {
        matches!(self, Self::String | Self::Resource)
    }
}

const RESOURCE: &str = "class Resource(val name: String) { deinit() { println(this.name) } }";

fn check(
    case: Case,
    project: bool,
    container: &str,
    constructor: &str,
    kind: IntrinsicTypeConstructor,
    ssa_kind: SequentialContainerKind,
    renamed: bool,
) {
    let (element, seed_text, builtin) = case.input();
    let layout = if project { "project" } else { "memory" };
    println!("TM03b {element}/{container}/{layout}: start actual frontend");
    let (mut p, q) = original(container, constructor);
    let provider_name = if renamed { "makePresence" } else { "nullable" };
    if renamed {
        p = p
            .replace("nullable(own x: T)", "makePresence(own seed: T)")
            .replace("present: T? = x", "present: T? = seed");
        assert!(p.contains("makePresence(own seed: T)"));
    }
    let authored_call = format!(
        "{}{provider_name}<{element}>({seed_text})",
        if project { "p." } else { "" }
    );
    let mut q = q.replace("p.nullable<Int>(1)", &authored_call);
    if matches!(case, Case::Resource) {
        p = p.replace("package p", &format!("package p\n{RESOURCE}"));
        if project {
            q = q.replace("package q", "package q\nimport p.Resource");
        }
    }
    if !project {
        p.push_str(&q.replace("package q", ""));
    }
    let mut sources = SourceMap::new();
    let (p_src, provider) = parsed(&mut sources, "p/provider.ko", &p);
    let second = project.then(|| parsed(&mut sources, "q/consumer.ko", &q));
    let consumer = second.as_ref().map_or(&provider, |(_, file)| file);
    let q_src = second.as_ref().map_or(p_src, |(source, _)| *source);
    let inputs = if project {
        vec![
            SourceUnitInput::new("root", "p/provider.ko", p_src, &provider),
            SourceUnitInput::new("root", "q/consumer.ko", q_src, consumer),
        ]
    } else {
        vec![SourceUnitInput::memory_document(p_src, &provider)]
    };
    assert_eq!(sources.source_text(p_src), Ok(p.as_str()));
    if project {
        assert_ne!(p_src, q_src);
        assert_eq!(sources.source_text(q_src), Ok(q.as_str()));
    }
    let (name_env, type_env) = standard_environments();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
    let entry = declaration(&names, if project { "q" } else { "p" }, "entry");
    let nullable = declaration(&names, "p", provider_name);
    let span = |id: DeclarationId, file: &lang_frontend::parser::ParsedFile| {
        let row = &names.names().index().declarations()[id.index()];
        assert_eq!(row.id(), id);
        assert_eq!(row.name_span().source_id(), file.source_id());
        file.ast().items().get(row.root()).unwrap().span()
    };
    let p_span = span(nullable, &provider);
    let q_span = span(entry, consumer);
    // The original source oracle is unchanged. Only the alpha-rename case
    // derives the terminal token from its actual authored formal and verifies
    // the initializer reference before using the same exact source-slice test.
    let present_spelling = if renamed {
        use lang_frontend::{
            name_resolution::{SymbolKind, UnitReferenceTarget},
            parser::{Expression, Item, NameMarker, ParameterModeMarker},
            type_checking::ParameterMode,
        };
        let declaration_row = &names.names().index().declarations()[nullable.index()];
        let signature = typed
            .types()
            .signatures()
            .declaration(nullable)
            .unwrap()
            .callable()
            .unwrap();
        let [checked_formal] = signature.parameters() else {
            panic!("one actual formal");
        };
        let formal_symbol = checked_formal.symbol().unwrap();
        let provider_unit = declaration_row.source_unit();
        assert_eq!(formal_symbol.source_unit(), provider_unit);
        assert_eq!(checked_formal.mode(), ParameterMode::Value);
        let source_names = &names.names().source_units()[provider_unit.index()];
        assert_eq!(source_names.source_unit(), provider_unit);
        let symbol = &source_names.resolution().symbols()[formal_symbol.symbol().index()];
        assert_eq!(symbol.id(), formal_symbol.symbol());
        assert_eq!(symbol.kind(), SymbolKind::ValueParameter);
        assert!(!symbol.is_synthetic());
        let ast = provider.ast();
        let Item::Function { parameters, .. } =
            ast.items().get(declaration_row.root()).unwrap().payload()
        else {
            panic!("actual provider declaration");
        };
        let [authored_formal] = parameters.as_slice() else {
            panic!("sole authored formal");
        };
        let NameMarker::Present(marker) = authored_formal.name else {
            panic!("actual formal marker");
        };
        assert!(matches!(
            authored_formal.mode_marker,
            Some(ParameterModeMarker::Own(_))
        ));
        assert_eq!(checked_formal.span(), authored_formal.span);
        assert_eq!(symbol.span(), marker);
        assert_eq!(marker.source_id(), p_src);
        let formal_name = sources.slice(marker).unwrap();
        assert_eq!(formal_name, "seed");
        let present_prefix = "val present: T? = ";
        let present_spelling = format!("{present_prefix}{formal_name}");
        let provider_text = sources.slice(p_span).unwrap();
        assert_eq!(provider_text.matches(&present_spelling).count(), 1);
        let start =
            p_span.start() + provider_text.find(&present_spelling).unwrap() + present_prefix.len();
        let initializer = one(
            ast.expressions().iter().filter_map(|(_, node)| {
                (matches!(node.payload(), Expression::Name)
                    && node.span().source_id() == p_src
                    && node.span().start() == start
                    && node.span().end() == start + formal_name.len())
                .then_some(node.span())
            }),
            "one actual initializer name",
        );
        let [reference] = names.names().references_at(provider_unit, initializer) else {
            panic!("one actual initializer reference");
        };
        assert_eq!(
            reference.target(),
            &UnitReferenceTarget::Symbol(formal_symbol)
        );
        present_spelling
    } else {
        "val present: T? = x".to_owned()
    };

    let arena = typed.types().types();
    let inner = if let Some(builtin) = builtin {
        arena.builtin(builtin).unwrap()
    } else {
        let resource = declaration(&names, "p", "Resource");
        arena
            .find(&UnitTypeKind::Nominal {
                declaration: resource,
                arguments: vec![],
            })
            .unwrap()
    };
    let nullable_ty = arena.find(&UnitTypeKind::Nullable(inner)).unwrap();
    let _container_ty = arena
        .find(&UnitTypeKind::Intrinsic {
            constructor: kind,
            arguments: vec![inner],
        })
        .unwrap();
    assert_ne!(inner, nullable_ty);
    let arena_len = arena.len();
    let typed_call = one(
        typed
            .types()
            .calls()
            .iter()
            .filter(|row| row.target() == UnitCallTarget::Declaration(nullable)),
        "one actual generic demand",
    );
    assert_eq!(typed_call.instance().type_arguments(), &[inner]);
    assert_eq!(
        typed_call.expression().source_unit(),
        names.names().index().declarations()[entry.index()].source_unit()
    );
    let node = consumer
        .ast()
        .expressions()
        .get(typed_call.expression().expression())
        .unwrap();
    assert_eq!(sources.slice(node.span()), Ok(authored_call.as_str()));
    println!("TM03b {element}/{container}/{layout}: actual frontend sealed");
    let lower = || {
        observe(|| {
            lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &type_env, &typed, &owned, entry,
            )
        })
    };
    // Report only the two actually observed String/Array caller failures.
    // The scoped observer records the original visited gates, without rerunning
    // admission or changing the ordinary route, and prints the row before the
    // unchanged strict physical/route assertions below.
    let (lowered, routes) =
        if matches!(case, Case::String) && ssa_kind == SequentialContainerKind::Array {
            let (result, visited) =
                crate::ssa::refine::route_gate_trace::observe_partial(&[q_span], || {
                    let result = lower();
                    crate::ssa::refine::route_gate_trace::assert_tm03b_string_driver(q_span, true);
                    result
                });
            assert!(
                visited,
                "TM03b String/Array/{layout}: actual caller entry was not observed"
            );
            result
        } else {
            lower()
        };
    let (program, id) = lowered.unwrap_or_else(|error| {
        panic!(
            "TM03b {element}/{container}/{layout}: actual lowering {error:?}, completed {routes:?}"
        )
    });
    verify_program(&program).unwrap();
    crate::llvm::render_verified_program_with_entry(&program, id).unwrap();
    assert_eq!(typed.types().types().len(), arena_len);
    let module = program.module(id.module()).unwrap();
    let caller = module.function(id).unwrap();
    assert_eq!(caller.origin, Origin::Source(q_span));
    let worker = one(
        module
            .functions
            .iter()
            .filter(|f| f.origin == Origin::Source(p_span)),
        "one source-qualified worker for the actual specialization",
    );
    let caller_refine = exact_route(caller, &routes, layout);
    let worker_refine = exact_route(worker, &routes, layout);
    let [formal @ EntityId::Value(_)] = worker
        .block(worker.entry_block().unwrap())
        .unwrap()
        .parameters
        .as_slice()
    else {
        panic!("actual owning formal")
    };
    let inner_ssa = worker.entity(*formal).unwrap().ty.semantic_type();
    let mut deinit_refine = true;
    match case {
        Case::Long => assert_eq!(
            module.type_kind(inner_ssa),
            Some(&SsaTypeKind::Integer {
                bits: 64,
                signed: true
            })
        ),
        Case::Float => assert_eq!(module.type_kind(inner_ssa), Some(&SsaTypeKind::Float32)),
        Case::String => assert_eq!(module.type_kind(inner_ssa), Some(&SsaTypeKind::StringOwner)),
        Case::Resource => {
            assert!(matches!(
                module.type_kind(inner_ssa),
                Some(SsaTypeKind::HeapOwner {
                    payload: Some(_),
                    boxed: false,
                    ..
                })
            ));
            let resource = declaration(&names, "p", "Resource");
            let deinit = module
                .function(
                    module
                        .deinit(inner_ssa)
                        .expect("actual resource cleanup target"),
                )
                .unwrap();
            assert!(within(
                &sources,
                span(resource, &provider),
                "deinit() { println(this.name) }",
                &deinit.origin
            ));
            assert!(
                matches!(deinit.receiver(), Some(EntityType::Loan {kind: LoanKind::Shared, target}) if target == inner_ssa)
            );
            deinit_refine = exact_route(deinit, &routes, layout);
        }
    }
    let call = one(caller.instructions.iter().filter(|row| matches!(row.operation, Operation::DirectCall { callee, .. } if callee == worker.id())), "actual dispatch to specialization");
    assert!(within(&sources, q_span, &authored_call, &call.origin));
    let Operation::DirectCall {
        receiver,
        arguments,
        ..
    } = &call.operation
    else {
        unreachable!()
    };
    assert!(receiver.is_none());
    let [argument] = arguments.as_slice() else {
        panic!("one actual argument")
    };
    assert_eq!(
        caller.entity(*argument).unwrap().ty,
        EntityType::Value(inner_ssa)
    );
    let seed = one(
        caller.instructions.iter().filter(|row| {
            within(&sources, q_span, &authored_call, &row.origin)
                && match (&row.operation, case) {
                    (Operation::Constant(ScalarConstant::Integer(7)), Case::Long) => true,
                    (Operation::Constant(ScalarConstant::Float32(bits)), Case::Float) => {
                        *bits == 7.0_f32.to_bits()
                    }
                    (Operation::StringLiteral { bytes, string }, Case::String) => {
                        bytes == b"fresh" && *string == inner_ssa
                    }
                    (Operation::HeapAllocate { owner, .. }, Case::Resource) => *owner == inner_ssa,
                    _ => false,
                }
        }),
        "source-bound argument seed",
    );
    assert!(rooted(caller, *argument, value(seed)));
    if let Operation::HeapAllocate { payload, .. } = seed.operation {
        let payload_row = result(caller, EntityId::Value(payload)).unwrap();
        let Operation::AggregateConstruct { fields, .. } = &payload_row.operation else {
            panic!("actual constructor payload")
        };
        let [field] = fields.as_slice() else {
            panic!("sole Resource.name")
        };
        let text = one(caller.instructions.iter().filter(|row| {
            within(&sources, q_span, &authored_call, &row.origin)
                && matches!(&row.operation, Operation::StringLiteral { bytes, .. } if bytes == b"nullable-resource")
        }), "actual resource name");
        assert!(rooted(caller, EntityId::Value(*field), value(text)));
    }

    let absent_row = one(
        worker.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::NullableNull { .. })
                && within(&sources, p_span, "val absent: T? = null", &row.origin)
        }),
        "actual absent initializer",
    );
    let wrap = one(
        worker.instructions.iter().filter(|row| {
            matches!(row.operation, Operation::NullableWrap { .. })
                && within(&sources, p_span, &present_spelling, &row.origin)
        }),
        "actual present initializer",
    );
    let Operation::NullableNull {
        nullable: absent_ty,
    } = absent_row.operation
    else {
        unreachable!()
    };
    let Operation::NullableWrap {
        nullable: present_ty,
        owner,
    } = wrap.operation
    else {
        unreachable!()
    };
    assert_eq!(absent_ty, present_ty);
    let expected = match case {
        Case::Resource => SsaTypeKind::NullableHandle { inner: inner_ssa },
        _ => SsaTypeKind::InlineNullable {
            inner: inner_ssa,
            niche: matches!(case, Case::String),
        },
    };
    assert_eq!(module.type_kind(present_ty), Some(&expected));
    assert!(rooted(worker, EntityId::Value(owner), *formal));
    let absent = value(absent_row);
    let present = value(wrap);
    assert_ne!(absent, present);
    let construct = one(
        worker
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::ContainerConstruct { .. })),
        "actual empty owner",
    );
    assert!(within(
        &sources,
        p_span,
        &format!("{constructor}()"),
        &construct.origin
    ));
    let Operation::ContainerConstruct {
        container: empty_type,
        elements,
    } = &construct.operation
    else {
        unreachable!()
    };
    assert!(elements.is_empty());
    assert_eq!(
        module.type_kind(*empty_type),
        Some(&SsaTypeKind::SequentialContainer {
            kind: ssa_kind,
            element: inner_ssa
        })
    );
    let length = one(
        worker
            .instructions
            .iter()
            .filter(|row| matches!(row.operation, Operation::ContainerLength { .. })),
        "actual size",
    );
    assert!(within(&sources, p_span, "empty.size", &length.origin));
    let Operation::ContainerLength {
        owner: length_receiver,
    } = length.operation
    else {
        unreachable!()
    };
    probe_container_receiver(worker, length_receiver, value(construct));
    let error = one(
        worker.blocks.iter().filter(|block| {
            block
                .terminator
                .as_ref()
                .is_some_and(|term| matches!(term.kind, TerminatorKind::Abort))
        }),
        "authored error block",
    );
    assert!(within(
        &sources,
        p_span,
        r#"error("nullable presence mismatch")"#,
        &error.terminator.as_ref().unwrap().origin
    ));

    let trace = presence_trace(
        worker,
        absent,
        present,
        [true, false],
        value(length),
        error.id,
    );
    assert!(!trace.0);
    for conditions in [[false, false], [true, true], [false, true]] {
        assert!(presence_path(
            worker,
            absent,
            present,
            conditions,
            value(length),
            error.id
        ));
    }
    let rows = trace
        .1
        .iter()
        .flat_map(|block| {
            worker
                .block(*block)
                .unwrap()
                .instructions
                .iter()
                .map(|id| worker.instruction(*id).unwrap())
        })
        .collect::<Vec<_>>();
    let retirements = |root| {
        rows.iter()
            .enumerate()
            .filter_map(|(i, row)| match row.operation {
                Operation::Drop { owner } if rooted(worker, EntityId::Value(owner), root) => {
                    Some(i)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let empty_drops = retirements(value(construct));
    let [empty_drop] = empty_drops.as_slice() else {
        panic!("one same empty container retirement")
    };
    assert!(rows.iter().position(|row| row.id == length.id).unwrap() < *empty_drop);
    assert_eq!(
        retirements(present).len(),
        usize::from(case.move_only()),
        "same wrapped owner retires once if MoveOnly"
    );
    assert!(
        retirements(*formal).is_empty(),
        "no second retirement of the moved inner value"
    );
    if case.move_only() {
        assert!(caller.instructions.iter().all(|row| !matches!(row.operation, Operation::Drop { owner } if rooted(caller, EntityId::Value(owner), value(seed)))));
    }
    println!(
        "TM03b {element}/{container}/{layout}: actual SSA/LLVM and normal-path cleanup verified; caller R={caller_refine}, worker R={worker_refine}, applicable deinit R={deinit_refine}"
    );
    assert!(
        caller_refine && worker_refine && deinit_refine,
        "TM03b actual ordinary Refine required, not compatibility"
    );
}

macro_rules! cases {
    ($test:ident, $case:expr, $project:expr) => {
        #[test]
        #[ignore = "TM03b explicit ordinary route/physical cleanup probe, no native execution"]
        fn $test() {
            for (container, constructor, kind, physical) in [
                (
                    "Array",
                    "arrayOf",
                    IntrinsicTypeConstructor::Array,
                    SequentialContainerKind::Array,
                ),
                (
                    "List",
                    "listOf",
                    IntrinsicTypeConstructor::List,
                    SequentialContainerKind::List,
                ),
                (
                    "MutableList",
                    "mutableListOf",
                    IntrinsicTypeConstructor::MutableList,
                    SequentialContainerKind::MutableList,
                ),
            ] {
                check(
                    $case,
                    $project,
                    container,
                    constructor,
                    kind,
                    physical,
                    false,
                );
            }
        }
    };
}

cases!(tm03b_long_memory, Case::Long, false);
cases!(tm03b_long_project, Case::Long, true);
cases!(tm03b_float_memory, Case::Float, false);
cases!(tm03b_float_project, Case::Float, true);
cases!(tm03b_string_memory, Case::String, false);
cases!(tm03b_string_project, Case::String, true);
cases!(tm03b_resource_memory, Case::Resource, false);
cases!(tm03b_resource_project, Case::Resource, true);

#[test]
#[ignore = "TM03b String same generic provider and formal, renamed"]
fn tm03b_string_renamed_provider_and_formal_both_layouts() {
    for project in [false, true] {
        check(
            Case::String,
            project,
            "Array",
            "arrayOf",
            IntrinsicTypeConstructor::Array,
            SequentialContainerKind::Array,
            true,
        );
    }
}

#[test]
#[ignore = "TM03b neighbor family observation, not a new route contract"]
fn tm03b_string_adjacent_operands_do_not_use_narrow_family() {
    for project in [false, true] {
        for variant in [
            "grouped",
            "computed",
            "named",
            "extra_statement",
            "borrowed",
        ] {
            let (mut p, q) = original("Array", "arrayOf");
            let prefix = if project { "p." } else { "" };
            let call = match variant {
                "grouped" => format!(r#"{prefix}nullable<String>(("fresh"))"#),
                "computed" => format!(r#"{prefix}nullable<String>("fr" + "esh")"#),
                "named" => format!(r#"{prefix}nullable<String>(x = "fresh")"#),
                "extra_statement" | "borrowed" => format!(r#"{prefix}nullable<String>("fresh")"#),
                _ => unreachable!(),
            };
            let mut q = q.replace("p.nullable<Int>(1)", &call);
            if variant == "borrowed" {
                p = "package p\nfun <T> nullable(borrow x: T): Int { val empty: Array<T> = arrayOf(); return empty.size }".into();
            }
            if variant == "extra_statement" {
                q = q.replace("if (", "println(\"prefix\")\n                if (");
            }
            if !project {
                p.push_str(&q.replace("package q", ""));
            }
            let mut sources = SourceMap::new();
            let (p_src, provider) = parsed(&mut sources, "p/provider.ko", &p);
            let second = project.then(|| parsed(&mut sources, "q/consumer.ko", &q));
            let consumer = second.as_ref().map_or(&provider, |(_, file)| file);
            let q_src = second.as_ref().map_or(p_src, |(source, _)| *source);
            let inputs = if project {
                vec![
                    SourceUnitInput::new("root", "p/provider.ko", p_src, &provider),
                    SourceUnitInput::new("root", "q/consumer.ko", q_src, consumer),
                ]
            } else {
                vec![SourceUnitInput::memory_document(p_src, &provider)]
            };
            let (name_env, type_env) = standard_environments();
            let (names, typed, owned) = analyze(&sources, &inputs, &name_env, &type_env);
            let entry = declaration(&names, if project { "q" } else { "p" }, "entry");
            let row = &names.names().index().declarations()[entry.index()];
            let scope = consumer.ast().items().get(row.root()).unwrap().span();
            assert_eq!(scope.source_id(), q_src);
            let (lowered, visited) =
                crate::ssa::refine::route_gate_trace::observe_partial(&[scope], || {
                    let result = lower_scalar_unit_with_entry(
                        &sources, &inputs, &names, &type_env, &typed, &owned, entry,
                    );
                    crate::ssa::refine::route_gate_trace::assert_tm03b_string_driver(scope, false);
                    result
                });
            assert!(visited, "{variant}/{project}: actual entry not observed");
            // These are family-negative, not necessarily compiler-negative.
            // Existing independent routes can still lower them correctly.
            let (program, id) =
                lowered.unwrap_or_else(|error| panic!("{variant}/{project}: {error:?}"));
            verify_program(&program).unwrap();
            crate::llvm::render_verified_program_with_entry(&program, id).unwrap();
        }
    }
}
