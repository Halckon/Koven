//! Original three D10 driver route diagnoses. No assumed route or second lowering.
use super::{key, observe, register_standard};
use crate::{
    llvm::render_verified_program_with_entry_plan,
    native::owned_unit_process_program,
    ssa::{
        model::{Operation, Origin},
        refine::route_gate_trace,
        verify::verify_program,
    },
};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names},
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::owned_compilation_unit_view,
    parser::{BinaryOperator, Expression},
    source::SourceMap,
    type_checking::{
        BuiltinType, UnitCallTarget, UnitExpressionId, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

#[allow(
    dead_code,
    reason = "reuse the shared R04 Node source without repeating the String route test"
)]
mod fixture {
    include!("../r04_source.rs");
}

fn scalar_source(file: &str, selector: &str) -> String {
    // Same exact original derivation used by the accepted public Project oracle.
    let section = file.split_once(selector).unwrap().1;
    let body = section
        .split_once("const BODY: &str = \"")
        .unwrap()
        .1
        .split_once("\";")
        .unwrap()
        .0;
    let template = section
        .split_once("let non_scalar = format!(\"")
        .unwrap()
        .1
        .split_once("\");")
        .unwrap()
        .0;
    assert_eq!(template.matches("{BODY}").count(), 1);
    template
        .replace("{BODY}", body)
        .replace("{{", "{")
        .replace("}}", "}")
}

