//! Exact V1-1498 ordinary Shared member on MutableList index and helper control.
//! Actual normal frontend, first gate and eventual verified SSA/LLVM only.
use super::{
    canonical_std_graph::{fingerprint, register_standard},
    observe,
};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::owned_unit_process_program,
    ssa::{
        model::Origin,
        refine::{indexed_member_trace, route_gate_trace},
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        ElementIndexIdentity, UnitReceiverOwnershipKind, UnitReceiverOwnershipTarget,
        owned_compilation_unit_view,
    },
    parser::{Item, NameMarker},
    source::SourceMap,
    type_checking::{
        ParameterMode, SequentialContainerKind, UnitCallReceiverOrigin, UnitCallTarget,
        UnitExpressionId, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

mod adjacent;
mod helper_forward;
mod peer_member;
mod strict_physical;

struct Case {
    label: &'static str,
    raw: &'static str,
    bytes: usize,
    sha: [&'static str; 2],
    fnv: [u64; 2],
}
const CASES: [Case; 3] = [
    Case {
        label: "read-only",
        raw: include_str!("v1_indexed_method_1498/read-only.ko.in"),
        bytes: 176,
        sha: [
            "6765b11eda3178d99e45b7994fb17775cf828dc4869ac9abe53d918a7d501f79",
            "e52e481c9ef4537c18e6b162115ad2b9221011508023b6f199d9c0ff49c6e1a6",
        ],
        fnv: [0x04dd4d71187fd2e5, 0x252d0eb34734baae],
    },
    Case {
        label: "read-method",
        raw: include_str!("v1_indexed_method_1498/read-method.ko.in"),
        bytes: 162,
        sha: [
            "8566868fcfe300b3e8184a375a81f2e9a94dd7eb9f24af929885f81ca818857b",
            "54e63964abcf0ddfac97525286aab087b225637c1b7cabbdfc7dc89140e0e3bb",
        ],
        fnv: [0xdb7aa6c1433561c7, 0xbc7e04115ea6b438],
    },
    Case {
        label: "read-helper",
        raw: include_str!("v1_indexed_method_1498/read-helper.ko.in"),
        bytes: 203,
        sha: [
            "a9601f08136932e112b6d1d7b698e3138861117f13e52274a684836be259d34f",
            "25363163a5bc1bda1d49b5cf306c4fd2df5f843258e166fdcf0eacfa429f32bf",
        ],
        fnv: [0x20ecfec013789b76, 0x1d85c539a7982f17],
    },
];

#[test]
fn v1_1498_indexed_shared_member_strict_originals() {
    observe_cases(true);
}

fn observe_cases(strict: bool) {
    for case in &CASES {
        let project = format!("package app\n{}", case.raw);
        for (layout, (root, path, text)) in [
            ("single", "main.ko", case.raw),
            ("src", "app/Main.ko", project.as_str()),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(text.len(), case.bytes + layout * 12);
            assert_eq!(fingerprint(text), case.fnv[layout]);
            println!(
                "V1-1498 {} {root} {path} SHA256={} text={text:?}",
                case.label, case.sha[layout]
            );
            let mut sources = SourceMap::new();
            let source = sources.add_source(path, text).unwrap();
            let mut descriptors = vec![UnitSourceDescriptor::new(root, path, source)];
            let (mut names, mut env) = standard_environments();
            register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
            let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
            let names = snapshot.validated_names().expect("actual legal names");
            let sources = snapshot.sources();
            assert_eq!(sources.source_text(source), Ok(text));
            let inputs = snapshot.inputs();
            let [input] = inputs
                .iter()
                .filter(|r| r.source_id() == source)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored source")
            };
            assert_eq!(input.root_identity(), Some(root));
            assert_eq!(input.logical_path(), Some(path));
            let ast = input.parsed().ast();
            let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
            assert!(raw.diagnostics().is_empty(), "{:?}", raw.diagnostics());
            complete_compilation_unit_types(sources, &inputs, names, &env, &raw).unwrap();
            let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &env, raw)
                .unwrap()
                .into_result()
                .expect("actual ordinary ownership");
            println!(
                "actual ownership diagnostics={:?} deferred={:?}",
                owned.diagnostics(),
                owned.deferred()
            );
            if !owned.diagnostics().is_empty() || !owned.deferred().is_empty() {
                assert!(!strict, "original FE must validate");
                println!("actual FE refusal; no route asserted");
                continue;
            }
            let owned = owned.validate().expect("actual ordinary ownership");
            let view =
                owned_compilation_unit_view(sources, &inputs, names, &env, &typed, &owned).unwrap();
            let typed = view.types();
            let owned = view.ownership();
            let names = names.names();
            let [main] = names
                .index()
                .declarations()
                .iter()
                .filter(|r| {
                    r.name() == "main"
                        && r.kind() == SymbolKind::Function
                        && r.name_span().source_id() == source
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual main")
            };
            let unit = main.source_unit();
            assert_eq!(
                names.index().source_units()[unit.index()].source_id(),
                source
            );
            let main_span = ast.items().get(main.root()).unwrap().span();
            assert_eq!(main_span.source_id(), source);
            let exact = |value: &str| {
                let [id] = ast
                    .expressions()
                    .iter()
                    .filter_map(|(id, node)| {
                        (node.span().source_id() == source
                            && sources.slice(node.span()) == Ok(value))
                        .then_some(id)
                    })
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one original expression {value}")
                };
                UnitExpressionId::new(unit, id)
            };
            let span = |id: UnitExpressionId| {
                assert_eq!(id.source_unit(), unit);
                let at = ast.expressions().get(id.expression()).unwrap().span();
                assert_eq!(at.source_id(), source);
                at
            };
            let index = exact("peers[0]");
            let ctor = exact("mutableListOf(Peer(7))");
            let element = typed.element_place(index).expect("actual typed element");
            assert_eq!(element.expression(), index);
            assert_eq!(element.container(), SequentialContainerKind::MutableList);
            assert_eq!(sources.slice(span(element.receiver())), Ok("peers"));
            assert_eq!(sources.slice(span(element.index())), Ok("0"));
            let construction = typed
                .container_construction(ctor)
                .expect("actual typed MutableList formation");
            assert_eq!(construction.expression(), ctor);
            assert_eq!(
                construction.container(),
                SequentialContainerKind::MutableList
            );
            assert_eq!(
                typed.expression_type(element.receiver()),
                Some(construction.container_type())
            );
            let [root_ref] = names.references_at(unit, span(element.receiver())) else {
                panic!("one exact local receiver root")
            };
            let UnitReferenceTarget::Symbol(root) = root_ref.target() else {
                panic!("local receiver symbol")
            };
            assert_eq!(root.source_unit(), unit);
            let resolution = names
                .source_units()
                .iter()
                .find(|row| row.source_unit() == unit)
                .unwrap()
                .resolution();
            let symbol = |id: lang_frontend::name_resolution::UnitSymbolId| {
                assert_eq!(id.source_unit(), unit);
                let [row] = resolution
                    .symbols()
                    .iter()
                    .filter(|row| row.id() == id.symbol() && !row.is_synthetic())
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual source symbol")
                };
                row
            };
            assert_eq!(sources.slice(symbol(*root).span()), Ok("peers"));
            let member = if case.label == "read-helper" {
                exact("p.number()")
            } else {
                exact("peers[0].number()")
            };
            let call = typed.call(member).expect("actual selected member");
            let UnitCallTarget::Symbol(method) = call.target() else {
                panic!("source member target")
            };
            let method_symbol = symbol(method);
            assert_eq!(sources.slice(method_symbol.span()), Ok("number"));
            let [method_span] = ast
                .items()
                .iter()
                .filter_map(|(_, item)| match item.payload() {
                    Item::Function {
                        name: NameMarker::Present(marker),
                        ..
                    } if *marker == method_symbol.span() => Some(item.span()),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored method")
            };
            assert_eq!(method_span.source_id(), source);
            let receiver = call.receiver().expect("actual hidden receiver");
            assert_eq!(receiver.mode(), ParameterMode::Borrow);
            assert!(call.arguments().is_empty());
            let UnitCallReceiverOrigin::Expression(operand) = receiver.origin() else {
                panic!("actual member operand")
            };
            assert_eq!(receiver.ty(), element.element_type());
            let UnitTypeKind::Nominal {
                declaration,
                arguments,
            } = typed.types().get(receiver.ty()).expect("Peer nominal")
            else {
                panic!("Peer type")
            };
            assert!(arguments.is_empty());
            let row = &names.index().declarations()[declaration.index()];
            assert_eq!(row.source_unit(), unit);
            assert_eq!(sources.slice(row.name_span()), Ok("Peer"));
            let fact = owned
                .receiver_fact(member)
                .expect("actual member receiver ownership");
            assert_eq!(fact.call(), member);
            assert_eq!(fact.source(), receiver.origin());
            assert_eq!(fact.receiver_type(), receiver.ty());
            assert_eq!(fact.kind(), UnitReceiverOwnershipKind::SharedLoan);
            assert!(!fact.is_receiver_reservation());
            assert!(fact.activation_point().is_none());
            let mut helper_span = None;
            if case.label != "read-helper" {
                assert_eq!(operand, index);
                let UnitReceiverOwnershipTarget::Place(place) = fact.target() else {
                    panic!("original actual indexed place")
                };
                assert_eq!(place.root(), *root);
                let (fields, indices) = place
                    .as_terminal_element_path()
                    .expect("actual terminal index path");
                assert!(fields.is_empty());
                assert_eq!(indices, [ElementIndexIdentity::Known(0)]);
            } else {
                assert_eq!(sources.slice(span(operand)), Ok("p"));
                let helper = exact("numberOf(peers[0])");
                let descriptor = typed.call(helper).expect("actual helper descriptor");
                let UnitCallTarget::Declaration(declaration) = descriptor.target() else {
                    panic!("actual ordinary helper declaration")
                };
                let declared = &names.index().declarations()[declaration.index()];
                assert_eq!(declared.id(), declaration);
                assert_eq!(declared.source_unit(), unit);
                assert_eq!(declared.kind(), SymbolKind::Function);
                assert_eq!(sources.slice(declared.name_span()), Ok("numberOf"));
                let scope = ast.items().get(declared.root()).unwrap().span();
                assert_eq!(scope.source_id(), source);
                assert!(scope.start() <= span(member).start() && span(member).end() <= scope.end());
                helper_span = Some(scope);
                let [reference] = names.references_at(unit, span(operand)) else {
                    panic!("one actual helper formal reference")
                };
                let UnitReferenceTarget::Symbol(formal) = reference.target() else {
                    panic!("actual imported helper formal")
                };
                assert_eq!(sources.slice(symbol(*formal).span()), Ok("p"));
                assert_eq!(typed.symbol_type(*formal), Some(receiver.ty()));
                assert_eq!(
                    owned.binding_kind(*formal),
                    Some(lang_frontend::ownership_checking::OwnershipBindingKind::Shared)
                );
                assert!(
                    matches!(fact.target(), UnitReceiverOwnershipTarget::Place(place) if place.is_root() && place.root() == *formal)
                );
                assert_eq!(fact.begin_span(), span(operand));
                assert_eq!(fact.end_span(), span(member));
                assert_eq!(owned.call_may_dispatch(member), Some(true));
                let [end] = owned
                    .receiver_call_return_ends()
                    .iter()
                    .filter(|end| end.receiver().call() == member)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("one actual receiver CallReturn End receipt")
                };
                assert_eq!(end.receiver(), fact);
                assert_eq!(
                    end.point(),
                    lang_frontend::ownership_checking::UnitDropPoint::CallReturn(member)
                );
                let [argument] = descriptor.arguments() else {
                    panic!("one actual outer indexed helper argument")
                };
                assert_eq!(argument.argument_index(), 0);
                assert_eq!(argument.parameter_index(), 0);
                assert_eq!(argument.mode(), ParameterMode::Borrow);
                assert_eq!(argument.parameter_type(), receiver.ty());
                println!(
                    "helper typed mapping={:?} actual loans={:?}",
                    descriptor.arguments(),
                    owned
                        .loans()
                        .iter()
                        .filter(|loan| loan.call() == helper)
                        .collect::<Vec<_>>()
                );
            }
            println!(
                "actual root={root:?} construction={construction:?} element={element:?} member={member:?} target={method:?} receiver={fact:?} owner binding={:?} call_may_dispatch={:?}",
                owned.binding_kind(*root),
                owned.call_may_dispatch(member)
            );
            println!(
                "actual receiver ends={:?}",
                owned
                    .receiver_call_return_ends()
                    .iter()
                    .filter(|end| end.receiver().call() == member)
                    .collect::<Vec<_>>()
            );
            println!(
                "actual drops={:?}",
                owned
                    .drops()
                    .iter()
                    .filter(|drop| drop.value_origin().source_id() == source)
                    .collect::<Vec<_>>()
            );

            let scopes = [main_span, method_span]
                .into_iter()
                .chain(helper_span)
                .collect::<Vec<_>>();
            let (((lowered, routes), visited), events) =
                indexed_member_trace::observe((member, span(member)), || {
                    route_gate_trace::observe_partial(&scopes, || {
                        observe(|| owned_unit_process_program(&view, main.id().into()))
                    })
                });
            println!(
                "actual checkpoints={events:?}; first-route visited={visited}; completed={routes:?}"
            );
            match lowered {
                Err(error) => {
                    assert!(!strict, "original lowering must succeed: {error:?}");
                    println!("actual lowering refusal={error:?}; no emitted route asserted")
                }
                Ok((mut program, plan)) => {
                    if let Err(error) = verify_program(&program) {
                        assert!(!strict, "original SSA must verify: {error:?}");
                        println!("actual SSA refusal={error:?}");
                        continue;
                    }
                    if let Err(error) = render_verified_program_with_entry_plan(&program, plan) {
                        assert!(!strict, "original LLVM must render: {error:?}");
                        println!("actual LLVM refusal={error:?}");
                        continue;
                    }
                    let entry = program
                        .module(plan.function().module())
                        .unwrap()
                        .function(plan.function())
                        .unwrap();
                    assert_eq!(entry.origin, Origin::Source(main_span));
                    if strict {
                        assert!(visited);
                        let key = (entry.name.clone(), main_span.start(), main_span.end());
                        let actual = routes
                            .iter()
                            .filter_map(|(&name, rows)| rows.contains(&key).then_some(name))
                            .collect::<Vec<_>>();
                        assert_eq!(
                            actual,
                            ["refine"],
                            "original caller must retain actual Refine"
                        );
                    }
                    if strict && case.label != "read-helper" {
                        assert!(
                            events.iter().any(|(_, _, stage)| *stage
                                == "indexed-mutable-member-exact-drop-passed")
                        );
                        assert!(
                            events
                                .iter()
                                .any(|(_, _, stage)| *stage == "indexed-owner-subset-passed")
                        );
                        strict_physical::assert_indexed_shared_member(
                            &program,
                            entry,
                            strict_physical::Sites {
                                creation: span(ctor),
                                element: span(index),
                                index_at: span(element.index()),
                                call_at: span(member),
                                method_at: method_span,
                                root_at: symbol(*root).span(),
                            },
                        );
                    }

                    if strict {
                        let field_read = exact("this.id");
                        let field_at = span(field_read);
                        let projection = typed
                            .aggregate_projection(field_read)
                            .expect("actual member projection");
                        assert_eq!(projection.expression(), field_read);
                        assert_eq!(
                            projection.ty(),
                            typed
                                .types()
                                .builtin(lang_frontend::type_checking::BuiltinType::Int)
                                .unwrap()
                        );
                        assert_eq!(
                            projection.kind(),
                            lang_frontend::type_checking::UnitAggregateProjectionKind::Field
                        );
                        assert_eq!(sources.slice(symbol(projection.field()).span()), Ok("id"));
                        let method_key =
                            peer_member::assert_exact_member(&mut program, method_span, field_at);
                        let matching = routes
                            .iter()
                            .filter_map(|(&route, rows)| {
                                rows.contains(&method_key).then_some(route)
                            })
                            .collect::<Vec<_>>();
                        assert_eq!(matching, ["refine"], "actual ordinary member must migrate");
                        if let Some(helper_at) = helper_span {
                            let helper_key = helper_forward::assert_exact_helper(
                                &mut program,
                                helper_at,
                                method_span,
                                span(member),
                            );
                            let matching = routes
                                .iter()
                                .filter_map(|(&route, rows)| {
                                    rows.contains(&helper_key).then_some(route)
                                })
                                .collect::<Vec<_>>();
                            assert_eq!(
                                matching,
                                ["refine"],
                                "exact ordinary imported Shared helper must migrate"
                            );
                        }
                    }
                    for function in program
                        .modules
                        .iter()
                        .flat_map(|m| &m.functions)
                        .filter(|f| f.origin.span().source_id() == source)
                    {
                        let origin = function.origin.span();
                        let key = (function.name.clone(), origin.start(), origin.end());
                        let matching = routes
                            .iter()
                            .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                            .collect::<Vec<_>>();
                        assert!(matching.len() <= 1, "ambiguous real route {key:?}");
                        println!(
                            "actual verified actor={:?} source={origin:?} name={} route={matching:?}",
                            function.id, function.name
                        );
                    }
                    println!("actual verified SSA and LLVM; native not executed");
                }
            }
        }
    }
}
