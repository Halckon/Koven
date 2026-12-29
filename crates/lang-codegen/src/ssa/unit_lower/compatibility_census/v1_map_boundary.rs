//! Strict V1 P1 independent direct projected Map-key regression.
//! Actual ordinary Unit rows and emitted routes, not a synthetic precheck.
use super::{
    canonical_std_graph::{fingerprint, register_standard},
    observe,
};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::{NativeObjectErrorKind, owned_unit_process_program},
    ssa::{
        model::Origin,
        refine::route_gate_trace::{self, map_boundary},
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{UnitLoanTarget, owned_compilation_unit_view},
    parser::{Expression, Item, NameMarker},
    source::SourceMap,
    type_checking::{
        UnitAggregateProjectionReceiver, UnitExpressionId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

#[test]
fn v1_1498_direct_map_key_strict_verified_regression() {
    inspect_cases();
}

mod strict_physical;

fn inspect_cases() {
    for (label, raw, bytes, raw_sha, package_sha, fnv, receiver_text, key_text) in [
        (
            "1498-map-without-loop",
            include_str!("v1_map_boundary/1498-map-without-loop.ko.in"),
            229,
            "f08fb55adace8651f87417faee8bf97f5ddb3e4fbca69267eccf62dbf5e5f71a",
            "08ef4e800b942bc4e3a1f8a1b125019c3842c523d3e6b8d5f3143e023b6cdd31",
            [0x0cc1105f4551d9a1, 0x84ed1aecbfe620f4],
            "table",
            "a.next",
        ),
        (
            "1498-map-borrow",
            include_str!("v1_map_boundary/1498-map-borrow.ko.in"),
            250,
            "39a027de521aca46a1a12830860a725702d0d9e4644455a7a50c9546b13a3d6b",
            "7ea525b85ff57cd70d279852e96010c04e6c1fc4f08dd356bf11cd27f0b67b56",
            [0x0b2c584d8bfbf8f2, 0x691eed9d11dad219],
            "table",
            "k",
        ),
        (
            "1498-map-key-later-use",
            include_str!("v1_map_boundary/1498-map-key-later-use.ko.in"),
            249,
            "ca16034a89b7baad3e5138d4ce9bb9dd9f0d76c86bd2d86cf394926b7de3709f",
            "d5d44caba46336a9f96a30cd6c89734f3e0b2cf3d663a596380308da12e391fa",
            [0x9456d577841c373f, 0x387f9f38b9325bee],
            "table",
            "a.next",
        ),
        (
            "1498-map-key-var-owner",
            include_str!("v1_map_boundary/1498-map-key-var-owner.ko.in"),
            229,
            "251780d8fedb039c42f97c067390b73839316bd30fbd476add06851458497b6e",
            "bfcabe45cc68216015fa8b41e599b9778ceef3e4391709c1fe7f0ed67034026c",
            [0x57eeb9da16f436ef, 0xd6f6c0f07d7479a6],
            "table",
            "a.next",
        ),
        (
            "1498-map-key-nullable-owner",
            include_str!("v1_map_boundary/1498-map-key-nullable-owner.ko.in"),
            263,
            "6b34ef7a493fcc93fe7844eb83266ec1d7bdc8027c46d12fff3f6ddfd69d4f40",
            "19800814bbf29312e0f642a29f82cfecbbf6fae9a785083107efb78c896908af",
            [0x6a7a255a9173b389, 0xd68009261050b2e8],
            "table",
            "a.next",
        ),
        (
            "1498-map-key-var-field",
            include_str!("v1_map_boundary/1498-map-key-var-field.ko.in"),
            229,
            "cc07dec2df98f31a23f300bd0fbeb495ef4bc99ee70acca8e86c769f42c91f41",
            "de6cb790991b4cdfc7620430752e841e3e7e0cd93b98dc940a24b5d256efdb88",
            [0xe9de23652964df33, 0x67b4eaae6dc80bea],
            "table",
            "a.next",
        ),
    ] {
        let nullable_owner = label.ends_with("nullable-owner");
        let negative =
            nullable_owner || label.ends_with("var-owner") || label.ends_with("var-field");
        let later = label.ends_with("later-use");
        let packaged = format!("package app\n{raw}");
        for (layout, (root_name, path, source)) in [
            ("single", "main.ko", raw),
            ("src", "app/Main.ko", packaged.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(source.len(), bytes + 12 * layout);
            assert_eq!(fingerprint(source), fnv[layout]);
            println!(
                "V1 P1 Map {label} layout={root_name} path={path} exact SHA={} source={source:?}",
                [raw_sha, package_sha][layout]
            );
            let mut sources = SourceMap::new();
            let source_id = sources.add_source(path, source).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root_name, path, source_id)];
            let (mut names, mut env) = standard_environments();
            register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
            let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
            assert!(
                snapshot.names().diagnostics().is_empty(),
                "{:?}",
                snapshot.names().diagnostics()
            );
            let names = snapshot.validated_names().unwrap();
            let sources = snapshot.sources();
            assert_eq!(sources.source_text(source_id), Ok(source));
            let inputs = snapshot.inputs();
            let [input] = inputs
                .iter()
                .filter(|row| row.source_id() == source_id)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored source")
            };
            assert_eq!(input.root_identity(), Some(root_name));
            assert_eq!(input.logical_path(), Some(path));
            let ast = input.parsed().ast();
            let raw_types = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
            assert!(
                raw_types.diagnostics().is_empty(),
                "{:?}",
                raw_types.diagnostics()
            );
            complete_compilation_unit_types(sources, &inputs, names, &env, &raw_types).unwrap();
            let (typed, owned) =
                analyze_basic_unit_ownership(sources, &inputs, names, &env, raw_types)
                    .unwrap()
                    .into_result()
                    .expect("ordinary ownership");
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
            let owned = owned.validate().unwrap();
            let view =
                owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
            let typed = view.types();
            let owned = view.ownership();
            let names = names.names();
            let [main] = names
                .index()
                .declarations()
                .iter()
                .filter(|row| {
                    row.name_span().source_id() == source_id
                        && row.name() == "main"
                        && row.kind() == SymbolKind::Function
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored main")
            };
            let main_id = main.id();
            let unit = main.source_unit();
            let span_of = |id: UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                let span = ast.expressions().get(id.expression()).unwrap().span();
                assert_eq!(span.source_id(), source_id);
                span
            };
            let [map] = typed
                .map_require_values()
                .iter()
                .filter(|row| row.expression().source_unit() == unit)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source Map.requireValue")
            };
            let call = map.expression();
            let receiver = map.receiver();
            let key = map.key();
            assert_eq!(sources.slice(span_of(receiver)), Ok(receiver_text));
            assert_eq!(sources.slice(span_of(key)), Ok(key_text));
            assert_eq!(
                sources.slice(span_of(call)).unwrap(),
                format!("{receiver_text}.requireValue({key_text})")
            );
            let [binding] = owned
                .borrow_results()
                .bindings()
                .iter()
                .filter(|row| row.initializer() == call)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual returned borrow binding")
            };
            assert_eq!(binding.binding().source_unit(), unit);
            assert_eq!(binding.marker_span().source_id(), source_id);
            if let Some(source) = binding.source_loan() {
                assert_eq!(source.call(), call);
                assert_eq!(source.argument(), receiver);
            }
            println!(
                "actual Map descriptor={map:?} call={:?} binding={binding:?}",
                typed.call(call)
            );
            println!(
                "actual receiver={receiver:?} source={receiver_text:?} type={:?} projection={:?}",
                typed.expression_type(receiver),
                typed.aggregate_projection(receiver)
            );
            println!(
                "actual key={key:?} source={key_text:?} type={:?} projection={:?}",
                typed.expression_type(key),
                typed.aggregate_projection(key)
            );
            let mut key_owner = None;
            for id in [receiver, key] {
                if let Some(projection) = typed.aggregate_projection(id) {
                    match projection.receiver() {
                        UnitAggregateProjectionReceiver::Expression(base) => {
                            let base_span = span_of(base);
                            let refs = names.references_at(unit, base_span);
                            println!(
                                "actual projection base={:?} refs={refs:?}",
                                sources.slice(base_span)
                            );
                            if key_text == "a.next" && id == key {
                                assert!(matches!(
                                    ast.expressions().get(base.expression()).unwrap().payload(),
                                    Expression::Name
                                ));
                                let [reference] = refs else {
                                    panic!("one actual independent key owner")
                                };
                                let UnitReferenceTarget::Symbol(root) = *reference.target() else {
                                    panic!("actual key owner symbol")
                                };
                                if nullable_owner {
                                    let declared =
                                        typed.symbol_type(root).expect("actual nullable local");
                                    let Some(lang_frontend::type_checking::UnitTypeKind::Nullable(
                                        inner,
                                    )) = typed.types().get(declared)
                                    else {
                                        panic!("actual declared nullable owner: {declared:?}");
                                    };
                                    assert!(typed.non_null_uses().iter().any(|fact| {
                                        fact.expression() == base
                                            && fact.symbol() == root
                                            && fact.declared_type() == declared
                                            && fact.narrowed_type() == *inner
                                    }));
                                    assert!(
                                        !crate::ssa::refine::RefineDropIndex::default()
                                            .direct_map_key_nonnullable_owner(
                                                typed, root, base, key, *inner
                                            )
                                    );
                                } else {
                                    assert!(owned.formed_owned_locals().contains(&root));
                                    let actual =
                                        typed.expression_type(base).expect("actual concrete owner");
                                    assert!(
                                        crate::ssa::refine::RefineDropIndex::default()
                                            .direct_map_key_nonnullable_owner(
                                                typed, root, base, key, actual
                                            )
                                    );
                                }
                                key_owner = Some((root, projection.field()));
                                if let UnitLoanTarget::Place(place) = binding.origin() {
                                    assert_ne!(place.root(), root, "key owner is NOT Map receiver");
                                }
                            }
                        }
                        UnitAggregateProjectionReceiver::This(declaration) => {
                            println!("actual implicit this nominal={declaration:?}")
                        }
                    }
                }
            }
            if key_text == "a.next" && !negative {
                let (owner, field) = key_owner.expect("actual typed independent key");
                let UnitLoanTarget::Place(place) = binding.origin() else {
                    panic!("actual Map root")
                };
                let map_owner = place.root();
                let rows = owned.loans();
                let check = |rows: &[_], roots| {
                    crate::ssa::refine::RefineDropIndex::default()
                        .direct_map_key_loan_rows(call, receiver, key, roots, rows)
                };
                let roots = (map_owner, owner, field);
                assert!(check(rows, roots));
                let key_row = rows
                    .iter()
                    .find(|row| row.call() == call && row.argument() == key)
                    .unwrap();
                let mut duplicate = rows.to_vec();
                duplicate.push(key_row.clone());
                assert!(!check(&duplicate, roots));
                let missing = rows
                    .iter()
                    .filter(|row| row.call() != call || row.argument() != key)
                    .cloned()
                    .collect::<Vec<_>>();
                assert!(!check(&missing, roots));
                assert!(!check(rows, (map_owner, map_owner, field)));
                assert!(!check(rows, (map_owner, owner, map_owner)));
                let drops = owned
                    .drops()
                    .iter()
                    .filter(|row| {
                        row.target()
                            == lang_frontend::ownership_checking::UnitDropTarget::Named(owner)
                    })
                    .collect::<Vec<_>>();
                let [drop] = drops.as_slice() else {
                    panic!("one actual key owner cleanup");
                };
                let at = lang_frontend::ownership_checking::UnitDropPoint::CallReturn(call);
                assert_eq!(
                    drop.point() == at,
                    !later,
                    "planner must not prematurely drop later-use key owner"
                );
            }
            // The alternate lexical key has its own actual binding, not the Map result.
            for row in owned
                .borrow_results()
                .bindings()
                .iter()
                .filter(|row| row.binding().source_unit() == unit)
            {
                let ends = owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .filter(|end| end.binding() == row.binding())
                    .collect::<Vec<_>>();
                println!("actual lexical binding={row:?} ends={ends:?}");
            }
            println!(
                "actual receiver/key call loans={:?} actual direct Ends={:?} actual drops={:?}",
                owned
                    .loans()
                    .iter()
                    .filter(|row| row.call() == call)
                    .collect::<Vec<_>>(),
                owned
                    .direct_call_loan_ends()
                    .iter()
                    .filter(|row| row.loan().call() == call)
                    .collect::<Vec<_>>(),
                owned
                    .drops()
                    .iter()
                    .filter(|row| row.value_origin().source_id() == source_id)
                    .collect::<Vec<_>>()
            );
            let actors = ast
                .items()
                .iter()
                .filter_map(|(_, node)| {
                    let Item::Function {
                        name: NameMarker::Present(name),
                        ..
                    } = node.payload()
                    else {
                        return None;
                    };
                    (name.source_id() == source_id).then_some((*name, node.span()))
                })
                .collect::<Vec<_>>();
            assert_eq!(actors.len(), 1);
            for (name, scope) in &actors {
                let [callable] = typed
                    .signatures()
                    .declarations()
                    .iter()
                    .flat_map(|d| {
                        d.callable()
                            .into_iter()
                            .chain(d.nominal().into_iter().flat_map(|n| n.members().iter()))
                    })
                    .filter(|row| row.name_span() == *name)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual callable signature for {name:?}")
                };
                println!(
                    "actual authored actor={:?} scope={scope:?} target={:?} receiver={:?} formals={:?}",
                    sources.slice(*name),
                    callable.target(),
                    callable.receiver(),
                    callable.parameters()
                );
            }
            let scopes = actors.iter().map(|(_, span)| *span).collect::<Vec<_>>();
            let lower = || {
                map_boundary::observe(source_id, call, key, || {
                    route_gate_trace::observe_partial(&scopes, || {
                        observe(|| owned_unit_process_program(&view, main_id.into()))
                    })
                })
            };
            // Explicit verifier invocation snapshots are available only with
            // the test-support feature. Both configurations lower the same
            // ordinary Unit once and independently verify the emitted SSA/LLVM.
            #[cfg(feature = "loan-observation-test-support")]
            let ((((lowered, routes), visited), events), verifier) =
                crate::ssa::unit_lower::observe_final_verifier(lower);
            #[cfg(not(feature = "loan-observation-test-support"))]
            let (((lowered, routes), visited), events) = lower();
            for event in &events {
                println!(
                    "actual Map gate {} source={:?} accepted={:?}",
                    event.stage,
                    sources.slice(span_of(event.expression)),
                    event.accepted
                );
            }
            println!("actual route visitation={visited} completed={routes:?}");
            #[cfg(feature = "loan-observation-test-support")]
            {
                println!("actual final verifier invocations={}", verifier.len());
                assert!(verifier.len() <= 1);
            }
            let independent = events
                .iter()
                .filter(|row| row.stage == "subset-independent-owned-string-key")
                .collect::<Vec<_>>();
            if nullable_owner && independent.is_empty() {
                // The exact source has a declared nullable key owner. Its actual
                // typed facts above exercise the same rejecting seal even if an
                // earlier nullable statement/refinement gate stops traversal.
                println!("nullable owner rejected before key admission: {events:?}");
            } else {
                let [gate] = independent.as_slice() else {
                    panic!("one actual key gate: {events:?}")
                };
                assert_eq!(gate.accepted, Some(key_text == "a.next" && !negative));
            }
            if !negative {
                assert!(
                    visited && lowered.is_ok(),
                    "actual approved ordinary route: {:?}",
                    lowered.as_ref().err()
                );
                #[cfg(feature = "loan-observation-test-support")]
                assert_eq!(verifier.len(), 1);
            }
            #[cfg(feature = "loan-observation-test-support")]
            for row in &verifier {
                println!("{row}");
            }
            match lowered {
                Err(error) => {
                    assert!(negative, "approved ordinary route refused: {error:?}");
                    // Only the documented unsupported adjacent shape is a valid
                    // refusal, never an invalid model or failed verifier.
                    assert_eq!(error.kind(), NativeObjectErrorKind::UnsupportedSource);
                    assert_eq!(
                        error.to_string(),
                        "native object UnsupportedSource: frontend lowering failed with UnsupportedNode"
                    );
                    assert!(error.diagnostic().is_none());
                    let refused = error.span().expect("source-qualified unsupported shape");
                    assert_eq!(refused.source_id(), source_id);
                    let expected_refusal = if nullable_owner {
                        "a == null"
                    } else {
                        "borrow val row = table.requireValue(a.next)"
                    };
                    assert_eq!(sources.slice(refused), Ok(expected_refusal));
                    #[cfg(feature = "loan-observation-test-support")]
                    assert!(
                        verifier.is_empty(),
                        "unsupported shape must not reach final verifier"
                    );
                    println!(
                        "actual refusal={error:?} origin={:?}; no verified emitted route",
                        sources.slice(refused)
                    );
                }
                Ok((program, plan)) => {
                    assert!(visited, "actual route observation");
                    #[cfg(feature = "loan-observation-test-support")]
                    assert_eq!(verifier.len(), 1, "successful actual final verifier");
                    verify_program(&program)
                        .unwrap_or_else(|error| panic!("actual SSA must verify: {error:?}"));
                    let entry = plan.function();
                    render_verified_program_with_entry_plan(&program, plan)
                        .unwrap_or_else(|error| panic!("actual LLVM must verify: {error:?}"));
                    println!("actual SSA and LLVM verified");
                    for (name, span) in actors {
                        let functions = program.modules.iter().flat_map(|m| &m.functions);
                        let [function] = functions
                            .filter(|f| f.origin == Origin::Source(span))
                            .collect::<Vec<_>>()[..]
                        else {
                            panic!("one source-qualified physical function {span:?}")
                        };
                        if sources.slice(name) == Ok("main") {
                            assert_eq!(function.id, entry);
                        }
                        let route_key = (function.name.clone(), span.start(), span.end());
                        let routes = routes
                            .iter()
                            .filter_map(|(&route, rows)| rows.contains(&route_key).then_some(route))
                            .collect::<Vec<_>>();
                        assert_eq!(routes.len(), 1, "missing or ambiguous route {route_key:?}");
                        if !negative {
                            assert_eq!(routes, ["refine"], "actual authored source route");
                            assert_eq!(sources.slice(name), Ok("main"));
                            let owner_source = source.find("Value(\"h\")").unwrap();
                            let owner_span = sources
                                .span(source_id, owner_source, owner_source + 10)
                                .unwrap();
                            let row_print = source.find("println(row.next)").unwrap();
                            let row_print_span =
                                sources.span(source_id, row_print, row_print + 17).unwrap();
                            let later_print = source.find("println(a.next)").map(|start| {
                                let print = sources.span(source_id, start, start + 15).unwrap();
                                let [field] = ast
                                    .expressions()
                                    .iter()
                                    .filter_map(|(id, node)| {
                                        (node.span().source_id() == source_id
                                            && print.start() <= node.span().start()
                                            && node.span().end() <= print.end()
                                            && sources.slice(node.span()) == Ok("a.next"))
                                        .then_some(UnitExpressionId::new(unit, id))
                                    })
                                    .collect::<Vec<_>>()[..]
                                else {
                                    panic!("one actual later independent field expression")
                                };
                                let projection = typed
                                    .aggregate_projection(field)
                                    .expect("actual later typed field projection");
                                let UnitAggregateProjectionReceiver::Expression(base) =
                                    projection.receiver()
                                else {
                                    panic!("actual later named owner")
                                };
                                let [reference] = names.references_at(unit, span_of(base)) else {
                                    panic!("one actual later owner reference")
                                };
                                let UnitReferenceTarget::Symbol(root) = *reference.target() else {
                                    panic!("actual later independent owner symbol")
                                };
                                assert_eq!(Some((root, projection.field())), key_owner);
                                assert_eq!(projection.expression(), field);
                                assert_eq!(projection.ty(), map.key_type());
                                assert_eq!(sources.slice(span_of(base)), Ok("a"));
                                (print, span_of(base), span_of(field))
                            });
                            strict_physical::verify(
                                function,
                                span_of(call),
                                span_of(receiver),
                                span_of(key),
                                owner_span,
                                row_print_span,
                                later_print,
                                key_text == "a.next",
                            );
                        }
                        println!(
                            "actual verified actor={:?} {span:?} routes={routes:?}",
                            sources.slice(name)
                        );
                        for block in &function.blocks {
                            println!(
                                "actual block {:?} parameters={:?}",
                                block.id, block.parameters
                            );
                            for id in &block.instructions {
                                let row = function.instruction(*id).unwrap();
                                println!(
                                    "actual {:?} origin={:?} results={:?}",
                                    row.operation, row.origin, row.results
                                );
                            }
                            println!("actual terminator={:?}", block.terminator);
                        }
                    }
                }
            }
        }
    }
}
