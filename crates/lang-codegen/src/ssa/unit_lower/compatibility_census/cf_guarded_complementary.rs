//! SPEC-1446 source-qualified prepared Refine proof for the existing guarded
//! three-user-source caller. No host emulation, native run, or forced route.
mod factory;
mod physical;
mod third_public;

use super::{SymbolKind, observe};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_basic_unit_ownership, analyze_unit_names},
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        OwnershipDeferredReason, UnitDropPoint, UnitDropTarget, UnitValueDeliveryKind,
        prepared_resource_refine_view,
    },
    parser::{Expression, Item, NameMarker, Statement},
    source::SourceMap,
    type_checking::{
        BuiltinType, ParameterMode, UnitCallTarget, UnitCallableTarget, UnitExpressionId,
        UnitItemId, UnitStatementId, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

const FIRST: &str = "fun sinkFirst(own item: Guard): Unit { println(\"take first\") }\n";
const SECOND: &str = "fun sinkSecond(own item: Guard): Unit { println(\"take second\") }\n";
const INNER: &str = "if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }";
const OUTER: &str =
    "if (enabled) { if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) } }";

fn original() -> String {
    let fixture = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/complementary_resource_project.rs"
    ));
    let mut caller = fixture
        .split_once("const MAIN_SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
        .to_owned();
    for (before, after) in [
        (
            "fun sink(own item: Guard): Unit { println(\"consume\") }\n",
            "",
        ),
        ("sink(first)", "sinkFirst(first)"),
        ("sink(second)", "sinkSecond(second)"),
        (
            "fun work(takeFirst: Boolean): Unit",
            "fun work(enabled: Boolean, takeFirst: Boolean): Unit",
        ),
        (INNER, OUTER),
        (
            "work(false)\n    work(true)",
            "work(false, false)\n    work(false, true)\n    work(true, false)\n    work(true, true)",
        ),
    ] {
        assert_eq!(caller.matches(before).count(), 1);
        caller = caller.replacen(before, after, 1);
    }
    assert_eq!([caller.len(), FIRST.len(), SECOND.len()], [451, 63, 65]);
    caller
}

#[test]
fn original_guarded_complementary_split_uses_exact_two_level_refine_and_cleanup() {
    assert_guarded_complementary("");
}

#[test]
fn guarded_explicit_false_arms_use_actual_scoped_refine_and_lexical_cleanup() {
    // Exact authored neighbors from the public Project regression, separately
    // authenticated through the same prepared source and physical route.
    let fixture = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/tests/project_cli/complementary_resource_project.rs"
    ));
    for variant in ["EMPTY_FALSE", "RESOURCE_FALSE"] {
        let marker = format!("const {variant}: &str = \"");
        let suffix = fixture
            .split_once(marker.as_str())
            .unwrap()
            .1
            .split_once("\";")
            .unwrap()
            .0
            .replace("\\\"", "\"");
        assert_guarded_complementary(&suffix);
    }
}

