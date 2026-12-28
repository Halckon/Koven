//! First actual raw owner join evidence for the archived SPEC-1383 residuals.
//! Test-only: never publishes or clears a deferred fact.
use super::super::super::c1_raw_join_probe::{self, Phase};
use super::*;
use crate::{
    name_resolution::{ScopeKind, SymbolKind, UnitReferenceTarget, UnitSymbolId},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, OwnershipBindingKind, OwnershipDeferredReason,
        UnitClosureCaptureSource, UnitDropPoint, UnitDropTarget, UnitOwnershipDeferredFact,
    },
    parser::{Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement},
    type_checking::{
        ParameterMode, UnitAggregateProjectionReceiver, UnitCallTarget, UnitExpressionId,
        UnitStatementId, UnitTypeKind,
    },
};

const CLI: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../lang-cli/tests/native_cli/result_function_payload/residual.rs"
));

fn exact_source(name: &str, bytes: usize) -> &'static str {
    let source = CLI
        .split_once(&format!("const {name}: &str = r#\""))
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    assert_eq!(source.len(), bytes);
    source
}

fn assert_source_reference(fixture: &Fixture, expression: UnitExpressionId, symbol: UnitSymbolId) {
    let span = fixture.parsed[0]
        .ast()
        .expressions()
        .get(expression.expression())
        .unwrap()
        .span();
    let [reference] = fixture
        .names
        .names()
        .references_at(expression.source_unit(), span)
    else {
        panic!("exact actual Name reference")
    };
    assert_eq!(reference.target(), &UnitReferenceTarget::Symbol(symbol));
}

fn marker(control: UnitExpressionId) -> UnitOwnershipDeferredFact {
    UnitOwnershipDeferredFact::new(control, OwnershipDeferredReason::ResourceLifetime)
}

fn observe_root(
    fixture: &Fixture,
    parts: &Parts,
    control: UnitExpressionId,
    root: UnitSymbolId,
    before: [bool; 2],
    local_exit: Option<UnitStatementId>,
) {
    let declaration = fixture.names.names().source_units()[root.source_unit().index()]
        .resolution()
        .symbols()[root.symbol().index()]
    .span();
    with_fixture_checker(fixture, parts, false, |checker| {
        let (result, rows) =
            c1_raw_join_probe::observe(checker.parsed.source_id(), root, [control; 2], || {
                checker.run()
            });
        let actual = result.expect("ordinary raw traversal");
        println!(
            "RCB raw {control:?} root={root:?} declaration={declaration:?} rows={rows:?} actual deferred={:?} diagnostics={:?}",
            actual.deferred, checker.diagnostics
        );
        assert!(checker.diagnostics.is_empty(), "{:?}", checker.diagnostics);
        let [pre] = rows
            .iter()
            .filter(|r| r.control == Some(control) && r.phase == Phase::BeforeMerge)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual single premerge")
        };
        let [post] = rows
            .iter()
            .filter(|r| r.control == Some(control) && r.phase == Phase::AfterMerge)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual single postmerge")
        };
        assert_eq!(pre.outcomes, Some((true, true)));
        assert_eq!(post.outcomes, Some((true, true)));
        assert_eq!(pre.owners.len(), 2);
        for (owner, live) in pre.owners.iter().zip(before) {
            assert_eq!(owner.is_some(), live);
            if let Some(owner) = owner {
                assert_eq!(owner.symbol, root);
                assert_eq!(owner.declaration, declaration);
                assert_eq!(owner.origin, declaration);
                assert!(owner.indexed_generation.is_none());
            }
        }
        assert!(matches!(post.owners.as_slice(), [None]));
        let marker = marker(control);
        assert!(
            !pre.deferred.contains(&marker),
            "marker appeared before actual merge"
        );
        assert!(
            post.deferred.contains(&marker),
            "actual merge must expose first missing resource obligation"
        );
        assert!(actual.deferred.contains(&marker));
        let [last] = rows
            .iter()
            .filter(|r| r.phase == Phase::Finished)
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual finished row")
        };
        if let Some(exit) = local_exit {
            let [drop] = last.drops.as_slice() else {
                panic!("one lexical local cleanup")
            };
            assert_eq!(
                (drop.target(), drop.point(), drop.value_origin()),
                (
                    UnitDropTarget::Named(root),
                    UnitDropPoint::AfterStatement(exit),
                    declaration
                )
            );
            assert!(pre.drops.iter().any(|row| row == drop));
        } else {
            assert!(
                last.drops.is_empty(),
                "unrepresented retained root cannot claim a completed drop"
            );
        }
    });
}

