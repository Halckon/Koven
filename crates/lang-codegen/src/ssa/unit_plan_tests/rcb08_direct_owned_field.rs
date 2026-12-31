//! RCB08 approved narrow direct field: genuine source, ordinary lowering and verification. This never publishes a concrete layout or authorizes an
//! arbitrary class field, a borrowed escaping closure, or a new ABI.
use super::*;
use lang_frontend::{
    name_resolution::UnitReferenceTarget,
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, ConstructionDeliveryKind, ConstructionRootKind,
        UnitClosureCaptureSource, UnitDropTarget, owned_compilation_unit_view,
    },
    type_checking::{UnitAggregateProjectionReceiver, UnitConstructionTarget, UnitExpressionId},
};

const SOURCE: &str = r#"class D(val n: Int) { deinit() { println("drop ${this.n}") } }
class Stored(val callback: move () -> Int)
fun main(): Unit {
    val d = D(7)
    val holder = Stored(move { d.n })
    println("${holder.callback()}")
    println("tail")
}
"#;

#[test]
fn rcb08_owned_field_intake_and_first_boundary() {
    assert_eq!(SOURCE.len(), 238);
    let rejected = SOURCE
        .replace("callback: move ()", "callback: ()")
        .replace("Stored(move { d.n })", "Stored({ d.n })");
    assert_eq!(rejected.len(), 228);
    const PATH: &str = "rcb08-direct-field.ko";
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, PATH, SOURCE);
        let inputs = [if rooted {
            SourceUnitInput::new("root", PATH, source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (name_environment, environment) = standard_environments();
        let (names, typed, checked) = analyze(&sources, &inputs, &name_environment, &environment);
        let final_types = lang_frontend::type_checking::complete_compilation_unit_types(
            &sources,
            &inputs,
            &names,
            &environment,
            typed.types(),
        )
        .expect("complete the genuine typed analysis")
        .to_owned_receipt();
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &environment, &typed, &checked)
                .expect("genuine ordinary validated Unit")
                .with_final_types(&final_types)
                .expect("same final type analysis");
        let unit = view.types();
        let owned = view.ownership();
        let ast = file.ast();
        let source_unit = names.names().index().source_units()[0].id();
        let locate = |text| {
            let [row] = ast
                .expressions()
                .iter()
                .filter_map(|(id, node)| {
                    (sources.slice(node.span()) == Ok(text))
                        .then_some(UnitExpressionId::new(source_unit, id))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("exact authored expression {text}");
            };
            row
        };
        let ctor = locate("Stored(move { d.n })");
        let formation = locate("move { d.n }");
        let local = locate("d");
        let receiver = locate("holder");
        let projection = locate("holder.callback");
        let invoke = locate("holder.callback()");
        let span = |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
        let reference = |id| {
            let [row] = names.names().references_at(source_unit, span(id)) else {
                panic!("one actual local name");
            };
            let UnitReferenceTarget::Symbol(symbol) = *row.target() else {
                panic!("actual source-qualified local");
            };
            symbol
        };
        let root = reference(local);
        let holder = reference(receiver);
        let target = declaration(&names, "Stored");
        let int = unit.types().builtin(BuiltinType::Int).unwrap();
        let constructor = unit
            .construction(ctor)
            .expect("actual typed class constructor");
        let [argument] = constructor.arguments() else {
            panic!("one concrete stored field operand");
        };
        let [capture] = owned
            .captures()
            .iter()
            .filter(|row| row.lambda() == formation)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual owned D capture");
        };
        let [delivery] = owned
            .construction_plans()
            .iter()
            .filter(|row| row.construction() == ctor)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual constructor ownership plan");
        };
        let read = unit
            .aggregate_projection(projection)
            .expect("actual field projection");
        let call = unit.call(invoke).expect("actual callable field invocation");
        let drops = owned.drops();
        println!(
            "RCB08 rooted={rooted} ctor={constructor:?} delivery={delivery:?} capture={capture:?} read={read:?} call={call:?} drops={drops:?}"
        );
        // Observe the real ordinary plan boundary first, then full ordinary
        // lowering only if this exact plan is admitted. Never use a fabricated
        // storable function type or alternate fallback.
        let entry = declaration(&names, "main");
        match plan_unit_instances(
            &sources,
            &inputs,
            &names,
            &environment,
            &typed,
            &checked,
            entry,
        ) {
            Err(error) => {
                println!(
                    "RCB08 rooted={rooted} first=ordinary-plan kind={:?} span={:?} text={:?}",
                    error.kind,
                    error.span,
                    error.span.and_then(|at| sources.slice(at).ok())
                );
                assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
            }
            Ok(plan) => {
                let (instances, demands, _) = plan.into_parts();
                println!(
                    "RCB08 rooted={rooted} ordinary-plan accepted: instances={} demands={}",
                    instances.len(),
                    demands.len()
                );
            }
        }
        assert!(
            crate::ssa::unit_plan::direct_owned_field::nominate(&view, entry).is_some(),
            "exact ordinary source authority must admit the original source"
        );
        let (program, physical_entry) = unit_lower::lower_owned_unit_with_entry(&view, entry)
            .expect("approved direct owning field must lower through ordinary entry");
        crate::ssa::verify::verify_program_for_lowering(&program)
            .expect("ordinary emitted SSA must verify");
        crate::llvm::render_verified_program_with_entry(&program, physical_entry)
            .expect("ordinary emitted program must render LLVM");
        assert_eq!(
            constructor.target(),
            UnitConstructionTarget::Nominal(target)
        );
        assert_eq!(argument.argument(), formation);
        assert!(
            matches!(unit.types().get(argument.parameter_type()),Some(UnitTypeKind::Function{parameters,return_type,move_only:true}) if parameters.is_empty() && *return_type==int)
        );
        let nominal = unit
            .signatures()
            .declaration(target)
            .unwrap()
            .nominal()
            .unwrap();
        let [field] = nominal.fields() else {
            panic!("single exact class field");
        };
        assert!(nominal.type_parameters().is_empty() && nominal.deinit().is_none());
        assert_eq!(field.ty(), argument.parameter_type());
        assert_eq!(read.field(), field.symbol());
        assert_eq!(
            read.receiver(),
            UnitAggregateProjectionReceiver::Expression(receiver)
        );
        assert_eq!(read.ty(), field.ty());
        assert_eq!(call.target(), UnitCallTarget::FunctionValue);
        assert_eq!(call.return_type(), int);
        assert!(call.arguments().is_empty());
        assert_eq!(capture.source(), UnitClosureCaptureSource::Symbol(root));
        assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
        assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
        assert!(capture.borrow_kind().is_none());
        assert_eq!(capture.reference_span(), span(local));
        assert_eq!(unit.is_resource_type(capture.ty()), Some(true));
        assert_eq!(delivery.target(), constructor.target());
        assert!(delivery.terminating_operand().is_none());
        let [transfer] = delivery.deliveries() else {
            panic!("one actual field delivery");
        };
        assert_eq!(transfer.argument(), formation);
        assert_eq!(transfer.parameter_symbol(), Some(field.symbol()));
        assert_eq!(
            (transfer.parameter_index(), transfer.evaluation_index()),
            (0, 0)
        );
        assert_eq!(transfer.kind(), ConstructionDeliveryKind::DeliverTemporary);
        let obligation = delivery.root_obligation().expect("owner obligation");
        assert_eq!(obligation.kind(), ConstructionRootKind::HeapOwner);
        assert_eq!(obligation.result_type(), constructor.result_type());
        assert!(
            !drops
                .iter()
                .any(|row| row.target() == UnitDropTarget::Named(root)),
            "moved source must not be destroyed separately"
        );
        let [holder_drop] = drops
            .iter()
            .filter(|row| row.target() == UnitDropTarget::Named(holder))
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual unique stored owner retirement");
        };
        println!("RCB08 rooted={rooted} holder-drop={holder_drop:?}");
        assert!(!holder_drop.is_conditional_temporary());
        assert!(owned.formed_owned_locals().contains(&holder));
        // A possibly resource-bearing returned/stored owner retires at the
        // actual lexical block edge, never solely at the field invocation.
        let entry_root = names.names().index().declarations()[entry.index()].root();
        let lang_frontend::parser::Item::Function { form, .. } =
            ast.items().get(entry_root).unwrap().payload()
        else {
            panic!("actual main");
        };
        let body = match form {
            lang_frontend::parser::FunctionForm::ImplicitUnitBlock(body)
            | lang_frontend::parser::FunctionForm::Explicit {
                body: lang_frontend::parser::FunctionBody::Block(body),
                ..
            } => *body,
            _ => panic!("actual lexical block"),
        };
        assert_eq!(
            holder_drop.point(),
            lang_frontend::ownership_checking::UnitDropPoint::AfterStatement(
                lang_frontend::type_checking::UnitStatementId::new(source_unit, body)
            )
        );
        crate::ssa::unit_lower::direct_field_probe::verify_ordinary(
            &program,
            physical_entry,
            &view,
            crate::ssa::unit_plan::direct_owned_field::Request {
                caller: entry,
                captured: root,
                resource_ctor: locate("D(7)"),
                holder,
                holder_type: constructor.result_type(),
                holder_declaration: target,
                field: field.symbol(),
                formation,
                constructor: ctor,
                projection,
                invoke,
                lexical_exit: lang_frontend::type_checking::UnitStatementId::new(source_unit, body),
            },
        );
    }

    // The adjacent actual borrowed-field escape is not a candidate.
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, PATH, &rejected);
        let inputs = [if rooted {
            SourceUnitInput::new("root", PATH, source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (name_environment, environment) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &name_environment)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &environment)
            .unwrap()
            .validate()
            .unwrap();
        let owned =
            check_compilation_unit_ownership(&sources, &inputs, &names, &environment, &typed)
                .unwrap();
        assert!(
            owned
                .diagnostics()
                .iter()
                .any(|row| row.code().to_string() == "L0137")
        );
        assert!(owned.validate().is_err());
    }
}