fn original_driver_static(file: &'static str, selector: &str) -> &'static str {
    let section = file.split_once(selector).unwrap().1;
    let (prefix, _) = section.split_once("r#\"fun main(): Unit").unwrap();
    let following = &section[prefix.len() + "r#\"".len()..];
    following.split_once("\"#").unwrap().0
}

#[test]
#[ignore = "D10 exact original caller route-gate and source receipt diagnosis"]
fn original_three_d10_drivers_report_actual_route_and_ownership_receipts() {
    const CLI: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/src/frozen_project_routes/non_scalar_signature.rs"
    ));
    const NODE_CLI: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../lang-cli/src/frozen_project_routes/entry_owner_neighbor.rs"
    ));
    let compound = scalar_source(
        include_str!("../../../refine_subset_tests/scalar/local_compound.rs"),
        "fn ordinary_local_compound_assignment_does_not_require_a_refine_anchor() {",
    );
    let loop_body = scalar_source(
        include_str!("../../../refine_subset_tests/scalar/bare_loop.rs"),
        "fn ordinary_scalar_bare_loop_routes_without_nullable_anchor() {",
    );
    let node = fixture::Kind::Node.original();
    let cases = [
        (
            "unused-shared-compound",
            compound,
            original_driver_static(
                CLI,
                "fn original_unused_shared_compound_observes_actual_refine() {",
            ),
            166,
            vec![r#"f(4, "a")"#, r#"f(-1, "b")"#],
            Some(r#"f(4, "a") == 5 && f(-1, "b") == 0"#),
        ),
        (
            "unused-shared-loop",
            loop_body,
            original_driver_static(
                CLI,
                "fn original_unused_shared_loop_observes_actual_refine() {",
            ),
            196,
            vec![r#"f(5, "a")"#, r#"f(0, "b")"#],
            Some(r#"f(5, "a") == 5 && f(0, "b") == 1"#),
        ),
        (
            "two-entry-owner-return",
            node,
            original_driver_static(NODE_CLI, "Self::Node => {"),
            165,
            vec!["f(Node(), Node(), Node())"],
            None,
        ),
    ];
    for (name, original, driver, len, calls, short) in cases {
        let text = format!("package app\n{original}\n{driver}");
        assert_eq!(text.len(), len, "{name}: exact previous public fixture");
        diagnose(name, &text, driver, &calls, short);
    }
}

fn diagnose(name: &str, text: &str, driver: &str, calls: &[&str], short: Option<&str>) {
    let path = "app/main.ko";
    let mut sources = SourceMap::new();
    let user = sources.add_source(path, text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new("src", path, user)];
    let (mut names, mut types) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut types);
    let snapshot = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = snapshot
        .validated_names()
        .expect("actual ordinary name admission");
    let sources = snapshot.sources();
    assert_eq!(sources.source_text(user), Ok(text));
    let inputs = snapshot.inputs();
    let declarations = names.names().index().declarations();
    let decl = |spelling| {
        let [row] = declarations
            .iter()
            .filter(|row| {
                row.name() == spelling
                    && row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == user
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual declaration {spelling}")
        };
        row
    };
    let main = decl("main");
    let f = decl("f");
    let unit = main.source_unit();
    assert_eq!(f.source_unit(), unit);
    assert_eq!(
        names.names().index().source_units()[unit.index()].source_id(),
        user
    );
    let parsed = inputs
        .iter()
        .find(|row| row.source_id() == user)
        .unwrap()
        .parsed();
    let ast = parsed.ast();
    let span = ast.items().get(main.root()).unwrap().span();
    let f_span = ast.items().get(f.root()).unwrap().span();
    assert_eq!(sources.slice(span), Ok(driver));
    let within = |at: lang_frontend::source::Span| {
        at.source_id() == user && span.start() <= at.start() && at.end() <= span.end()
    };
    let expression = |fragment| {
        let [id] = ast
            .expressions()
            .iter()
            .filter_map(|(id, node)| {
                (within(node.span()) && sources.slice(node.span()) == Ok(fragment)).then_some(id)
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual caller expression {fragment}")
        };
        UnitExpressionId::new(unit, id)
    };
    let raw = check_compilation_unit_types(sources, &inputs, names, &types).unwrap();
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &types, &raw)
        .unwrap()
        .to_owned_receipt();
    let (outcome, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &types, raw, &final_types)
            .unwrap();
    assert!(special.is_none());
    let (typed, owned) = outcome
        .into_result()
        .expect("actual ordinary ownership analysis");
    assert!(owned.diagnostics().is_empty());
    let types_data = typed.types();
    let signature = types_data
        .signatures()
        .declaration(f.id())
        .unwrap()
        .callable()
        .unwrap();
    println!("D10-driver {name} actual callee signature {signature:?}");
    let output = expression(if short.is_some() {
        r#"println("ok")"#
    } else {
        r#"println("kept")"#
    });
    let out = types_data.call(output).unwrap();
    assert!(out.prints_line());
    println!(
        "D10-driver {name} actual output={out:?} entered={} may_dispatch={:?} loans={:?} ends={:?}",
        owned.call_site_was_entered(output),
        owned.call_may_dispatch(output),
        owned
            .loans()
            .iter()
            .filter(|row| row.call() == output)
            .collect::<Vec<_>>(),
        owned
            .direct_call_loan_ends()
            .iter()
            .filter(|row| row.loan().call() == output)
            .collect::<Vec<_>>()
    );
    if let Some(source) = short {
        let id = expression(source);
        assert!(matches!(
            ast.expressions().get(id.expression()).unwrap().payload(),
            Expression::Binary {
                operator: BinaryOperator::LogicalAnd,
                ..
            }
        ));
        assert_eq!(
            types_data.expression_type(id),
            types_data.types().builtin(BuiltinType::Boolean)
        );
        println!(
            "D10-driver {name} actual typed && {id:?} falls={:?}",
            types_data.expression_falls_through(id)
        );
    }
    let mut call_ids = Vec::new();
    for fragment in calls {
        let call = expression(*fragment);
        call_ids.push(call);
        let node = ast.expressions().get(call.expression()).unwrap();
        let Expression::Call {
            callee, arguments, ..
        } = node.payload()
        else {
            panic!("actual source call")
        };
        let callee_node = ast.expressions().get(*callee).unwrap();
        let [reference] = names.names().references_at(unit, callee_node.span()) else {
            panic!("one actual f source reference")
        };
        assert_eq!(
            reference.target(),
            &UnitReferenceTarget::Declaration(f.id())
        );
        let desc = types_data.call(call).unwrap();
        assert_eq!(desc.target(), UnitCallTarget::Declaration(f.id()));
        assert_eq!(desc.expression(), call);
        assert_eq!(desc.arguments().len(), arguments.len());
        println!(
            "D10-driver {name} actual call={call:?} source={fragment:?} typed={desc:?} entered={} may_dispatch={:?}",
            owned.call_site_was_entered(call),
            owned.call_may_dispatch(call)
        );
        for (lexical, operand) in arguments.iter().enumerate() {
            let arg = UnitExpressionId::new(unit, operand.value);
            let [row] = desc
                .arguments()
                .iter()
                .filter(|row| row.argument_index() == lexical)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual mapping")
            };
            let arg_span = ast.expressions().get(operand.value).unwrap().span();
            println!(
                "actual operand {arg:?} source={:?} typed={row:?} completed={} construction={:?} construction_ownership={:?}",
                sources.slice(arg_span),
                owned.call_argument_completed(arg),
                types_data.construction(arg),
                owned
                    .construction_plans()
                    .iter()
                    .filter(|p| p.construction() == arg)
                    .collect::<Vec<_>>()
            );
        }
        println!(
            "actual call contracts={:?} deliveries={:?} loans={:?} ends={:?}",
            owned
                .call_argument_contracts()
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>(),
            owned
                .value_deliveries()
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>(),
            owned
                .loans()
                .iter()
                .filter(|row| row.call() == call)
                .collect::<Vec<_>>(),
            owned
                .direct_call_loan_ends()
                .iter()
                .filter(|row| row.loan().call() == call)
                .collect::<Vec<_>>()
        );
    }
    println!(
        "D10-driver {name} actual local formations={:?} scoped drops={:?}",
        owned
            .formed_owned_locals()
            .iter()
            .filter(|root| root.source_unit() == unit
                && within(
                    names.names().source_units()[unit.index()]
                        .resolution()
                        .symbols()[root.symbol().index()]
                    .span()
                ))
            .collect::<Vec<_>>(),
        owned
            .drops()
            .iter()
            .filter(|row| within(row.value_origin()))
            .collect::<Vec<_>>()
    );
    let owned = owned
        .validate()
        .expect("ordinary valid ownership, no prepared or forced route");
    let view =
        owned_compilation_unit_view(sources, &inputs, names, &types, &typed, &owned).unwrap();
    route_gate_trace::observe(&[(path, span.start(), span.end())], || {
        let (lowered, routes) = observe(|| owned_unit_process_program(&view, main.id().into()));
        let (program, plan) =
            lowered.expect("previously actual legal source must reach normal route");
        verify_program(&program).expect("actual whole SSA");
        render_verified_program_with_entry_plan(&program, plan).expect("actual whole LLVM");
        let module = program.module(plan.function().module()).unwrap();
        let caller = module.function(plan.function()).unwrap();
        assert_eq!(caller.origin, Origin::Source(span));
        let [target] = module
            .functions
            .iter()
            .filter(|row| row.origin == Origin::Source(f_span))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual target")
        };
        let actual_key = key(caller);
        assert_eq!(
            program
                .modules
                .iter()
                .flat_map(|module| &module.functions)
                .filter(|function| key(function) == actual_key)
                .count(),
            1,
            "route key must identify this exact source-authenticated caller"
        );
        let [route] = routes
            .iter()
            .filter_map(|(&route, rows)| rows.contains(&actual_key).then_some(route))
            .collect::<Vec<_>>()[..]
        else {
            panic!("one completed actual main route")
        };
        assert!(matches!(
            route,
            "refine" | "compatibility" | "legacy-no-refine-entry"
        ));
        if short.is_some() {
            assert_eq!(route, "refine", "ordinary original R03 caller now migrates");
            super::r03_driver_physical::assert_original(caller, target.id, sources, name);
        } else {
            assert_eq!(
                route, "refine",
                "ordinary original Node driver now migrates"
            );
            let [call] = call_ids.as_slice() else {
                panic!("one actual owning call")
            };
            let node = ast.expressions().get(call.expression()).unwrap();
            let Expression::Call { arguments, .. } = node.payload() else {
                panic!("actual Node call")
            };
            let [a, b, c] = arguments.as_slice() else {
                panic!("three actual constructor operands")
            };
            let constructors =
                [a, b, c].map(|argument| ast.expressions().get(argument.value).unwrap().span());
            super::r04_driver_physical::assert_original(
                caller,
                target.id,
                sources,
                node.span(),
                constructors,
            );
        }
        for (call, fragment) in call_ids.iter().zip(calls) {
            let call_span = ast.expressions().get(call.expression()).unwrap().span();
            let [physical]=caller.instructions.iter().filter(|row|row.origin==Origin::Source(call_span) && matches!(row.operation,Operation::DirectCall{callee,receiver:None,..} if callee==target.id)).collect::<Vec<_>>()[..] else {panic!("one actual authored call {fragment}")};
            println!("D10-driver {name} actual physical call {fragment}: {physical:?}");
        }
        for block in &caller.blocks {
            println!(
                "D10-driver {name} block {:?} parameters={:?}",
                block.id, block.parameters
            );
            for id in &block.instructions {
                let row = caller.instruction(*id).unwrap();
                println!(
                    "  actual {:?} source={:?} results={:?}",
                    row.operation,
                    sources.slice(row.origin.span()),
                    row.results
                );
            }
            println!("  actual term={:?}", block.terminator);
        }
        route_gate_trace::verify(|asset, start, end| {
            assert_eq!((asset, start, end), (path, span.start(), span.end()));
            (span, route)
        });
    });
}