#[test]
#[ignore = "RCB02 strict lexical callable receipt; physical route must still pass"]
fn rcb02_observes_active_payload_local_and_unrepresented_retained_subject() {
    let text = exact_source("TAKE", 510);
    let control_text = text
        .split_once("    when (m) {")
        .unwrap()
        .1
        .split_once("\n    println(\"tail\")")
        .unwrap()
        .0;
    let full = format!("when (m) {{{control_text}");
    for source_root in ["single", "src"] {
        let fixture = Fixture::standard_result_source("main.ko", text, source_root);
        let source = fixture.source(0);
        let ast = fixture.parsed[0].ast();
        let id = |text| UnitExpressionId::new(source, fixture.expression(0, text));
        let control = id(&full);
        let Expression::When {
            subject: Some(subject),
            entries,
            ..
        } = ast
            .expressions()
            .get(control.expression())
            .unwrap()
            .payload()
        else {
            panic!("actual subjectful when")
        };
        assert_eq!(entries.len(), 2);
        let m = fixture.local(0, "m");
        let g = fixture.local(0, "g");
        let typed = fixture.typed.types();
        assert_eq!(typed.when_closed_after(control), Some(2));
        assert_source_reference(&fixture, UnitExpressionId::new(source, *subject), m);
        let payload = id("m.success");
        let projection = typed.aggregate_projection(payload).unwrap();
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            panic!("actual active payload receiver")
        };
        assert_source_reference(&fixture, receiver, m);
        let subject_ty = typed.symbol_type(m).unwrap();
        let payload_ty = typed.symbol_type(g).unwrap();
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(subject_ty).unwrap()
        else {
            panic!("actual Result root")
        };
        assert_eq!(
            Some(*declaration),
            fixture.names.names().builtin_result_declaration()
        );
        assert_eq!(arguments.as_slice().len(), 2);
        assert_eq!(arguments[0], payload_ty);
        let nominal = typed
            .signatures()
            .declaration(*declaration)
            .unwrap()
            .nominal()
            .unwrap();
        let first = nominal.type_parameters()[0];
        assert!(nominal.enum_cases().iter().any(|case| {
            matches!(case.payloads(),[payload] if payload.symbol()==projection.field()
                && matches!(typed.types().get(payload.ty()),Some(UnitTypeKind::TypeParameter(param)) if *param==first))
        }),"actual declared success payload, not equal concrete type alone");
        assert_eq!(projection.ty(), payload_ty);
        assert_eq!(typed.expression_type(payload), Some(payload_ty));
        assert!(matches!(
            typed.types().get(payload_ty),
            Some(UnitTypeKind::Function {
                move_only: true,
                ..
            })
        ));
        assert_eq!(
            typed.is_resource_type(subject_ty),
            None,
            "unknown resource classification is lexical, not pure"
        );
        let mut calls = 0;
        for (expr, node) in ast.expressions().iter() {
            if fixture.sources.slice(node.span()) != Ok("g()") {
                continue;
            }
            let Expression::Call { callee, .. } = node.payload() else {
                panic!("actual invocation")
            };
            let call = UnitExpressionId::new(source, expr);
            assert_eq!(
                typed.call(call).unwrap().target(),
                UnitCallTarget::FunctionValue
            );
            assert_source_reference(&fixture, UnitExpressionId::new(source, *callee), g);
            calls += 1;
        }
        assert_eq!(calls, 2);
        let parts = fixture.prepublication_parts();
        observe_root(&fixture, &parts, control, m, [false, true], None);
        observe_root(
            &fixture,
            &parts,
            control,
            g,
            [false, false],
            Some(UnitStatementId::new(source, entries[0].body)),
        );
        let owned = fixture.shared();
        println!(
            "RCB02 {source_root} public deferred={:?} prepared={}",
            owned.deferred(),
            owned.deferred_when_resource(&fixture.typed).is_some()
        );
        assert!(owned.diagnostics().is_empty());
        assert!(owned.deferred().contains(&marker(control)));
        let row = owned
            .deferred_when_resource(&fixture.typed)
            .expect("exact narrow lexical callable receipt");
        assert_eq!(row.root(), m);
        assert_eq!(row.control(), control);
        assert_eq!(row.payload(), payload);
        assert_eq!(row.consumed_entry(), 0);
        assert_eq!(row.retained_entry(), 1);
        assert!(row.ordered_preceding().next().is_none());
        assert!(owned.checked_when_resource(&fixture.typed).is_some());
        assert!(owned.clone().validate().is_err(), "not ordinary authority");

        for wrong in [
            text.replace("\"g ${g()} ${g()}\"", "\"g ${g()}\""),
            text.replace("\"err ${m.error}\"", "\"err\""),
            text.replace("fun make(", "fun <T> make(")
                .replace("make(ok, D(n))", "make<Int>(ok, D(n))"),
            text.replace("fun show(", "fun <T> show(")
                .replace("show(true,", "show<Int>(true,")
                .replace("show(false,", "show<Int>(false,"),
        ] {
            let wrong = Fixture::standard_result_source("main.ko", &wrong, source_root);
            let actual = wrong.shared();
            assert!(actual.diagnostics().is_empty());
            assert!(!actual.deferred().is_empty());
            assert!(actual.deferred_when_resource(&wrong.typed).is_none());
        }
    }
}