mod source_authority;

#[test]
fn rcb08_ordinary_repeated_returned_owners_keep_distinct_physical_cleanup() {
    use crate::ssa::unit_lower::direct_field_probe::{
        OwnedReturnSource, verify_ordinary_owned_returns,
    };
    use lang_frontend::parser::Item;
    const PRINT: &str = r#"    println("${holder.callback()}")"#;
    let resource = SOURCE
        .replace("callback: move () -> Int", "callback: move () -> Fresh")
        .replace("Stored(move { d.n })", "Stored(move { Fresh(d.n) })")
        .replace(
            PRINT,
            r#"    val first = holder.callback()
    println("${first.n}")
    val second = holder.callback()
    println("${second.n}")"#,
        );
    let resource = format!(
        "class Fresh(val n: Int) {{ deinit() {{ println(\"fresh drop ${{this.n}}\") }} }}\n{resource}"
    );
    let cloned = SOURCE
        .replace("Int", "String")
        .replace("D(7)", r#"D("seven")"#)
        .replace("Stored(move { d.n })", "Stored(move { d.n.clone() })")
        .replace(
            PRINT,
            r#"    val first = holder.callback()
    println(first)
    val second = holder.callback()
    println(second)"#,
        );
    for (source_text, resource) in [(&resource, true), (&cloned, false)] {
        for rooted in [false, true] {
            let mut sources = SourceMap::new();
            const PATH: &str = "rcb08-owned-result.ko";
            let (source, file) = parsed(&mut sources, PATH, source_text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", PATH, source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (name_environment, environment) = standard_environments();
            let (names, typed, checked) =
                analyze(&sources, &inputs, &name_environment, &environment);
            let final_types = lang_frontend::type_checking::complete_compilation_unit_types(
                &sources,
                &inputs,
                &names,
                &environment,
                typed.types(),
            )
            .expect("genuine final type receipt")
            .to_owned_receipt();
            let view = owned_compilation_unit_view(
                &sources,
                &inputs,
                &names,
                &environment,
                &typed,
                &checked,
            )
            .expect("genuine owned analysis")
            .with_final_types(&final_types)
            .expect("same analysis");
            let span_list = |text| {
                let mut spans: Vec<_> = file
                    .ast()
                    .expressions()
                    .iter()
                    .filter_map(|(_, node)| {
                        (sources.slice(node.span()) == Ok(text)).then_some(node.span())
                    })
                    .collect();
                spans.sort_by_key(|span| span.start());
                spans
            };
            let one_span = |text| {
                let spans = span_list(text);
                assert_eq!(spans.len(), 1, "exact authored expression {text}");
                spans[0]
            };
            let deinit_span = |text| {
                let spans: Vec<_> = file
                    .ast()
                    .items()
                    .iter()
                    .filter_map(|(_, node)| {
                        (matches!(node.payload(), Item::Deinit { .. })
                            && sources.slice(node.span()) == Ok(text))
                        .then_some(node.span())
                    })
                    .collect();
                assert_eq!(spans.len(), 1, "exact authored deinit {text}");
                spans[0]
            };
            let projections = span_list("holder.callback");
            let invocations = span_list("holder.callback()");
            assert_eq!((projections.len(), invocations.len()), (2, 2));
            let (capture, holder, formation, result_formation) = if resource {
                (
                    "D(7)",
                    "Stored(move { Fresh(d.n) })",
                    "move { Fresh(d.n) }",
                    "Fresh(d.n)",
                )
            } else {
                (
                    r#"D("seven")"#,
                    "Stored(move { d.n.clone() })",
                    "move { d.n.clone() }",
                    "d.n.clone()",
                )
            };
            let (outputs, output_strings, result_reads) = if resource {
                (
                    [
                        one_span(r#"println("${first.n}")"#),
                        one_span(r#"println("${second.n}")"#),
                    ],
                    [one_span(r#""${first.n}""#), one_span(r#""${second.n}""#)],
                    [one_span("first.n"), one_span("second.n")],
                )
            } else {
                let values = [one_span("first"), one_span("second")];
                (
                    [one_span("println(first)"), one_span("println(second)")],
                    values,
                    values,
                )
            };
            let evidence = OwnedReturnSource {
                capture: one_span(capture),
                holder: one_span(holder),
                formation: one_span(formation),
                result_formation: one_span(result_formation),
                capture_deinit: deinit_span(r#"deinit() { println("drop ${this.n}") }"#),
                result_deinit: resource
                    .then(|| deinit_span(r#"deinit() { println("fresh drop ${this.n}") }"#)),
                projections: &projections,
                invocations: &invocations,
                tail: one_span(r#"println("tail")"#),
                tail_literal: one_span(r#""tail""#),
                outputs: &outputs,
                output_strings: &output_strings,
                result_reads: &result_reads,
            };
            let main = declaration(&names, "main");
            assert!(
                crate::ssa::unit_plan::direct_owned_field::nominate(&view, main).is_some(),
                "approved returned-owner source must nominate"
            );
            let (program, entry) = unit_lower::lower_owned_unit_with_entry(&view, main)
                .expect("ordinary returned-owner route must lower");
            verify_ordinary_owned_returns(&program, entry, evidence, &view);
        }
    }
}
