//! RCB-05: actual narrow generic-own callable admission and planning boundary.
//! This is a diagnosis, not permission for a general Value-function ABI.
use super::register_standard;
use crate::ssa::{LoweringErrorKind, unit_plan::plan_unit_instances};
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_final_basic_unit_ownership, analyze_unit_names},
    diagnostic::{DiagnosticDetail, Severity},
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, UnitCallableOrigin, UnitClosureCaptureSource,
        UnitDropTarget, UnitValueDeliveryKind, UnitValueDeliverySource,
    },
    parser::{Expression, Item, NameMarker, VariableKind},
    source::SourceMap,
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitCallTarget, UnitCallableTarget,
        UnitConstructionTarget, UnitExpressionId, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/native_cli/generic_own_callable.rs"
));
const ORIGINAL: &str = "val f: move () -> Int = id(move { d.n })";

#[test]
#[ignore = "RCB-05 exact original negative and lawful controls; actual FE/plan diagnosis only"]
fn generic_own_callable_controls_report_actual_instance_and_planner_boundary() {
    controls(false);
}

#[test]
#[ignore = "RCB05 exact private full ordinary Unit driver, immutable SSA proof and native output"]
fn generic_own_callable_private_full_driver_actual_native_controls() {
    controls(true);
}

fn controls(full: bool) {
    let original = CLI
        .split_once("const SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(original.len(), 262);
    assert_eq!(original.matches(ORIGINAL).count(), 1);
    let explicit = original.replace(
        ORIGINAL,
        "val f: move () -> Int = id<move () -> Int>(move { d.n })",
    );
    let prebound = original.replace(
        ORIGINAL,
        "val payload: move () -> Int = move { d.n }\n        val f: move () -> Int = id(payload)",
    );
    for root in ["single", "src"] {
        for (kind, text, calltext, argtext) in [
            ("bare", original, "", ""),
            (
                "explicit",
                explicit.as_str(),
                "id<move () -> Int>(move { d.n })",
                "move { d.n }",
            ),
            ("prebound", prebound.as_str(), "id(payload)", "payload"),
        ] {
            inspect(root, kind, text, calltext, argtext, full);
        }
        if full {
            let expression_body = explicit.replace("{ return x }", "= x");
            assert_ne!(expression_body, explicit);
            inspect(
                root,
                "explicit",
                &expression_body,
                "id<move () -> Int>(move { d.n })",
                "move { d.n }",
                true,
            );
        }
    }
}

fn inspect(root: &str, kind: &str, text: &str, calltext: &str, argtext: &str, full: bool) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, "main.ko", source)];
    let (mut names, mut env) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    let unit = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = unit.validated_names().expect("actual name admission");
    let sources = unit.sources();
    let inputs = unit.inputs();
    let parsed = inputs
        .iter()
        .find(|row| row.source_id() == source)
        .unwrap()
        .parsed();
    let declared = |name| {
        let [row] = names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|row| {
                row.name() == name
                    && row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == source
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique authored declaration {name}");
        };
        row
    };
    let main = declared("main");
    let identity = declared("id");
    let source_unit = main.source_unit();
    assert_eq!(source_unit, identity.source_unit());
    let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
    let diagnostics = raw.diagnostics();
    if kind == "bare" {
        let [diagnostic] = diagnostics else {
            panic!("exactly one expected L0140; no additional diagnostics: {diagnostics:?}");
        };
        assert_eq!(diagnostic.severity(), Severity::Error);
        assert_eq!(diagnostic.code().to_string(), "L0140");
        let primary = diagnostic.primary_span();
        let call = text.find("id(move").unwrap();
        assert_eq!(primary.source_id(), source);
        assert_eq!((primary.start(), primary.end()), (call, call + 2));
        assert_eq!(sources.slice(primary), Ok("id"));
        let [label] = diagnostic
            .details()
            .iter()
            .filter_map(|detail| match detail {
                DiagnosticDetail::Label(label) => Some(label),
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual unsolved type parameter label");
        };
        let t = text.find("<T>").unwrap() + 1;
        assert_eq!(label.span().source_id(), source);
        assert_eq!((label.span().start(), label.span().end()), (t, t + 1));
        assert_eq!(sources.slice(label.span()), Ok("T"));
        println!("RCB05 {root} bare: actual required L0140 {diagnostic:?}");
        return;
    }
    assert!(
        diagnostics.is_empty(),
        "RCB05 {root}/{kind} first type failure {diagnostics:?}"
    );
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &env, &raw)
        .expect("actual legal final type receipt")
        .to_owned_receipt();
    let ast = parsed.ast();
    let find = |text| {
        let [id] = ast
            .expressions()
            .iter()
            .filter(|(_, node)| sources.slice(node.span()) == Ok(text))
            .map(|(id, _)| id)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one exact authored expression {text}")
        };
        UnitExpressionId::new(source_unit, id)
    };
    let call = find(calltext);
    let formation = find("move { d.n }");
    let ret_value = if full && text.contains(": T = x") {
        let returned = find("x");
        assert!(matches!(
            ast.expressions()
                .get(returned.expression())
                .unwrap()
                .payload(),
            Expression::Name
        ));
        returned
    } else {
        let ret = find("return x");
        let Expression::Return {
            value: Some(ret_value),
            ..
        } = ast.expressions().get(ret.expression()).unwrap().payload()
        else {
            panic!("actual generic return x");
        };
        UnitExpressionId::new(source_unit, *ret_value)
    };
    let Expression::Call { arguments, .. } =
        ast.expressions().get(call.expression()).unwrap().payload()
    else {
        panic!("actual generic call")
    };
    let [arg] = arguments.as_slice() else {
        panic!("one authored argument")
    };
    let arg = UnitExpressionId::new(source_unit, arg.value);
    let span = |id: UnitExpressionId| ast.expressions().get(id.expression()).unwrap().span();
    assert_eq!(sources.slice(span(arg)), Ok(argtext));
    let reference = |id| {
        let [row] = names.names().references_at(source_unit, span(id)) else {
            panic!("unique actual name reference")
        };
        let UnitReferenceTarget::Symbol(symbol) = *row.target() else {
            panic!("actual lexical local")
        };
        symbol
    };
    let desc = raw.call(call).expect("actual typed generic dispatch");
    assert_eq!(desc.target(), UnitCallTarget::Declaration(identity.id()));
    assert!(!desc.aborts() && desc.receiver().is_none());
    assert_eq!(desc.result_source(), CallableResultSource::Owned);
    let [concrete] = desc.instance().type_arguments() else {
        panic!("one concrete T argument")
    };
    let int = raw.types().builtin(BuiltinType::Int).unwrap();
    assert!(
        matches!(raw.types().get(*concrete),Some(UnitTypeKind::Function{move_only:true,parameters,return_type}) if parameters.is_empty() && *return_type==int)
    );
    assert_eq!(raw.expression_type(formation), Some(*concrete));
    assert_eq!(raw.expression_type(arg), Some(*concrete));
    assert_eq!(desc.return_type(), *concrete);
    let [mapped] = desc.arguments() else {
        panic!("one concrete argument mapping")
    };
    assert_eq!(
        (
            mapped.argument_index(),
            mapped.parameter_index(),
            mapped.mode(),
            mapped.parameter_type()
        ),
        (0, 0, ParameterMode::Value, *concrete)
    );
    let signature = raw
        .signatures()
        .declaration(identity.id())
        .unwrap()
        .callable()
        .unwrap();
    let [formal] = signature.parameters() else {
        panic!("one declared own parameter")
    };
    assert_eq!(formal.mode(), ParameterMode::Value);
    assert_eq!(formal.ty(), signature.return_type());
    let Some(UnitTypeKind::TypeParameter(type_parameter)) = raw.types().get(formal.ty()) else {
        panic!("actual template T")
    };
    assert_eq!(reference(ret_value), formal.symbol().unwrap());
    assert_eq!(raw.expression_type(ret_value), Some(formal.ty()));
    let formal_symbol = formal.symbol().unwrap();
    let type_parameter = *type_parameter;
    let concrete = *concrete;
    let (checked, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &env, raw, &final_types)
            .unwrap();
    assert!(special.is_none(), "ordinary final Unit");
    let (typed, owned) = checked.into_result().expect("actual ownership facts");
    println!(
        "RCB05 {root}/{kind} ownership diagnostics={:?} deferred={:?}",
        owned.diagnostics(),
        owned.deferred()
    );
    assert!(owned.diagnostics().is_empty(), "legal ownership rejected");
    let capture_root = find("d");
    let captured = reference(capture_root);
    let construction = find("D(7)");
    let record = &names.names().source_units()[source_unit.index()]
        .resolution()
        .symbols()[captured.symbol().index()];
    assert_eq!(captured.source_unit(), source_unit);
    assert_eq!(record.id(), captured.symbol());
    assert_eq!(record.kind(), SymbolKind::Variable);
    assert!(!record.is_synthetic());
    assert_eq!(sources.slice(record.span()), Ok("d"));
    let [local] = ast
        .items()
        .iter()
        .filter_map(|(_, node)| {
            matches!(node.payload(),Item::Variable {
            kind:VariableKind::Val,name:NameMarker::Present(marker),initializer,..
        } if *marker==record.span() && *initializer==construction.expression())
            .then_some(node)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual val d = D(7) lexical declaration");
    };
    assert_eq!(sources.slice(local.span()), Ok("val d = D(7)"));
    let root_ty = typed
        .types()
        .symbol_type(captured)
        .expect("actual captured resource type");
    let constructor = typed
        .types()
        .construction(construction)
        .expect("actual D constructor");
    let UnitConstructionTarget::Nominal(declaration) = constructor.target() else {
        panic!("actual D construction")
    };
    let nominal = &names.names().index().declarations()[declaration.index()];
    assert_eq!(nominal.id(), declaration);
    assert_eq!(nominal.name(), "D");
    assert_eq!(nominal.source_unit(), source_unit);
    assert_eq!(nominal.kind(), SymbolKind::Classifier);
    assert_eq!(constructor.result_type(), root_ty);
    assert_eq!(typed.types().is_resource_type(root_ty), Some(true));
    assert!(owned.formed_owned_locals().contains(&captured));
    let [capture] = owned
        .captures()
        .iter()
        .filter(|row| row.lambda() == formation)
        .collect::<Vec<_>>()[..]
    else {
        panic!("actual unique owned root")
    };
    assert_eq!(capture.source(), UnitClosureCaptureSource::Symbol(captured));
    assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
    assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
    assert_eq!(capture.ty(), root_ty);
    assert!(capture.borrow_kind().is_none());
    assert_eq!(capture.reference_span(), span(capture_root));
    let origin = owned.callable_origin(arg).map(|row| row.origin());
    println!(
        "RCB05 {root}/{kind} actual arg origin={origin:?} callable return summary pointer={:?} closure={:?}",
        owned.pointer_callable_return(UnitCallableTarget::Declaration(identity.id())),
        owned.closure_callable_return(UnitCallableTarget::Declaration(identity.id()))
    );
    assert_eq!(
        origin,
        Some(UnitCallableOrigin::Lambda(formation)),
        "exact concrete source origin"
    );
    assert!(owned.call_argument_completed(arg));
    assert_eq!(owned.call_may_dispatch(call), Some(true));
    let [delivery] = owned
        .value_deliveries()
        .iter()
        .filter(|row| row.call() == call && row.argument() == arg)
        .collect::<Vec<_>>()[..]
    else {
        panic!("exact actual own argument delivery")
    };
    if kind == "explicit" {
        assert_eq!(delivery.kind(), UnitValueDeliveryKind::Temporary);
        assert_eq!(delivery.source(), &UnitValueDeliverySource::Temporary(arg));
    } else {
        let symbol = reference(arg);
        assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
        assert!(
            delivery
                .place()
                .is_some_and(|place| place.is_root() && place.root() == symbol)
        );
        assert!(
            !owned
                .drops()
                .iter()
                .any(|row| row.target() == UnitDropTarget::Named(symbol))
        );
    }
    assert!(!owned.drops().iter().any(|row| matches!(row.target(),UnitDropTarget::Named(symbol) if symbol==captured||symbol==formal_symbol)));
    println!(
        "RCB05 {root}/{kind} actual concrete={concrete:?} T={type_parameter:?} formal={formal_symbol:?} return-source={ret_value:?} delivery={delivery:?} actual drops={:?}",
        owned.drops()
    );
    let owned = owned
        .validate()
        .expect("ordinary Unit needed before planning");
    // This is an actual ordinary sealed Unit, never a raw/prepared/constant
    // UnitLoweringFacts provider. The same source index checks all controls,
    // then is consumed by a private real CallablePlanner transaction.
    let view = lang_frontend::ownership_checking::owned_compilation_unit_view(
        sources, &inputs, names, &env, &typed, &owned,
    )
    .expect("actual ordinary identity handoff")
    .with_final_types(&final_types)
    .expect("same final type identity");
    if full {
        use crate::ssa::unit_lower::orchestrate::lower_private_identity;
        let reject = lower_private_identity(&view, identity.id(), call)
            .err()
            .expect("wrong caller cannot enter the private full driver");
        assert_eq!(reject.kind, LoweringErrorKind::UnsupportedNode);
        let main_span = ast.items().get(main.root()).unwrap().span();
        let (lowered, visited) =
            crate::ssa::refine::route_gate_trace::observe_partial(&[main_span], || {
                lower_private_identity(&view, main.id(), call)
            });
        let (program, entry) = lowered.unwrap_or_else(|err| {
            panic!("RCB05 {root}/{kind} actual private full driver: {err:?}")
        });
        assert!(visited, "actual private main route must be observed");
        let llvm = crate::llvm::render_verified_program_with_entry(&program, entry)
            .expect("actual complete source-authenticated SSA lowers to LLVM");
        run_native_identity(&llvm);
        let raw_view = lang_frontend::ownership_checking::owned_compilation_unit_view(
            sources, &inputs, names, &env, &typed, &owned,
        )
        .expect("same ordinary handoff without final receipt");
        let rejected = crate::ssa::unit_lower::lower_owned_unit_with_entry(&raw_view, main.id())
            .err()
            .expect("ordinary handoff without final receipt must remain closed");
        assert_eq!(rejected.kind, LoweringErrorKind::UnsupportedNode);
        let public = crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, main.id());
        assert!(
            public.is_ok(),
            "actual ordinary final-type handoff must consume the exact source receipt"
        );
        return;
    }
    let admission =
        crate::ssa::unit_plan::ordinary_identity_candidate::OrdinaryIdentityAuthority::from_view(
            &view,
        )
        .expect("ordinary source index")
        .expect("not prepared/indexed or deferred");
    assert!(
        admission.nominate(identity.id(), call).is_none(),
        "wrong caller cannot nominate receipt"
    );
    assert!(
        !admission.stage_worklist(identity.id(), call).unwrap(),
        "wrong caller cannot enter the private worklist"
    );
    let raw_invocations = typed
        .types()
        .calls()
        .iter()
        .filter(|row| {
            row.target() == UnitCallTarget::FunctionValue
                && row.expression().source_unit() == source_unit
        })
        .map(|row| row.expression())
        .collect::<Vec<_>>();
    assert_eq!(raw_invocations.len(), 2);
    for invocation in raw_invocations {
        assert!(
            admission.nominate(main.id(), invocation).is_none(),
            "read-only invocation cannot masquerade as identity ingress"
        );
        assert!(
            !admission.stage_worklist(main.id(), invocation).unwrap(),
            "read-only invocation cannot enter the private worklist"
        );
    }
    assert!(
        admission
            .stage_worklist(main.id(), call)
            .expect("actual private reachable-worklist transaction"),
        "one exact real dispatch and worker return; not a production route"
    );
    let candidate = admission
        .stage(main.id(), call)
        .expect("private real planner stage")
        .expect("exact source nomination");
    let authored = *candidate.authored();
    let source_authority = authored.source;
    assert_eq!(source_authority.declaration, identity.id());
    assert_eq!(source_authority.formal, formal_symbol);
    assert_eq!(source_authority.returned_formal, ret_value);
    assert_eq!(source_authority.concrete, concrete);
    assert_eq!(source_authority.formation, formation);
    assert_eq!(source_authority.operand, arg);
    assert_eq!(source_authority.captured, captured);
    assert_eq!(source_authority.prior.is_some(), kind == "prebound");
    assert_eq!(authored.literal_value, 7);
    assert_eq!(source_authority.constructor, construction);
    assert_eq!(source_authority.capture_reference, capture_root);
    assert_eq!(sources.slice(authored.literal_span), Ok("7"));
    for (span, expected) in [
        (authored.formal_marker, "x"),
        (authored.formal_parameter_span, "own x: T"),
        (authored.returned_name_span, "x"),
        (authored.return_site_span, "return x"),
        (authored.constructor_span, "D(7)"),
        (authored.formation_span, "move { d.n }"),
        (authored.capture_reference_span, "d"),
        (authored.member_read_span, "d.n"),
        (authored.ingress_span, calltext),
        (authored.operand_span, argtext),
        (authored.read_spans[0], "f()"),
        (authored.read_spans[1], "f()"),
        (authored.print_span, r#"println("${f()} ${f()}")"#),
        (authored.tail_span, r#"println("tail")"#),
        (authored.drop_value_origin, "f"),
    ] {
        assert_eq!(
            sources.slice(span),
            Ok(expected),
            "actual independent authored anchor"
        );
    }
    assert_eq!(
        sources.slice(authored.worker_item_span),
        Ok("fun <T> id(own x: T): T { return x }")
    );
    assert!(
        sources
            .slice(authored.caller_item_span)
            .unwrap()
            .starts_with("fun main()")
    );
    assert!(
        sources
            .slice(authored.lexical_scope_span)
            .unwrap()
            .contains("block")
    );
    assert!(
        candidate.is_exact_unpublished(),
        "same actual arena token and private return, no normal call route"
    );
    println!(
        "RCB05 {root}/{kind} real private identity receipt, ordinary Value guard still refused"
    );
    let error = plan_unit_instances(sources, &inputs, names, &env, &typed, &owned, main.id())
        .expect_err("private identity staging must not admit the ordinary public Value call");
    println!(
        "RCB05 {root}/{kind} actual plan failure={error:?} source={:?}",
        error.span.map(|s| sources.slice(s))
    );
    assert_eq!(error.kind, LoweringErrorKind::UnsupportedNode);
    assert_eq!(
        error.span,
        Some(span(arg)),
        "pin the actual ordinary non-Borrow callable operand refusal"
    );
    // The private receipt is not permission for the public planner.
    // Original native positives remain unpassed.
}

#[test]
#[ignore = "RCB05 actual source narrow-authority negative controls; no backend activation"]
fn generic_own_callable_source_authority_rejects_legal_outside_shapes() {
    let original = CLI
        .split_once("const SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let explicit = original.replace(
        ORIGINAL,
        "val f: move () -> Int = id<move () -> Int>(move { d.n })",
    );
    let cases = [
        (
            "two-roots",
            explicit
                .replace("val d = D(7)", "val d = D(7)\n        val e = D(8)")
                .replace("move { d.n }", "move { d.n + e.n }"),
        ),
        (
            "exclusive-reads",
            explicit.replace(
                "println(\"${f()} ${f()}\")",
                "if (1 + 1 == 2) { println(\"${f()}\") } else { println(\"${f()}\") }",
            ),
        ),
        (
            "nonidentity",
            explicit.replace("{ return x }", "{ println(\"extra\"); return x }"),
        ),
        (
            "later-cleanup",
            explicit.replace(
                "println(\"${f()} ${f()}\")",
                "println(\"${f()} ${f()}\")\n        println(\"${f()}\")",
            ),
        ),
    ];
    for root in ["single", "src"] {
        for (label, text) in &cases {
            assert_ne!(text, &explicit, "actual altered source {label}");
            inspect_unadmitted(root, label, text, true);
        }
    }
}

fn inspect_unadmitted(root: &str, label: &str, text: &str, earlier_source_reject: bool) {
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", text).unwrap();
    let mut descriptors = vec![UnitSourceDescriptor::new(root, "main.ko", source)];
    let (mut names, mut env) = standard_environments();
    register_standard(&mut sources, &mut descriptors, &mut names, &mut env);
    let unit = analyze_unit_names(sources, descriptors, names).unwrap();
    let names = unit.validated_names().expect("legal negative names");
    let sources = unit.sources();
    let inputs = unit.inputs();
    let declarations = names.names().index().declarations();
    let declaration = |name: &str| {
        let [row] = declarations
            .iter()
            .filter(|row| {
                row.name() == name
                    && row.kind() == SymbolKind::Function
                    && row.name_span().source_id() == source
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique negative control declaration {name}");
        };
        row.id()
    };
    let caller = declaration("main");
    let target = declaration("id");
    let raw = check_compilation_unit_types(sources, &inputs, names, &env).unwrap();
    assert!(
        raw.diagnostics().is_empty(),
        "{root}/{label} must remain frontend-legal: {:?}",
        raw.diagnostics()
    );
    let [ingress] = raw
        .calls()
        .iter()
        .filter(|c| c.target() == UnitCallTarget::Declaration(target))
        .map(|c| c.expression())
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual negative control ingress");
    };
    let final_types = complete_compilation_unit_types(sources, &inputs, names, &env, &raw)
        .expect("legal final types")
        .to_owned_receipt();
    let (checked, special) =
        analyze_final_basic_unit_ownership(sources, &inputs, names, &env, raw, &final_types)
            .unwrap();
    assert!(special.is_none());
    let (typed, owned) = checked.into_result().expect("legal ownership product");
    assert!(
        owned.diagnostics().is_empty(),
        "{label} ownership diagnostics={:?}",
        owned.diagnostics()
    );
    let owned = owned
        .validate()
        .expect("negative control ordinary validated Unit");
    let view = lang_frontend::ownership_checking::owned_compilation_unit_view(
        sources, &inputs, names, &env, &typed, &owned,
    )
    .expect("ordinary source negative")
    .with_final_types(&final_types)
    .expect("same final type receipt");
    let admission =
        crate::ssa::unit_plan::ordinary_identity_candidate::OrdinaryIdentityAuthority::from_view(
            &view,
        )
        .expect("actual ordinary negative source index")
        .expect("ordinary legal negative");
    if earlier_source_reject {
        assert!(
            admission.source_nomination(caller, ingress).is_none(),
            "{root}/{label} original narrow source authority"
        );
    }
    let refusal =
        crate::ssa::unit_lower::orchestrate::lower_private_identity(&view, caller, ingress)
            .err()
            .expect("legal out-of-contract source cannot enter actual private native driver");
    assert_eq!(
        refusal.kind,
        LoweringErrorKind::UnsupportedNode,
        "{root}/{label}"
    );
    assert!(
        admission
            .stage(caller, ingress)
            .expect("negative is an ordinary refusal, not a planner failure")
            .is_none(),
        "{root}/{label} must not receive private real plan receipt"
    );
}

#[test]
#[ignore = "RCB05 staged real ordinary receipt additional source-boundary controls"]
fn generic_own_callable_private_plan_rejects_computed_constructor_or_different_output() {
    let original = CLI
        .split_once("const SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let explicit = original.replace(
        ORIGINAL,
        "val f: move () -> Int = id<move () -> Int>(move { d.n })",
    );
    let controls = [
        ("computed-constructor", explicit.replace("D(7)", "D(7 + 0)")),
        (
            "different-output",
            explicit.replace(r#"println("${f()} ${f()}")"#, r#"println("${f()}-${f()}")"#),
        ),
    ];
    for root in ["single", "src"] {
        for (label, text) in &controls {
            assert_ne!(&explicit, text);
            inspect_unadmitted(root, label, text, false);
        }
    }
}

fn run_native_identity(llvm: &str) {
    let directory = crate::native_tests::TestDirectory::create();
    let ir = directory.join("identity.ll");
    let executable = directory.join("identity");
    std::fs::write(&ir, llvm).unwrap();
    let mut compile = std::process::Command::new(crate::test_support::ir_clang());
    compile.arg(&ir).arg("-o").arg(&executable);
    if cfg!(target_os = "linux") {
        compile.arg("-lm");
    }
    let linked = compile.output().expect("system IR clang launches");
    assert!(linked.status.success(), "{linked:?}");
    let output = std::process::Command::new(&executable)
        .output()
        .expect("native identity runs");
    crate::native_tests::boxed_enum_tests::assert_success(&output, b"7 7\ndrop 7\ntail\n");
}
