//! Observe the independently selected original helper without rewriting its caller.
use super::{UnitSource, observe, original};
use crate::ssa::{
    model::{EntityId, EntityType, LoanKind, Origin, SsaTypeKind, TerminatorKind},
    refine::route_gate_trace,
    verify::verify_program,
};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{OwnershipBindingKind, UnitDropTarget},
    parser::{FunctionBody, FunctionForm, Item, Statement},
    type_checking::{BuiltinType, Copyability, ParameterMode, UnitTypeKind},
};

#[test]
fn original_projection_inspect_observes_empty_shared_helper_route() {
    const PATH: &str = "test/projection.ko";
    let text = original(PATH)
        .lines()
        .map(str::trim_start)
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        text,
        "package test\nclass Resource {}\nvalue class Holder(val resource: Resource)\nfun inspect(resource: Resource): Unit {}\nfun entry(own holder: Holder): Unit {\nval result = inspect(holder.resource)\n}"
    );
    for (layout, analyzed) in [
        ("memory", UnitSource::analyze(PATH, &text)),
        ("rooted", UnitSource::analyze_rooted(PATH, &text)),
    ] {
        let unit = analyzed.unwrap_or_else(|rejection| {
            panic!("{layout}: actual frontend rejected: {:?}", rejection.report)
        });
        unit.assert_frontend_clean();
        assert_eq!(
            unit.sources().source_text(unit.parsed().source_id()),
            Ok(text.as_str())
        );
        let inspect = unit.declaration("inspect", SymbolKind::Function);
        let resource = unit.declaration("Resource", SymbolKind::Classifier);
        let span = unit.declaration_span(inspect);
        assert_eq!(
            unit.sources().slice(span),
            Ok("fun inspect(resource: Resource): Unit {}")
        );
        let names = unit.names().names();
        let [source] = names.index().source_units() else {
            panic!("one original source")
        };
        let declaration = &names.index().declarations()[inspect.index()];
        assert_eq!(declaration.id(), inspect);
        assert_eq!(declaration.source_unit(), source.id());
        let ast = unit.parsed().ast();
        let item = ast.items().get(declaration.root()).unwrap();
        let Item::Function {
            extension_receiver: None,
            form:
                FunctionForm::Explicit {
                    result_source: None,
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = item.payload()
        else {
            panic!("actual ordinary block-bodied helper")
        };
        let body = ast.statements().get(*body).unwrap();
        assert!(matches!(body.payload(), Statement::Block { elements } if elements.is_empty()));
        assert_eq!(unit.sources().slice(body.span()), Ok("{}"));
        let typed = unit.types();
        let signature = typed
            .signatures()
            .declaration(inspect)
            .unwrap()
            .callable()
            .unwrap();
        let [formal] = signature.parameters() else {
            panic!("one original Shared formal")
        };
        let symbol = formal.symbol().unwrap();
        assert_eq!(formal.mode(), ParameterMode::Borrow);
        assert_eq!(symbol.source_unit(), source.id());
        assert_eq!(typed.symbol_type(symbol), Some(formal.ty()));
        assert_eq!(typed.copyability(formal.ty()), Copyability::MoveOnly);
        assert!(matches!(
            typed.types().get(formal.ty()),
            Some(UnitTypeKind::Nominal { declaration, arguments })
                if *declaration == resource && arguments.is_empty()
        ));
        assert_eq!(
            typed.types().get(signature.return_type()),
            Some(&UnitTypeKind::Builtin(BuiltinType::Unit))
        );
        let owned = unit.ownership();
        assert_eq!(
            owned.binding_kind(symbol),
            Some(OwnershipBindingKind::Shared)
        );
        assert!(
            owned
                .drops()
                .iter()
                .all(|row| row.target() != UnitDropTarget::Named(symbol))
        );
        // Entry selection is deliberate: the original caller currently fails before
        // producing a complete program. Do not infer its route from this helper-only run.
        route_gate_trace::observe_refine(&[(PATH, span.start(), span.end())], || {
            let (lowered, routes) = observe(|| unit.lower_entry(inspect));
            let (program, id) = lowered.unwrap_or_else(|error| {
                panic!("{layout}: independently selected helper rejected: {error:?}, {routes:?}")
            });
            verify_program(&program).expect("actual ordinary helper SSA");
            crate::llvm::render_verified_program(&program).expect("actual helper LLVM");
            let module = program.module(id.module()).unwrap();
            let function = module.function(id).unwrap();
            assert_eq!(function.origin, Origin::Source(span));
            let key = (function.name.clone(), span.start(), span.end());
            let observed = routes
                .iter()
                .filter_map(|(&route, rows)| rows.contains(&key).then_some(route))
                .collect::<Vec<_>>();
            let [route] = observed.as_slice() else {
                panic!("one exact completed helper route: {routes:?}")
            };
            assert_eq!(*route, "refine");
            println!("projection-inspect {layout} {span:?} helper-only route={route}");
            route_gate_trace::verify(|path, start, end| {
                assert_eq!((path, start, end), (PATH, span.start(), span.end()));
                (span, *route)
            });
            let [block] = function.blocks.as_slice() else {
                panic!("one actual empty helper block")
            };
            assert_eq!(Some(block.id), function.entry_block());
            let [incoming @ EntityId::Loan(_)] = block.parameters.as_slice() else {
                panic!("one actual incoming Shared loan")
            };
            let EntityType::Loan {
                kind: LoanKind::Shared,
                target,
            } = function.entity(*incoming).unwrap().ty
            else {
                panic!("actual callee Shared loan type")
            };
            assert!(matches!(
                module.type_kind(target),
                Some(SsaTypeKind::HeapOwner { .. })
            ));
            assert!(function.return_types.is_empty());
            assert!(function.instructions.is_empty() && block.instructions.is_empty());
            assert!(matches!(
                &block.terminator.as_ref().expect("actual normal return").kind,
                TerminatorKind::Return { values } if values.is_empty()
            ));
        });
    }
}

#[test]
fn projection_inspect_nonempty_move_of_shared_formal_stays_rejected() {
    // An effectful use of the incoming Shared formal cannot acquire ownership.
    // The empty-body route must not bypass the front end's ordinary L0133 check.
    let source = "package test\nclass Resource {}\nfun consume(own resource: Resource): Unit {}\nfun inspect(resource: Resource): Unit { consume(resource) }";
    for result in [
        UnitSource::analyze("test/projection-inspect-move.ko", source),
        UnitSource::analyze_rooted("test/projection-inspect-move.ko", source),
    ] {
        let Err(rejected) = result else {
            panic!("the Shared formal must not become an owned call argument")
        };
        assert!(
            rejected
                .report
                .diagnostics
                .iter()
                .any(|(_, diagnostic)| diagnostic.code().to_string() == "L0133"),
            "{:?}",
            rejected.report.diagnostics
        );
    }
}