#[test]
#[ignore = "RCB03 narrow FE ordinary returned choice; pending actual validation"]
fn rcb03_settles_actual_same_layout_owned_capture_choice_roots() {
    let text = exact_source("CHOICE", 448);
    for source_root in ["single", "src"] {
        let fixture = Fixture::standard_result_source("main.ko", text, source_root);
        let source = fixture.source(0);
        let ast = fixture.parsed[0].ast();
        let id = |text| UnitExpressionId::new(source, fixture.expression(0, text));
        let control = id("if (c) { move { a.n } } else { move { b.n } }");
        let Expression::If {
            condition,
            then_branch,
            else_branch: Some(else_branch),
            ..
        } = ast
            .expressions()
            .get(control.expression())
            .unwrap()
            .payload()
        else {
            panic!("actual authored selector")
        };
        // The separate show function also declares c. Bind all three
        // actual make formals by authored parameter marker and typed position.
        let typed = fixture.typed.types();
        let [make] = fixture
            .names
            .names()
            .index()
            .declarations()
            .iter()
            .filter(|row| {
                row.source_unit() == source
                    && row.kind() == SymbolKind::Function
                    && row.name() == "make"
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("actual authored make declaration")
        };
        let Item::Function {
            parameters,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = ast.items().get(make.root()).unwrap().payload()
        else {
            panic!("actual make body and parameters")
        };
        let body_span = ast.statements().get(*body).unwrap().span();
        let control_span = ast.expressions().get(control.expression()).unwrap().span();
        assert_eq!(body_span.source_id(), control_span.source_id());
        assert!(body_span.start() <= control_span.start() && control_span.end() <= body_span.end());
        let [pc, pa, pb] = parameters.as_slice() else {
            panic!("three authored formals")
        };
        let signature = typed
            .signatures()
            .declaration(make.id())
            .unwrap()
            .callable()
            .unwrap();
        let [fc, fa, fb] = signature.parameters() else {
            panic!("three typed formals")
        };
        assert_eq!(
            [fc.mode(), fa.mode(), fb.mode()],
            [
                ParameterMode::Borrow,
                ParameterMode::Value,
                ParameterMode::Value
            ]
        );
        let resolution = fixture.names.names().source_units()[source.index()].resolution();
        let [c, a, b] =
            [(pc, fc, "c"), (pa, fa, "a"), (pb, fb, "b")].map(|(parameter, formal, name)| {
                let NameMarker::Present(span) = parameter.name else {
                    panic!("actual formal declaration marker")
                };
                assert_eq!(fixture.sources.slice(span), Ok(name));
                let [declared] = resolution
                    .symbols()
                    .iter()
                    .filter(|row| row.kind() == SymbolKind::ValueParameter && row.span() == span)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("uniquely resolved source formal")
                };
                let symbol = UnitSymbolId::new(source, declared.id());
                assert_eq!(formal.symbol(), Some(symbol));
                symbol
            });
        assert_source_reference(&fixture, UnitExpressionId::new(source, *condition), c);
        let a_ty = typed.symbol_type(a).unwrap();
        assert_eq!(typed.symbol_type(b), Some(a_ty));
        assert_eq!(typed.is_resource_type(a_ty), Some(true));
        let parts = fixture.prepublication_parts();
        // Actual ordinary callable formals use the signature-derived binding
        // descriptor. The lambda-body mode table does not describe them.
        for (symbol, kind) in [
            (c, OwnershipBindingKind::Shared),
            (a, OwnershipBindingKind::Owned),
            (b, OwnershipBindingKind::Owned),
        ] {
            assert_eq!(typed.body_parameter_mode(symbol), None);
            let binding = parts.bindings.get(&symbol).unwrap();
            assert_eq!((binding.symbol(), binding.kind()), (symbol, kind));
            let declared = &resolution.symbols()[symbol.symbol().index()];
            let name = declared.span();
            let formal = binding.declaration_span();
            assert_eq!(formal.source_id(), name.source_id());
            assert!(formal.start() <= name.start() && name.end() <= formal.end());
        }
        let formations = [id("move { a.n }"), id("move { b.n }")];
        assert_ne!(formations[0], formations[1]);
        for (branch, formation) in [*then_branch, *else_branch].into_iter().zip(formations) {
            let Statement::ControlBody { elements } =
                ast.statements().get(branch).unwrap().payload()
            else {
                panic!("actual branch body")
            };
            let [only] = elements.as_slice() else {
                panic!("one formation in each body")
            };
            let Statement::Expression { expression } =
                ast.statements().get(*only).unwrap().payload()
            else {
                panic!("actual branch expression")
            };
            assert_eq!(UnitExpressionId::new(source, *expression), formation);
        }
        let construction = typed
            .construction(id("Ok(if (c) { move { a.n } } else { move { b.n } })"))
            .unwrap();
        let [argument] = construction.arguments() else {
            panic!("one actual Result construction payload")
        };
        assert_eq!(argument.argument(), control);
        assert_eq!(
            typed.expression_type(control),
            Some(argument.parameter_type())
        );
        assert_eq!(
            typed.expression_type(formations[0]),
            typed.expression_type(formations[1])
        );
        for (formation, root) in formations.into_iter().zip([a, b]) {
            let [capture] = parts
                .capture
                .captures
                .iter()
                .filter(|row| row.lambda() == formation)
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual capture per concrete formation")
            };
            assert_eq!(capture.source(), UnitClosureCaptureSource::Symbol(root));
            assert_eq!(capture.ty(), a_ty);
            assert_eq!(capture.mode(), ClosureCaptureMode::Owned);
            assert_eq!(capture.effect(), ClosureCaptureEffect::Move);
            assert_eq!(capture.borrow_kind(), None);
        }
        for (root, branch) in [(a, 1), (b, 0)] {
            with_fixture_checker(&fixture, &parts, false, |checker| {
                let (result, rows) = c1_raw_join_probe::observe(
                    checker.parsed.source_id(),
                    root,
                    [control; 2],
                    || checker.run(),
                );
                let actual = result.expect("ordinary raw traversal");
                assert!(checker.diagnostics.is_empty());
                let [pre] = rows
                    .iter()
                    .filter(|r| r.control == Some(control) && r.phase == Phase::BeforeMerge)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("actual single premerge")
                };
                let [post] = rows
                    .iter()
                    .filter(|r| r.control == Some(control) && r.phase == Phase::AfterMerge)
                    .collect::<Vec<_>>()[..]
                else {
                    panic!("actual single merge")
                };
                assert_eq!(pre.outcomes, Some((true, true)));
                assert_eq!(pre.owners.len(), 2);
                assert!(pre.owners[1 - branch].is_none());
                let retained = pre.owners[branch]
                    .as_ref()
                    .expect("actual original survivor");
                assert_eq!(retained.symbol, root);
                assert!(matches!(post.owners.as_slice(), [None]));
                assert!(
                    !pre.deferred.contains(&marker(control)),
                    "premature deferred: {pre:?}"
                );
                assert!(
                    !actual.deferred.contains(&marker(control)),
                    "actual merge failed: pre={pre:?} post={post:?} deferred={:?}",
                    actual.deferred
                );
                let [drop] = post.drops.as_slice() else {
                    panic!("single actual opposite edge cleanup")
                };
                assert_eq!(drop.target(), UnitDropTarget::Named(root));
                assert_eq!(drop.point(), UnitDropPoint::BranchExit { control, branch });
                assert_eq!(drop.value_origin(), retained.origin);
                println!("RCB03 {source_root} root={root:?} actual drop={drop:?}");
            });
        }
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty());
        assert!(!owned.deferred().contains(&marker(control)));
        for (root, branch) in [(a, 1), (b, 0)] {
            let [row] = owned
                .drops()
                .iter()
                .filter(|row| row.target() == UnitDropTarget::Named(root))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one published Drop for unchosen root")
            };
            assert_eq!(row.point(), UnitDropPoint::BranchExit { control, branch });
        }
        assert!(owned.clone().validate().is_ok());
    }
}