fn assert_guarded_complementary(false_suffix: &str) {
    let outer_text = format!("{OUTER}{false_suffix}");
    let original = original();
    assert_eq!(original.matches(OUTER).count(), 1);
    let caller = original.replacen(OUTER, &outer_text, 1);
    // Distinct real source identities; reverse registration as well. Neither
    // graph is a single-document test or a claim about CLI host intake.
    for reverse in [false, true] {
        let mut files = [
            ("Main.ko", caller.as_str()),
            ("SinkFirst.ko", FIRST),
            ("SinkSecond.ko", SECOND),
        ];
        if reverse {
            files.reverse();
        }
        let mut sources = SourceMap::new();
        let mut descriptors = Vec::new();
        for (path, source) in files {
            let id = sources.add_source(format!("src/{path}"), source).unwrap();
            descriptors.push(UnitSourceDescriptor::new("src", path, id));
        }
        let (names_env, types) = standard_environments();
        let snapshot = analyze_unit_names(sources, descriptors, names_env).unwrap();
        assert!(snapshot.names().diagnostics().is_empty());
        let names = snapshot.validated_names().unwrap();
        let sources = snapshot.sources();
        let inputs = snapshot.inputs();
        let index = names.names().index();
        let source_of = |path, source| {
            let [input] = inputs
                .iter()
                .filter(|input| {
                    input.root_identity() == Some("src")
                        && input.logical_path() == Some(path)
                        && sources.source_text(input.source_id()) == Ok(source)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact rooted input {path}");
            };
            input.parsed()
        };
        let work_file = source_of("Main.ko", caller.as_str());
        let first_file = source_of("SinkFirst.ko", FIRST);
        let second_file = source_of("SinkSecond.ko", SECOND);
        let declaration = |file: &lang_frontend::parser::ParsedFile, name| {
            let [row] = index
                .declarations()
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Function
                        && row.name_span().source_id() == file.source_id()
                        && file.roots().contains(&row.root())
                        && sources.slice(row.name_span()) == Ok(name)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual source declaration {name}");
            };
            row
        };
        let work = declaration(work_file, "work");
        let main = declaration(work_file, "main");
        let first = declaration(first_file, "sinkFirst");
        let second = declaration(second_file, "sinkSecond");
        let source_unit = work.source_unit();
        assert_eq!(main.source_unit(), source_unit);
        assert_ne!(first.source_unit(), second.source_unit());
        assert!(![first.source_unit(), second.source_unit()].contains(&source_unit));
        let ast = work_file.ast();
        let worker_span = ast.items().get(work.root()).unwrap().span();
        let exact = |text: &str| {
            let [id] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    let at = node.span();
                    (at.source_id() == worker_span.source_id()
                        && at.start() >= worker_span.start()
                        && at.end() <= worker_span.end()
                        && sources.slice(at) == Ok(text))
                    .then_some(id)
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual work expression {text}");
            };
            UnitExpressionId::new(source_unit, id)
        };
        let node = |expr: UnitExpressionId| ast.expressions().get(expr.expression()).unwrap();
        let span_of = |expr| node(expr).span();
        let reference = |expr| {
            let node = node(expr);
            assert!(matches!(node.payload(), Expression::Name));
            let [row] = names.names().references_at(source_unit, node.span()) else {
                panic!("one actual reference");
            };
            let UnitReferenceTarget::Symbol(symbol) = row.target() else {
                panic!("actual source symbol");
            };
            *symbol
        };
        let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
        assert!(raw.diagnostics().is_empty());
        complete_compilation_unit_types(sources, &inputs, names, &types, &raw).unwrap();
        let (typed, owned) = analyze_basic_unit_ownership(sources, &inputs, names, &types, raw)
            .unwrap()
            .into_result()
            .expect("actual partial raw owner product");
        assert!(owned.diagnostics().is_empty());
        let t = typed.types();
        let signature = t
            .signatures()
            .declaration(work.id())
            .unwrap()
            .callable()
            .unwrap();
        let boolean = t.types().builtin(BuiltinType::Boolean).unwrap();
        let [outer_formal, inner_formal] = signature.parameters() else {
            panic!("two actual selectors");
        };
        let selectors = [
            outer_formal.symbol().unwrap(),
            inner_formal.symbol().unwrap(),
        ];
        assert_ne!(selectors[0], selectors[1]);
        for (formal, spelling) in [(outer_formal, "enabled"), (inner_formal, "takeFirst")] {
            assert_eq!(
                (formal.mode(), formal.ty(), formal.name()),
                (ParameterMode::Borrow, boolean, Some(spelling))
            );
        }
        let [outer, inner] = [exact(&outer_text), exact(INNER)];
        let conditions = [exact("enabled"), exact("takeFirst")];
        assert_eq!(conditions.map(reference), selectors);
        for condition in conditions {
            assert_eq!(t.expression_type(condition), Some(boolean));
        }
        let calls = [exact("sinkFirst(first)"), exact("sinkSecond(second)")];
        let arguments = [exact("first"), exact("second")];
        let roots_by_move = arguments.map(reference);
        let formations = [
            exact("Guard(\"first\")"),
            exact("Guard(\"sentinel\")"),
            exact("Guard(\"second\")"),
        ];
        let labels = [
            exact("\"first\""),
            exact("\"sentinel\""),
            exact("\"second\""),
        ];
        let output = exact("println(\"join\")");
        let returned = exact("return");

        // Independently recover the actual source binding identities and
        // exact authored controls before consuming the sealed receipt.
        let local = &names.names().source_units()[source_unit.index()].resolution();
        let mut bindings = Vec::new();
        for (formation, spelling) in formations.into_iter().zip(["first", "sentinel", "second"]) {
            let [name] = ast
                .items()
                .iter()
                .filter_map(|(_, row)| match row.payload() {
                    Item::Variable {
                        name: NameMarker::Present(name),
                        initializer,
                        ..
                    } if *initializer == formation.expression() => Some(*name),
                    _ => None,
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual declared owner");
            };
            assert_eq!(sources.slice(name), Ok(spelling));
            let [symbol] = local
                .symbols()
                .iter()
                .filter(|row| row.span() == name)
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique actual declaration");
            };
            let symbol =
                lang_frontend::name_resolution::UnitSymbolId::new(source_unit, symbol.id());
            assert!(owned.formed_owned_locals().contains(&symbol));
            bindings.push((symbol, name));
        }
        let [first_root, sentinel, second_root]: [_; 3] = bindings
            .iter()
            .map(|(symbol, _)| *symbol)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!(roots_by_move, [first_root, second_root]);
        let resource = t.symbol_type(first_root).unwrap();
        assert_eq!(t.symbol_type(second_root), Some(resource));
        assert_eq!(t.symbol_type(sentinel), Some(resource));
        let Some(UnitTypeKind::Nominal {
            declaration: guard_type,
            arguments: generic,
        }) = t.types().get(resource)
        else {
            panic!("actual Guard nominal");
        };
        assert!(generic.is_empty());
        assert_eq!(
            index.declarations()[guard_type.index()].source_unit(),
            source_unit
        );

        let single = |mut stmt| {
            loop {
                match ast.statements().get(stmt).unwrap().payload() {
                    Statement::Expression { expression } => break *expression,
                    Statement::ControlBody { elements } | Statement::Block { elements } => {
                        let [child] = elements.as_slice() else {
                            panic!("single exact authored statement");
                        };
                        stmt = *child;
                    }
                    other => panic!("unexpected control body {other:?}"),
                }
            }
        };
        let Expression::If {
            condition,
            then_branch,
            else_branch: false_arm,
            ..
        } = node(outer).payload()
        else {
            panic!("actual outer guard");
        };
        assert_eq!(*condition, conditions[0].expression());
        assert_eq!(single(*then_branch), inner.expression());
        assert_eq!(false_arm.is_some(), !false_suffix.is_empty());
        let false_arm_id = false_arm.map(|id| UnitStatementId::new(source_unit, id));
        let false_local = false_arm.and_then(|id| {
            let Statement::ControlBody { elements } = ast.statements().get(id).unwrap().payload()
            else {
                panic!("actual outer false control body");
            };
            match elements.as_slice() {
                [] => {
                    assert_eq!(false_suffix, " else {}");
                    None
                }
                [declaration, output] => {
                    let Statement::LocalVariable { declaration } =
                        ast.statements().get(*declaration).unwrap().payload()
                    else {
                        panic!("actual lexical local");
                    };
                    let Item::Variable {
                        name: NameMarker::Present(marker),
                        initializer,
                        ..
                    } = ast.items().get(*declaration).unwrap().payload()
                    else {
                        panic!("actual authored binding");
                    };
                    assert_eq!(sources.slice(*marker), Ok("branch"));
                    let [symbol] = local
                        .symbols()
                        .iter()
                        .filter(|row| row.span() == *marker)
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one qualified local");
                    };
                    let root =
                        lang_frontend::name_resolution::UnitSymbolId::new(source_unit, symbol.id());
                    assert!(![first_root, sentinel, second_root].contains(&root));
                    assert!(owned.formed_owned_locals().contains(&root));
                    assert_eq!(t.symbol_type(root), Some(resource));
                    let formation = UnitExpressionId::new(source_unit, *initializer);
                    assert_eq!(formation, exact(r#"Guard("branch")"#));
                    let output = UnitExpressionId::new(source_unit, single(*output));
                    assert_eq!(output, exact(r#"println("disabled")"#));
                    let [drop] = owned
                        .drops()
                        .iter()
                        .filter(|row| row.target() == UnitDropTarget::Named(root))
                        .collect::<Vec<_>>()[..]
                    else {
                        panic!("one actual lexical retirement");
                    };
                    assert_eq!(
                        drop.point(),
                        UnitDropPoint::AfterStatement(false_arm_id.unwrap())
                    );
                    assert_eq!(drop.value_origin(), *marker);
                    assert!(!drop.is_conditional_temporary());
                    Some((root, formation, *marker, output))
                }
                _ => panic!("unexpected false-arm shape"),
            }
        });
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(other),
            ..
        } = node(inner).payload()
        else {
            panic!("actual inner complete split");
        };
        assert_eq!(*condition, conditions[1].expression());
        assert_eq!(
            [single(*then_branch), single(*other)],
            calls.map(UnitExpressionId::expression)
        );

        for ((call, arg), (target, root)) in calls
            .into_iter()
            .zip(arguments)
            .zip([(first, first_root), (second, second_root)])
        {
            let fact = t.call(call).expect("actual sink dispatch");
            assert_eq!(fact.target(), UnitCallTarget::Declaration(target.id()));
            assert!(fact.receiver().is_none());
            let [mapping] = fact.arguments() else {
                panic!("actual one transferred operand");
            };
            assert_eq!(
                (
                    mapping.argument_index(),
                    mapping.parameter_index(),
                    mapping.mode(),
                    mapping.parameter_type()
                ),
                (0, 0, ParameterMode::Value, resource)
            );
            let Expression::Call {
                arguments: actual, ..
            } = node(call).payload()
            else {
                panic!("actual sink syntax");
            };
            let [actual] = actual.as_slice() else {
                panic!("actual source operand");
            };
            assert_eq!(actual.value, arg.expression());
            let [delivery] = owned
                .value_deliveries()
                .iter()
                .filter(|row| row.call() == call && row.argument() == arg)
                .collect::<Vec<_>>()[..]
            else {
                panic!("actual owner Move");
            };
            assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
            assert!(
                delivery
                    .place()
                    .is_some_and(|place| place.is_root() && place.root() == root)
            );
            assert_eq!(owned.call_may_dispatch(call), Some(true));
        }
        assert!(t.call(output).is_some_and(|row| row.prints_line()));
        assert!(matches!(
            node(returned).payload(),
            Expression::Return { value: None, .. }
        ));
        assert_eq!(owned.deferred().len(), 2);
        for marker in [outer, inner] {
            assert_eq!(
                owned
                    .deferred()
                    .iter()
                    .filter(|row| row.expression() == marker
                        && row.reason() == OwnershipDeferredReason::ResourceLifetime)
                    .count(),
                1
            );
        }
        let view = prepared_resource_refine_view(sources, &inputs, names, &types, &typed, &owned)
            .unwrap()
            .expect("SPEC1437 exact guarded prepared authority");
        assert_eq!(view.callers().len(), 1);
        let (callable, proof) = view.callers().first_key_value().unwrap();
        assert_eq!(*callable, UnitItemId::new(source_unit, work.root()));
        let guard = proof
            .guarded_complementary()
            .expect("actual sealed guarded subtype");
        let column = proof
            .additional_column()
            .expect("actual secondary complementary owner");
        assert_eq!(guard.outer(), outer);
        assert_eq!(proof.control(), inner);
        assert_eq!(guard.conditions(), conditions);
        assert_eq!(guard.selectors(), selectors);
        assert_eq!(guard.formations(), formations);
        assert_eq!(guard.roots(), [first_root, sentinel, second_root]);
        assert_eq!(
            guard.origins(),
            [bindings[0].1, bindings[1].1, bindings[2].1]
        );
        assert_eq!(guard.output(), output);
        assert_eq!(guard.false_arm(), false_arm_id);
        assert_eq!(guard.false_local(), false_local);
        assert_eq!(
            (
                proof.root(),
                proof.call(),
                proof.callee(),
                proof.absent_arm()
            ),
            (
                first_root,
                calls[0],
                UnitCallableTarget::Declaration(first.id()),
                0
            )
        );
        assert_eq!(
            (column.root(), column.call(), column.callee()),
            (
                second_root,
                calls[1],
                UnitCallableTarget::Declaration(second.id())
            )
        );
        assert!(column.consumes_on_opposite_arm());
        assert_eq!(proof.returned(), returned);
        assert_eq!(proof.resource(), resource);
        assert_eq!(column.resource(), resource);
        let ordinary = proof
            .ordinary()
            .expect("actual lone named sentinel cleanup");
        assert_eq!(
            (ordinary.target(), ordinary.point()),
            (
                UnitDropTarget::Named(sentinel),
                UnitDropPoint::ControlTransfer(returned)
            )
        );
        let (lowered, completed) = observe(|| {
            crate::ssa::unit_lower::lower_prepared_resource_unit(&view, main.id(), false, None)
        });
        let (program, entry, formatter) = lowered.expect("ordinary prepared guarded SSA");
        assert!(formatter.is_none());
        crate::ssa::verify::verify_program(&program).unwrap();
        crate::llvm::render_verified_program(&program).unwrap();
        assert_eq!(
            program
                .module(entry.module())
                .unwrap()
                .function(entry)
                .unwrap()
                .origin,
            crate::ssa::model::Origin::Source(ast.items().get(main.root()).unwrap().span())
        );
        let sibling_span = |file: &lang_frontend::parser::ParsedFile, text| {
            let [span] = file
                .ast()
                .expressions()
                .iter()
                .filter_map(|(_, node)| {
                    (sources.slice(node.span()) == Ok(text)).then_some(node.span())
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one exact authored sibling output {text}");
            };
            span
        };
        physical::verify(
            &program,
            &completed,
            physical::Source {
                worker: worker_span,
                sinks: [
                    first_file.ast().items().get(first.root()).unwrap().span(),
                    second_file.ast().items().get(second.root()).unwrap().span(),
                ],
                sink_outputs: [
                    sibling_span(first_file, "println(\"take first\")"),
                    sibling_span(second_file, "println(\"take second\")"),
                ],
                sink_literals: [
                    sibling_span(first_file, "\"take first\""),
                    sibling_span(second_file, "\"take second\""),
                ],
                controls: [outer, inner].map(span_of),
                conditions: conditions.map(span_of),
                formations: formations.map(span_of),
                labels: labels.map(span_of),
                calls: calls.map(span_of),
                output: span_of(output),
                join_literal: span_of(exact("\"join\"")),
                returned: span_of(returned),
                sentinel: ordinary.value_origin(),
                false_local: false_local.map(|(_, formation, marker, output)| {
                    physical::FalseLocal {
                        formation: span_of(formation),
                        label: span_of(exact(r#""branch""#)),
                        marker,
                        output: span_of(output),
                        output_literal: span_of(exact(r#""disabled""#)),
                    }
                }),
            },
        );
        // Prepared authority must not retroactively enable ordinary validation.
        let markers = owned.deferred().to_vec();
        let rejected = owned
            .validate()
            .expect_err("raw guarded ownership is not ordinary authority");
        assert_eq!(rejected.deferred(), markers);
        println!(
            "guarded pair false_suffix={false_suffix:?} reversed registration={reverse}; real prepared SSA/LLVM only"
        );
    }
}
