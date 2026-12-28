//! Actual existing Project intake for the guarded CF-01 source probe.
//! Require actual sealed guarded preparation, no alternate entry or object emission.
//! The ab95cd21 pre-fix refusal remains historical measured evidence.
use std::fs;

use crate::{
    project_build::{ProjectResourceSources, prepare_project_unit},
    project_command::TemporaryDirectory,
    unit_build::ResourceIntake,
};
use lang_frontend::{
    analysis::analyze_final_basic_unit_ownership,
    name_resolution::{SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        OwnershipDeferredReason, UnitDropPoint, UnitDropTarget, UnitValueDeliveryKind,
        prepared_resource_refine_view,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        BuiltinType, ParameterMode, UnitCallTarget, UnitCallableTarget, UnitExpressionId,
        UnitItemId, check_compilation_unit_types, complete_compilation_unit_types,
    },
};

const FIRST: &str = "fun sinkFirst(own item: Guard): Unit { println(\"take first\") }\n";
const SECOND: &str = "fun sinkSecond(own item: Guard): Unit { println(\"take second\") }\n";
const INNER: &str = "if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) }";
const OUTER: &str =
    "if (enabled) { if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) } }";

fn guarded_caller() -> String {
    // Extract the exact old three-source case, reproducing only the same
    // transformations already used by guarded_split_sink_caller().
    let fixture = include_str!("../../../tests/project_cli/complementary_resource_project.rs");
    let raw = fixture
        .split_once("const MAIN_SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let mut caller = raw.to_owned();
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
    // Freeze the exact source shared with the independent raw FE trace, not
    // a hypothetical source with a different cleanup or additional action.
    assert_eq!(
        caller,
        concat!(
            "class Guard(val label: String) { deinit() { println(this.label) } }\n",
            "fun work(enabled: Boolean, takeFirst: Boolean): Unit {\n",
            "    val first = Guard(\"first\")\n",
            "    val sentinel = Guard(\"sentinel\")\n",
            "    val second = Guard(\"second\")\n",
            "    if (enabled) { if (takeFirst) { sinkFirst(first) } else { sinkSecond(second) } }\n",
            "    println(\"join\")\n",
            "    return\n",
            "}\n",
            "fun main(): Unit {\n",
            "    work(false, false)\n",
            "    work(false, true)\n",
            "    work(true, false)\n",
            "    work(true, true)\n",
            "}\n",
        )
    );
    assert_eq!([caller.len(), FIRST.len(), SECOND.len()], [451, 63, 65]);
    caller
}

#[test]
fn guarded_split_siblings_report_actual_host_ownership_and_prepared_gate() {
    let caller = guarded_caller();
    let directory = TemporaryDirectory::create().unwrap();
    let root = directory.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/Main.ko"), &caller).unwrap();
    fs::write(root.join("src/SinkFirst.ko"), FIRST).unwrap();
    fs::write(root.join("src/SinkSecond.ko"), SECOND).unwrap();
    let manifest = root.join("project.toml");
    fs::write(&manifest, "schema = \"koven.project\"\nversion = 1\n[project]\nlanguage-version = \"1\"\nname = \"cf-guarded-split\"\nsource-roots = [\"src\"]\n").unwrap();
    let prepared = prepare_project_unit(&manifest, &[], false).expect("actual production Project");
    let snapshot = &prepared.snapshot;
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let index = names.names().index();
    assert_eq!(prepared.root_sources.len(), 3);
    let source_of = |path: &str, text: &str| {
        let [source] = prepared
            .root_sources
            .iter()
            .copied()
            .filter(|id| {
                sources.source_name(*id) == Ok(path) && sources.source_text(*id) == Ok(text)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact actual production source {path}");
        };
        let [input] = inputs
            .iter()
            .filter(|row| row.source_id() == source)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual source-unit input for {source:?}");
        };
        assert_eq!(input.parsed().source_id(), source);
        assert_eq!(input.root_identity(), Some("src"));
        assert_eq!(input.logical_path(), path.strip_prefix("src/"));
        source
    };
    let [body, first_file, second_file] = [
        source_of("src/Main.ko", &caller),
        source_of("src/SinkFirst.ko", FIRST),
        source_of("src/SinkSecond.ko", SECOND),
    ];
    assert!(body != first_file && body != second_file && first_file != second_file);
    let project = prepared.resource_sources.as_ref().unwrap();
    let triple = project
        .complementary_user_triple
        .expect("actual host source-triple capability");
    assert!(
        [body, first_file, second_file]
            .into_iter()
            .all(|id| triple.contains(&id))
    );
    assert!(project.users.is_empty() && project.standard.is_empty());
    assert!(project.user_pair.is_none() && project.builtin_result.is_none());
    assert!(project.production_loop_roots.is_none());
    println!(
        "guarded-cf-host actual triple body={body:?} first={first_file:?} second={second_file:?}"
    );

    // One actual final raw ownership analysis, identical to the existing
    // private Project receipt test. Do not invoke frontend or lowering again.
    let raw = check_compilation_unit_types(sources, &inputs, names, &prepared.types).unwrap();
    let receipt = complete_compilation_unit_types(sources, &inputs, names, &prepared.types, &raw)
        .unwrap()
        .to_owned_receipt();
    let (outcome, _) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &prepared.types, raw, &receipt)
            .unwrap();
    let (typed, owned) = outcome.into_result().unwrap();
    println!(
        "guarded-cf-host actual diagnostics={:?} deferred={:?}",
        owned.diagnostics(),
        owned.deferred()
    );
    assert!(
        owned.diagnostics().is_empty(),
        "legal original guarded source must have no frontend diagnostic"
    );
    let types = typed.types();
    let caller_file = inputs
        .iter()
        .find(|row| row.source_id() == body)
        .unwrap()
        .parsed();
    let unit = index
        .source_units()
        .iter()
        .find(|row| row.source_id() == body)
        .unwrap()
        .id();
    let local = names
        .names()
        .source_units()
        .iter()
        .find(|row| row.source_unit() == unit)
        .unwrap();
    let [work] = index
        .declarations()
        .iter()
        .filter(|row| {
            row.source_unit() == unit && row.kind() == SymbolKind::Function && row.name() == "work"
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual authored work declaration");
    };
    let work_span = caller_file.ast().items().get(work.root()).unwrap().span();
    let signature = types
        .signatures()
        .declaration(work.id())
        .unwrap()
        .callable()
        .unwrap();
    let boolean = types.types().builtin(BuiltinType::Boolean).unwrap();
    let [enabled, take_first] = signature.parameters() else {
        panic!("two actual Boolean formals")
    };
    for (parameter, expected) in [(enabled, "enabled"), (take_first, "takeFirst")] {
        assert_eq!(parameter.name(), Some(expected));
        assert_eq!(parameter.mode(), ParameterMode::Borrow);
        assert_eq!(parameter.ty(), boolean);
        assert_eq!(parameter.symbol().unwrap().source_unit(), unit);
    }
    let exact = |spelling: &str| {
        let [(id, node)] = caller_file
            .ast()
            .expressions()
            .iter()
            .filter(|(_, node)| {
                let span = node.span();
                span.source_id() == body
                    && span.start() >= work_span.start()
                    && span.end() <= work_span.end()
                    && sources.slice(span) == Ok(spelling)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact authored work expression {spelling}")
        };
        (UnitExpressionId::new(unit, id), node)
    };
    let (outer, outer_node) = exact(OUTER);
    let (inner, inner_node) = exact(INNER);
    let (enabled_use, enabled_node) = exact("enabled");
    let (take_use, take_node) = exact("takeFirst");
    for (id, node, formal) in [
        (enabled_use, enabled_node, enabled),
        (take_use, take_node, take_first),
    ] {
        assert_eq!(types.expression_type(id), Some(boolean));
        assert!(
            matches!(names.names().references_at(unit, node.span()), [reference]
            if reference.target() == &UnitReferenceTarget::Symbol(formal.symbol().unwrap()))
        );
    }
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = outer_node.payload()
    else {
        panic!("actual outer if with disabled implicit arm")
    };
    assert_eq!(*condition, enabled_use.expression());
    let arm_expression = |arm| {
        let Statement::ControlBody { elements } =
            caller_file.ast().statements().get(arm).unwrap().payload()
        else {
            panic!("actual control body")
        };
        let [statement] = elements.as_slice() else {
            panic!("one actual expression")
        };
        let Statement::Expression { expression } = caller_file
            .ast()
            .statements()
            .get(*statement)
            .unwrap()
            .payload()
        else {
            panic!("actual expression statement")
        };
        UnitExpressionId::new(unit, *expression)
    };
    assert_eq!(arm_expression(*then_branch), inner);
    let Expression::If {
        condition,
        then_branch,
        else_branch: Some(otherwise),
        ..
    } = inner_node.payload()
    else {
        panic!("actual selected inner arms")
    };
    assert_eq!(*condition, take_use.expression());
    let (first_call, _) = exact("sinkFirst(first)");
    let (second_call, _) = exact("sinkSecond(second)");
    assert_eq!(arm_expression(*then_branch), first_call);
    assert_eq!(arm_expression(*otherwise), second_call);
    let (returned, returned_node) = exact("return");
    assert!(matches!(
        returned_node.payload(),
        Expression::Return { value: None, .. }
    ));
    println!(
        "guarded-cf-host actual controls outer={outer:?} enabled={enabled_use:?} inner={inner:?} takeFirst={take_use:?} true={first_call:?} false={second_call:?} lexical-return={returned:?}"
    );

    let symbol = |name| {
        let [row] = local
            .resolution()
            .symbols()
            .iter()
            .filter(|row| {
                row.kind() == SymbolKind::Variable && !row.is_synthetic() && row.name() == name
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual resource binding {name}")
        };
        assert_eq!(row.span().source_id(), body);
        UnitSymbolId::new(unit, row.id())
    };
    let [first, sentinel, second] = ["first", "sentinel", "second"].map(symbol);
    let resource = types.symbol_type(first).unwrap();
    assert_eq!(types.is_resource_type(resource), Some(true));
    assert_eq!(types.symbol_type(sentinel), Some(resource));
    assert_eq!(types.symbol_type(second), Some(resource));
    let formed = owned.formed_owned_locals();
    println!(
        "guarded-cf-host actual owners first={first:?} sentinel={sentinel:?} second={second:?} formed={formed:?}"
    );
    let roots = [first, sentinel, second];
    assert_eq!(
        formed
            .iter()
            .copied()
            .filter(|root| roots.contains(root))
            .collect::<Vec<_>>(),
        roots
    );
    let ast = caller_file.ast();
    let Item::Function {
        form:
            FunctionForm::Explicit {
                body: FunctionBody::Block(block),
                ..
            },
        ..
    } = ast.items().get(work.root()).unwrap().payload()
    else {
        panic!("actual work function body")
    };
    let Statement::Block { elements } = ast.statements().get(*block).unwrap().payload() else {
        panic!("actual work block")
    };
    let [local_a, local_b, local_c, _, _, _] = elements.as_slice() else {
        panic!("exact guarded work statements")
    };
    let mut formation_ids = Vec::new();
    let mut origins = Vec::new();
    for (statement, root) in [*local_a, *local_b, *local_c].into_iter().zip(roots) {
        let Statement::LocalVariable { declaration } =
            ast.statements().get(statement).unwrap().payload()
        else {
            panic!("actual local")
        };
        let Item::Variable {
            name: NameMarker::Present(origin),
            kind: VariableKind::Val,
            initializer,
            ..
        } = ast.items().get(*declaration).unwrap().payload()
        else {
            panic!("actual immutable local formation")
        };
        let resolved = local
            .resolution()
            .symbols()
            .get(root.symbol().index())
            .unwrap();
        assert_eq!(resolved.id(), root.symbol());
        assert_eq!(resolved.span(), *origin);
        assert_eq!(origin.source_id(), body);
        let formation = UnitExpressionId::new(unit, *initializer);
        let descriptor = types.construction(formation).unwrap();
        assert_eq!(descriptor.expression(), formation);
        assert_eq!(descriptor.result_type(), resource);
        formation_ids.push(formation);
        origins.push(*origin);
    }
    let mut targets = Vec::new();

    for (spelling, call, owner, target_source) in [
        ("sinkFirst(first)", first_call, first, first_file),
        ("sinkSecond(second)", second_call, second, second_file),
    ] {
        let (_, node) = exact(spelling);
        let Expression::Call { arguments, .. } = node.payload() else {
            panic!("actual direct call")
        };
        let [arg] = arguments.as_slice() else {
            panic!("one actual owned argument")
        };
        let argument = UnitExpressionId::new(unit, arg.value);
        let arg_span = caller_file
            .ast()
            .expressions()
            .get(arg.value)
            .unwrap()
            .span();
        assert!(
            matches!(names.names().references_at(unit, arg_span), [reference]
            if reference.target() == &UnitReferenceTarget::Symbol(owner))
        );
        let typed_call = types.call(call).unwrap();
        let UnitCallTarget::Declaration(target) = typed_call.target() else {
            panic!("actual direct sibling target")
        };
        targets.push(UnitCallableTarget::Declaration(target));
        let declaration = index
            .declarations()
            .get(target.index())
            .filter(|row| row.id() == target)
            .unwrap();
        assert_eq!(
            index
                .source_units()
                .get(declaration.source_unit().index())
                .unwrap()
                .source_id(),
            target_source
        );
        let [formal] = typed_call.arguments() else {
            panic!("one actual formal delivery")
        };
        assert_eq!(formal.mode(), ParameterMode::Value);
        assert_eq!(formal.parameter_type(), resource);
        let target_signature = types
            .signatures()
            .declaration(target)
            .unwrap()
            .callable()
            .unwrap();
        let [target_parameter] = target_signature.parameters() else {
            panic!("one actual sibling parameter")
        };
        assert_eq!(target_parameter.mode(), ParameterMode::Value);
        assert_eq!(target_parameter.ty(), resource);
        assert_eq!(target_parameter.span().source_id(), target_source);
        assert_eq!(
            sources.slice(target_parameter.span()),
            Ok("own item: Guard")
        );
        let deliveries = owned
            .value_deliveries()
            .iter()
            .filter(|row| row.call() == call)
            .collect::<Vec<_>>();
        println!(
            "guarded-cf-host actual {spelling} call={call:?} arg={argument:?} callee={target:?} root={owner:?} dispatch={:?} argument-completed={} deliveries={deliveries:?}",
            owned.call_may_dispatch(call),
            owned.call_argument_completed(argument)
        );
        // Both real source call-deliveries must be published verbatim
        // alongside the now-complete prepared ownership evidence.
        assert_eq!(owned.call_may_dispatch(call), Some(true));
        assert!(owned.call_argument_completed(argument));
        let [delivery] = deliveries.as_slice() else {
            panic!("expected one actual preserved Move delivery for {call:?}: {deliveries:?}");
        };
        assert_eq!(delivery.argument(), argument);
        assert_eq!(delivery.span(), arg_span);
        assert_eq!(delivery.parameter_span(), Some(target_parameter.span()));
        assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
        let place = delivery.place().unwrap();
        assert_eq!(place.root(), owner);
        assert!(place.fields().is_empty() && place.element().is_none());
    }

    // Ordinary validation remains deferred; the guarded prepared lane must
    // cover precisely these actual markers and the sole raw sentinel row.
    let mut actual_markers = Vec::new();
    for marker in owned.deferred() {
        let expression = marker.expression();
        let marker_source = index
            .source_units()
            .get(expression.source_unit().index())
            .unwrap()
            .source_id();
        let parsed = inputs
            .iter()
            .find(|row| row.source_id() == marker_source)
            .unwrap()
            .parsed();
        let span = parsed
            .ast()
            .expressions()
            .get(expression.expression())
            .unwrap()
            .span();
        println!(
            "guarded-cf-host actual marker reason={:?} expression={expression:?} span={span:?} text={:?}",
            marker.reason(),
            sources.slice(span)
        );
        actual_markers.push((expression, marker.reason()));
    }
    let relevant_drops = owned.drops().iter().filter(|row| {
        matches!(row.target(), UnitDropTarget::Named(id) if [first, sentinel, second].contains(&id))
            || row.point() == UnitDropPoint::ControlTransfer(returned)
    }).collect::<Vec<_>>();
    for row in &relevant_drops {
        println!(
            "guarded-cf-host actual drop target={:?} point={:?} origin={:?} text={:?}",
            row.target(),
            row.point(),
            row.value_origin(),
            sources.slice(row.value_origin())
        );
    }
    assert_eq!(
        actual_markers,
        [
            (inner, OwnershipDeferredReason::ResourceLifetime),
            (outer, OwnershipDeferredReason::ResourceLifetime),
        ],
        "exact real inner and outer markers, not removed from ordinary validation"
    );
    assert!(owned.clone().validate().is_err());
    let [sentinel_drop] = relevant_drops.as_slice() else {
        panic!("one actual published sentinel cleanup")
    };
    assert_eq!(sentinel_drop.target(), UnitDropTarget::Named(sentinel));
    assert_eq!(
        sentinel_drop.point(),
        UnitDropPoint::ControlTransfer(returned)
    );
    assert_eq!(sentinel_drop.value_origin(), origins[1]);
    assert!(!sentinel_drop.is_conditional_temporary());

    let view =
        prepared_resource_refine_view(sources, &inputs, names, &prepared.types, &typed, &owned)
            .expect("actual same-source prepared query")
            .expect("actual guarded preparation required");
    assert!(view.when_resource().is_none());
    assert!(view.nullable_lexical_resource().is_none());
    assert_eq!(view.callers().len(), 1);
    let receipt = view
        .callers()
        .get(&UnitItemId::new(unit, work.root()))
        .expect("actual selected work caller");
    let guard = receipt
        .guarded_complementary()
        .expect("closed guarded subtype, not old ordinary pair");
    assert_eq!(receipt.control(), inner);
    assert_eq!(guard.outer(), outer);
    assert_eq!(guard.conditions(), [enabled_use, take_use]);
    assert_eq!(
        guard.selectors(),
        [enabled.symbol().unwrap(), take_first.symbol().unwrap()]
    );
    assert_eq!(guard.roots(), roots);
    assert_eq!(guard.formations().as_slice(), formation_ids);
    assert_eq!(guard.origins().as_slice(), origins);
    assert_eq!(guard.output(), exact("println(\"join\")").0);
    assert_eq!(receipt.resource(), resource);
    assert_eq!(receipt.root(), first);
    assert_eq!(receipt.call(), first_call);
    assert_eq!(receipt.callee(), targets[0]);
    assert_eq!(receipt.absent_arm(), 0);
    let column = receipt
        .additional_column()
        .expect("actual second complementary column");
    assert_eq!(column.root(), second);
    assert_eq!(column.call(), second_call);
    assert_eq!(column.callee(), targets[1]);
    assert!(column.consumes_on_opposite_arm());
    assert_eq!(column.rank(), 0);
    assert_eq!(receipt.returned(), returned);
    assert_eq!(receipt.ordinary(), Some(**sentinel_drop));
    assert!(
        ResourceIntake::Project(project).allows(&view),
        "real host triple must admit exact sealed guard"
    );
    assert!(!ResourceIntake::Disabled.allows(&view));
    for source in triple {
        assert!(!ResourceIntake::Single(source).allows(&view));
    }
    // Alter only the host capability; all ownership/source facts stay those
    // from the single actual analysis above. Use actual registry IDs.
    let other = inputs
        .iter()
        .map(|input| input.source_id())
        .find(|id| !triple.contains(id))
        .expect("actual standard input");
    for (users, pair, wrong_triple, standard, production_roots) in [
        (Vec::new(), None, None, Vec::new(), None),
        (
            Vec::new(),
            None,
            Some([body, first_file, other]),
            Vec::new(),
            None,
        ),
        (
            Vec::new(),
            None,
            Some([body, first_file, first_file]),
            Vec::new(),
            None,
        ),
        (
            Vec::new(),
            Some([body, first_file]),
            Some(triple),
            Vec::new(),
            None,
        ),
        (vec![other], None, Some(triple), Vec::new(), None),
        (Vec::new(), None, Some(triple), vec![second_file], None),
        (
            Vec::new(),
            None,
            Some(triple),
            Vec::new(),
            Some(vec![body, first_file, second_file]),
        ),
    ] {
        let wrong = ProjectResourceSources {
            users,
            user_pair: pair,
            complementary_user_triple: wrong_triple,
            guarded_user_quad: None,
            standard,
            production_loop_roots: production_roots,
            builtin_result: None,
        };
        assert!(
            !ResourceIntake::Project(&wrong).allows(&view),
            "incorrect host capability {wrong:?}"
        );
    }
}

mod third_sibling;