#[test]
#[ignore = "RCB03 narrow selector exclusion; pending actual validation"]
fn rcb03_negated_selector_keeps_unsealed_capture_choice_deferred() {
    let text = exact_source("CHOICE", 448);
    let old = "if (c) { move { a.n } } else { move { b.n } }";
    let neighbor = "if (!c) { move { a.n } } else { move { b.n } }";
    assert_eq!(text.matches(old).count(), 1);
    let text = text.replacen(old, neighbor, 1);
    for source_root in ["single", "src"] {
        let fixture = Fixture::standard_result_source("main.ko", &text, source_root);
        let control = UnitExpressionId::new(fixture.source(0), fixture.expression(0, neighbor));
        let owned = fixture.shared();
        assert!(owned.diagnostics().is_empty());
        assert!(owned.deferred().contains(&marker(control)));
        assert!(owned.drops().iter().all(|row|
            !matches!(row.point(), UnitDropPoint::BranchExit { control: actual, .. } if actual == control)));
        assert!(owned.clone().validate().is_err());
    }
}

#[test]
#[ignore = "RCB03 exact current file-scope function exclusion; pending actual validation"]
fn rcb03_member_and_companion_do_not_nominate_file_scope_cleanup() {
    let original = exact_source("CHOICE", 448);
    let function = "fun make(c: Boolean, own a: D, own b: D)";
    let next = "\n}\nfun show(c: Boolean): Unit {";
    let call = "val m = make(c, D(1), D(2))";
    let control_text = "if (c) { move { a.n } } else { move { b.n } }";
    for (scope_kind, opening, closing, use_call) in [
        (
            ScopeKind::Companion,
            "class Factory { companion {",
            "} }",
            "val m = Factory.make(c, D(1), D(2))",
        ),
        (
            ScopeKind::Classifier,
            "class Factory {",
            "}",
            "val factory = Factory()\n    val m = factory.make(c, D(1), D(2))",
        ),
    ] {
        assert_eq!(original.matches(function).count(), 1);
        assert_eq!(original.matches(next).count(), 1);
        assert_eq!(original.matches(call).count(), 1);
        let text = original
            .replacen(function, &format!("{opening}\n{function}"), 1)
            .replacen(
                next,
                &format!("\n}} {closing}\nfun show(c: Boolean): Unit {{"),
                1,
            )
            .replacen(call, use_call, 1);
        for source_root in ["single", "src"] {
            let fixture = Fixture::standard_result_source("main.ko", &text, source_root);
            let source = fixture.source(0);
            let resolution = fixture.names.names().source_units()[source.index()].resolution();
            let [function] = resolution
                .symbols()
                .iter()
                .filter(|row| {
                    row.kind() == SymbolKind::Function
                        && fixture.sources.slice(row.span()) == Ok("make")
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual authored member function");
            };
            let scope = &resolution.scopes()[function.scope().index()];
            assert_eq!(scope.id(), function.scope());
            assert_eq!(scope.kind(), scope_kind);
            let control = UnitExpressionId::new(source, fixture.expression(0, control_text));
            let owned = fixture.shared();
            assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            assert!(owned.deferred().contains(&marker(control)));
            assert!(owned.drops().iter().all(|row|
                !matches!(row.point(), UnitDropPoint::BranchExit { control: actual, .. } if actual == control)));
            assert!(owned.clone().validate().is_err());
        }
    }
}
