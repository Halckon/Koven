//! Dormant test-only source seal, not a runtime layout or admission grant.
use super::*;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{ScopeKind, SymbolKind, UnitSymbolId},
    ownership_checking::UnitDropPoint,
    parser::{
        ClassifierKind, Expression, FunctionBody, FunctionForm, Item, NameMarker, Statement,
        StringPart, VariableKind,
    },
    type_checking::{NominalKind, UnitAggregateProjectionKind, UnitStatementId, UnitTypeId},
};

#[derive(Debug, PartialEq, Eq)]
struct SourceAuthority {
    caller: DeclarationId,
    captured: UnitSymbolId,
    resource_ctor: UnitExpressionId,
    holder: UnitSymbolId,
    holder_type: UnitTypeId,
    holder_declaration: DeclarationId,
    field: UnitSymbolId,
    formation: UnitExpressionId,
    constructor: UnitExpressionId,
    projection: UnitExpressionId,
    invoke: UnitExpressionId,
    lexical_exit: UnitStatementId,
}

fn authenticate(
    parsed: &ParsedFile,
    names: &ValidatedCompilationUnitNames,
    types: &ValidatedCompilationUnitTypes,
    ownership: &ValidatedCompilationUnitOwnership,
    caller: DeclarationId,
) -> Option<SourceAuthority> {
    let (typed, owned) = (types.types(), ownership.ownership());
    let index = names.names().index();
    let caller_decl = index.declarations().get(caller.index())?;
    let source = caller_decl.source_unit();
    let roster = index.source_units().get(source.index())?;
    let names_row = names.names().source_units().get(source.index())?;
    if roster.id() != source
        || roster.source_id() != parsed.source_id()
        || names_row.source_unit() != source
        || caller_decl.id() != caller
    {
        return None;
    }
    let ast = parsed.ast();
    let resolution = names_row.resolution();
    let qual = |id: ExpressionId| UnitExpressionId::new(source, id);
    let expr = |id: ExpressionId| ast.expressions().get(id).ok();
    let record = |symbol: UnitSymbolId| {
        (symbol.source_unit() == source).then_some(())?;
        let row = resolution.symbols().get(symbol.symbol().index())?;
        (row.id() == symbol.symbol() && !row.is_synthetic()).then_some(row)
    };
    let top_level = |id: DeclarationId, kind: SymbolKind| {
        let row = index.declarations().get(id.index())?;
        if row.id() != id || row.source_unit() != source || row.kind() != kind {
            return None;
        }
        let symbol = record(names.names().declaration_symbol(id)?)?;
        let scope = resolution.scopes().get(symbol.scope().index())?;
        (symbol.kind() == kind
            && symbol.span() == row.name_span()
            && scope.kind() == ScopeKind::File
            && scope.parent().is_none())
        .then_some(row)
    };
    let reference = |id: ExpressionId| {
        let node = expr(id)?;
        if !matches!(node.payload(), Expression::Name) {
            return None;
        }
        let [reference] = names.names().references_at(source, node.span()) else {
            return None;
        };
        let UnitReferenceTarget::Symbol(symbol) = *reference.target() else {
            return None;
        };
        (record(symbol)?.kind() == SymbolKind::Variable).then_some(symbol)
    };
    let Item::Function {
        extension_receiver: None,
        type_parameters,
        parameters,
        form,
        ..
    } = ast
        .items()
        .get(top_level(caller, SymbolKind::Function)?.root())
        .ok()?
        .payload()
    else {
        return None;
    };
    if !type_parameters.is_empty() || !parameters.is_empty() {
        return None;
    }
    let body = match form {
        FunctionForm::ImplicitUnitBlock(body)
        | FunctionForm::Explicit {
            body: FunctionBody::Block(body),
            ..
        } => *body,
        _ => return None,
    };
    let Statement::Block { elements } = ast.statements().get(body).ok()?.payload() else {
        return None;
    };
    let [capture_stmt, holder_stmt, read_stmt, tail_stmt] = elements.as_slice() else {
        return None;
    };
    let local = |stmt: StatementId| {
        let Statement::LocalVariable { declaration } = ast.statements().get(stmt).ok()?.payload()
        else {
            return None;
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(marker),
            initializer,
            ..
        } = ast.items().get(*declaration).ok()?.payload()
        else {
            return None;
        };
        let [symbol] = resolution
            .symbols()
            .iter()
            .filter(|row| {
                !row.is_synthetic() && row.kind() == SymbolKind::Variable && row.span() == *marker
            })
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let symbol = UnitSymbolId::new(source, symbol.id());
        owned
            .formed_owned_locals()
            .contains(&symbol)
            .then_some((symbol, qual(*initializer)))
    };
    let int = typed.types().builtin(BuiltinType::Int)?;
    let unit = typed.types().builtin(BuiltinType::Unit)?;
    let signature = typed.signatures().declaration(caller)?.callable()?;
    if signature.return_type() != unit || signature.receiver().is_some() {
        return None;
    }
    let (captured, resource_ctor) = local(*capture_stmt)?;
    let (holder, constructor) = local(*holder_stmt)?;
    if captured == holder {
        return None;
    }

    let construction = |id: UnitExpressionId| {
        let [row] = typed
            .constructions()
            .iter()
            .filter(|row| row.expression() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let UnitConstructionTarget::Nominal(decl) = row.target() else {
            return None;
        };
        let Item::Classifier(classifier) = ast
            .items()
            .get(top_level(decl, SymbolKind::Classifier)?.root())
            .ok()?
            .payload()
        else {
            return None;
        };
        if !matches!(classifier.kind, ClassifierKind::Class { .. })
            || !classifier.type_parameters.is_empty()
            || !classifier.supertypes.is_empty()
        {
            return None;
        }
        let [syntax_field] = classifier.primary_constructor.as_ref()?.fields.as_slice() else {
            return None;
        };
        let NameMarker::Present(marker) = syntax_field.name else {
            return None;
        };
        let nominal = typed.signatures().declaration(decl)?.nominal()?;
        let [field] = nominal.fields() else {
            return None;
        };
        if syntax_field.kind != VariableKind::Val
            || nominal.kind() != NominalKind::Class
            || !nominal.type_parameters().is_empty()
            || !nominal.members().is_empty()
            || !nominal.companion_members().is_empty()
            || record(field.symbol())?.kind() != SymbolKind::Field
            || record(field.symbol())?.span() != marker
        {
            return None;
        }
        let Expression::Call { arguments, .. } = expr(id.expression())?.payload() else {
            return None;
        };
        let [argument] = arguments.as_slice() else {
            return None;
        };
        let [actual] = row.arguments() else {
            return None;
        };
        if argument.named_prefix.is_some()
            || argument.mode_marker.is_some()
            || actual.argument() != qual(argument.value)
            || actual.parameter_type() != field.ty()
            || actual.parameter_symbol() != Some(field.symbol())
            || (actual.parameter_index(), actual.evaluation_index()) != (0, 0)
            || typed.expression_type(id) != Some(row.result_type())
        {
            return None;
        }
        let [plan] = owned
            .construction_plans()
            .iter()
            .filter(|p| p.construction() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        let [delivery] = plan.deliveries() else {
            return None;
        };
        let obligation = plan.root_obligation()?;
        if plan.target() != row.target()
            || plan.terminating_operand().is_some()
            || delivery.argument() != actual.argument()
            || delivery.parameter_symbol() != Some(field.symbol())
            || (delivery.parameter_index(), delivery.evaluation_index()) != (0, 0)
            || obligation.kind() != ConstructionRootKind::HeapOwner
            || obligation.result_type() != row.result_type()
        {
            return None;
        }
        Some((
            row,
            decl,
            nominal,
            field,
            actual.argument(),
            delivery.kind(),
        ))
    };
    let (resource, resource_decl, resource_sig, resource_field, seed, _) =
        construction(resource_ctor)?;
    if resource_field.ty() != int
        || resource_sig.deinit().is_none()
        || typed.symbol_type(captured) != Some(resource.result_type())
        || typed.is_resource_type(resource.result_type()) != Some(true)
        || !matches!(
            expr(seed.expression())?.payload(),
            Expression::Literal(lang_frontend::parser::LiteralKind::Integer(
                lang_frontend::parser::IntegerLiteralKind::Unsuffixed
            ))
        )
    {
        return None;
    }
    let (storage, holder_declaration, holder_sig, field, formation, delivery) =
        construction(constructor)?;
    if resource_decl == holder_declaration
        || holder_sig.deinit().is_some()
        || typed.symbol_type(holder) != Some(storage.result_type())
        // The actual move-only function field is statically unknown; the capture
        // and actual lexical retirement below establish this fixture's custody.
        || typed.is_resource_type(storage.result_type()).is_some()
        || delivery != ConstructionDeliveryKind::DeliverTemporary
        || !matches!(typed.types().get(field.ty()), Some(UnitTypeKind::Function{move_only:true,parameters,return_type})
            if parameters.is_empty() && *return_type==int)
        || typed.expression_type(formation) != Some(field.ty())
    {
        return None;
    }
    let [sole] = typed
        .constructions()
        .iter()
        .filter(|row| row.target() == storage.target())
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    if sole.expression() != constructor {
        return None;
    }

    let Expression::Lambda {
        move_span: Some(_),
        parameters,
        body: lambda_body,
        ..
    } = expr(formation.expression())?.payload()
    else {
        return None;
    };
    if !parameters.is_empty() {
        return None;
    }
    let Statement::LambdaBody { elements } = ast.statements().get(*lambda_body).ok()?.payload()
    else {
        return None;
    };
    let [stmt] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression: member } = ast.statements().get(*stmt).ok()?.payload()
    else {
        return None;
    };
    let Expression::Member {
        receiver: capture_read,
        safe: false,
        ..
    } = expr(*member)?.payload()
    else {
        return None;
    };
    let projection = |id| {
        let [row] = typed
            .aggregate_projections()
            .iter()
            .filter(|row| row.expression() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        (row.kind() == UnitAggregateProjectionKind::Field).then_some(row)
    };
    let read_capture = projection(qual(*member))?;
    let [capture] = owned.captures_of(formation).collect::<Vec<_>>()[..] else {
        return None;
    };
    if reference(*capture_read) != Some(captured)
        || read_capture.receiver()
            != UnitAggregateProjectionReceiver::Expression(qual(*capture_read))
        || read_capture.field() != resource_field.symbol()
        || read_capture.ty() != int
        || capture.source() != UnitClosureCaptureSource::Symbol(captured)
        || capture.mode() != ClosureCaptureMode::Owned
        || capture.effect() != ClosureCaptureEffect::Move
        || capture.borrow_kind().is_some()
        || capture.ty() != resource.result_type()
        || capture.reference_span() != expr(*capture_read)?.span()
        || !owned.lambda_was_entered(formation)
        || owned.closure(formation).is_none()
    {
        return None;
    }

    let call = |id| {
        let [row] = typed
            .calls()
            .iter()
            .filter(|r| r.expression() == id)
            .collect::<Vec<_>>()[..]
        else {
            return None;
        };
        (!row.aborts() && owned.call_may_dispatch(id) == Some(true)).then_some(row)
    };
    let print = |stmt| {
        let Statement::Expression { expression } = ast.statements().get(stmt).ok()?.payload()
        else {
            return None;
        };
        if !call(qual(*expression))?.prints_line() {
            return None;
        }
        let Expression::Call { arguments, .. } = expr(*expression)?.payload() else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        let Expression::String { parts } = expr(arg.value)?.payload() else {
            return None;
        };
        Some(parts.as_slice())
    };
    let [
        StringPart::Interpolation {
            expression: invoke, ..
        },
    ] = print(*read_stmt)?
    else {
        return None;
    };
    if !matches!(print(*tail_stmt)?, [StringPart::Text(_)]) {
        return None;
    }
    let Expression::Call {
        callee, arguments, ..
    } = expr(*invoke)?.payload()
    else {
        return None;
    };
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = expr(*callee)?.payload()
    else {
        return None;
    };
    let invocation = call(qual(*invoke))?;
    let read = projection(qual(*callee))?;
    if !arguments.is_empty()
        || !invocation.arguments().is_empty()
        || invocation.target() != UnitCallTarget::FunctionValue
        || invocation.return_type() != int
        || reference(*receiver) != Some(holder)
        || read.field() != field.symbol()
        || read.ty() != field.ty()
        || read.receiver() != UnitAggregateProjectionReceiver::Expression(qual(*receiver))
    {
        return None;
    }
    if owned
        .drops()
        .iter()
        .any(|r| r.target() == UnitDropTarget::Named(captured))
    {
        return None;
    }
    let [drop] = owned
        .drops()
        .iter()
        .filter(|r| r.target() == UnitDropTarget::Named(holder))
        .collect::<Vec<_>>()[..]
    else {
        return None;
    };
    let lexical_exit = UnitStatementId::new(source, body);
    if drop.is_conditional_temporary()
        || drop.point() != UnitDropPoint::AfterStatement(lexical_exit)
    {
        return None;
    }

    Some(SourceAuthority {
        caller,
        captured,
        resource_ctor,
        holder,
        holder_type: storage.result_type(),
        holder_declaration,
        field: field.symbol(),
        formation,
        constructor,
        projection: qual(*callee),
        invoke: qual(*invoke),
        lexical_exit,
    })
}

#[test]
#[ignore = "RCB08 dormant source seal, not ordinary plan/lowering support"]
fn rcb08_direct_owned_field_sealed_source_authority() {
    let repeated = SOURCE.replace(
        "    println(\"tail\")",
        "    println(\"extra\")\n    println(\"tail\")",
    );
    assert_ne!(repeated, SOURCE);
    for rooted in [false, true] {
        for (source_text, admitted) in [(SOURCE, true), (&repeated, false)] {
            let mut sources = SourceMap::new();
            let (source, file) = parsed(&mut sources, "rcb08.ko", source_text);
            let inputs = [if rooted {
                SourceUnitInput::new("root", "rcb08.ko", source, &file)
            } else {
                SourceUnitInput::memory_document(source, &file)
            }];
            let (ne, te) = standard_environments();
            let (names, typed, owned) = analyze(&sources, &inputs, &ne, &te);
            let entry = declaration(&names, "main");
            let authority = authenticate(&file, &names, &typed, &owned, entry);
            println!("RCB08 sealed rooted={rooted} admitted={admitted}: {authority:?}");
            assert_eq!(authority.is_some(), admitted);
            if let Some(seal) = authority {
                assert_eq!(seal.caller, entry);
                let source_unit = names.names().index().source_units()[0].id();
                let text = |id: UnitExpressionId| {
                    assert_eq!(id.source_unit(), source_unit);
                    sources
                        .slice(
                            file.ast()
                                .expressions()
                                .get(id.expression())
                                .unwrap()
                                .span(),
                        )
                        .unwrap()
                };
                assert_eq!(text(seal.resource_ctor), "D(7)");
                assert_eq!(text(seal.constructor), "Stored(move { d.n })");
                assert_eq!(text(seal.formation), "move { d.n }");
                assert_eq!(text(seal.projection), "holder.callback");
                assert_eq!(text(seal.invoke), "holder.callback()");
                let stored = declaration(&names, "Stored");
                assert_eq!(seal.holder_declaration, stored);
                let signature = typed
                    .types()
                    .signatures()
                    .declaration(stored)
                    .unwrap()
                    .nominal()
                    .unwrap();
                assert_eq!(seal.field, signature.fields()[0].symbol());
                assert_eq!(
                    seal.holder_type,
                    typed
                        .types()
                        .construction(seal.constructor)
                        .unwrap()
                        .result_type()
                );
                assert_eq!(typed.types().is_resource_type(seal.holder_type), None);
                println!(
                    "RCB08 holder static resource classification is unknown; concrete capture and lexical retirement separately proved"
                );
                let resolution = names.names().source_units()[source_unit.index()].resolution();
                let symbol_text = |id: UnitSymbolId| {
                    assert_eq!(id.source_unit(), source_unit);
                    sources
                        .slice(resolution.symbols()[id.symbol().index()].span())
                        .unwrap()
                };
                assert_eq!(symbol_text(seal.captured), "d");
                assert_eq!(symbol_text(seal.holder), "holder");
                assert_eq!(seal.lexical_exit.source_unit(), source_unit);
                assert!(
                    owned
                        .ownership()
                        .drops()
                        .iter()
                        .any(|row| row.target() == UnitDropTarget::Named(seal.holder)
                            && row.point() == UnitDropPoint::AfterStatement(seal.lexical_exit))
                );
            }
        }
    }
}

#[test]
#[ignore = "RCB08 dormant actual callable and resource reachability, not ordinary plan support"]
fn rcb08_direct_owned_field_private_resource_reachability() {
    use crate::ssa::{
        lowering_support::callable_instances::CallableKey,
        unit_plan::{
            UnitFunctionInstanceKey,
            direct_owned_field::{Request, probe},
        },
    };
    for rooted in [false, true] {
        let mut sources = SourceMap::new();
        let (source, file) = parsed(&mut sources, "rcb08-plan.ko", SOURCE);
        let inputs = [if rooted {
            SourceUnitInput::new("root", "rcb08-plan.ko", source, &file)
        } else {
            SourceUnitInput::memory_document(source, &file)
        }];
        let (ne, te) = standard_environments();
        let (names, typed, owned) = analyze(&sources, &inputs, &ne, &te);
        let view = owned_compilation_unit_view(&sources, &inputs, &names, &te, &typed, &owned)
            .expect("genuine ordinary validated Unit");
        let caller = declaration(&names, "main");
        let seal = authenticate(&file, &names, &typed, &owned, caller)
            .expect("exact authored source seal");
        let request_for = |seal: &SourceAuthority| Request {
            caller: seal.caller,
            captured: seal.captured,
            resource_ctor: seal.resource_ctor,
            holder: seal.holder,
            holder_type: seal.holder_type,
            holder_declaration: seal.holder_declaration,
            field: seal.field,
            formation: seal.formation,
            constructor: seal.constructor,
            projection: seal.projection,
            invoke: seal.invoke,
            lexical_exit: seal.lexical_exit,
        };
        let request = request_for(&seal);
        let receipt =
            probe(&view, request).expect("actual dormant callable token and deinit reachability");
        println!("RCB08 private reachability rooted={rooted}: {receipt:?}");
        assert_eq!(receipt.source, request);
        assert_eq!(
            receipt.partial_plan.source(receipt.owner),
            Some(&UnitFunctionInstanceKey::for_entry(caller))
        );
        assert_eq!(
            receipt.partial_plan.callable(receipt.callable),
            Some(&CallableKey::Lambda {
                owner: receipt.owner,
                expression: seal.formation
            })
        );
        assert_eq!(
            receipt.deinit.deinit_owner(),
            Some(declaration(&names, "D"))
        );
        assert_eq!(
            Some(receipt.capture_type),
            typed.types().symbol_type(seal.captured)
        );
        assert!(
            probe(
                &view,
                Request {
                    formation: seal.projection,
                    ..request
                }
            )
            .is_err()
        );
        assert!(
            probe(
                &view,
                Request {
                    field: seal.captured,
                    ..request
                }
            )
            .is_err()
        );
        assert!(
            probe(
                &view,
                Request {
                    holder: seal.captured,
                    ..request
                }
            )
            .is_err()
        );
        // Discriminating resource-only decoy: the same sole Stored constructor
        // remains, so the forged D initializer cannot fail merely because the
        // existing single-storage-formation guard rejected the whole Unit.
        let resource_decoy = format!(
            "{SOURCE}{}",
            r#"fun decoy(): Unit {
    val other = D(8)
}
"#
        );
        let mut resource_sources = SourceMap::new();
        let (resource_id, resource_file) = parsed(
            &mut resource_sources,
            "rcb08-resource-decoy.ko",
            &resource_decoy,
        );
        let resource_inputs = [if rooted {
            SourceUnitInput::new(
                "root",
                "rcb08-resource-decoy.ko",
                resource_id,
                &resource_file,
            )
        } else {
            SourceUnitInput::memory_document(resource_id, &resource_file)
        }];
        let (rn, rt, ro) = analyze(&resource_sources, &resource_inputs, &ne, &te);
        let resource_view =
            owned_compilation_unit_view(&resource_sources, &resource_inputs, &rn, &te, &rt, &ro)
                .expect("actual ordinary Unit with unrelated same-type resource");
        let main = authenticate(&resource_file, &rn, &rt, &ro, declaration(&rn, "main"))
            .expect("sole Stored source seal remains valid");
        let unit = rn.names().index().source_units()[0].id();
        let [other] = resource_file
            .ast()
            .expressions()
            .iter()
            .filter_map(|(id, row)| {
                (resource_sources.slice(row.span()) == Ok("D(8)"))
                    .then_some(UnitExpressionId::new(unit, id))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one real unrelated D construction");
        };
        assert_ne!(other, main.resource_ctor);
        assert_eq!(
            rt.types().construction(other).unwrap().result_type(),
            rt.types()
                .construction(main.resource_ctor)
                .unwrap()
                .result_type()
        );
        let control = request_for(&main);
        assert_eq!(
            probe(&resource_view, control)
                .expect("same valid main receipt with unrelated D constructor")
                .source,
            control
        );
        assert!(
            probe(
                &resource_view,
                Request {
                    resource_ctor: other,
                    ..control
                }
            )
            .is_err(),
            "sole Stored remains: the lexical binding must reject the same-type wrong resource initializer"
        );

        // Another real, legal ordinary same-type construction and stored
        // owner, with its own formation and drop. No synthetic fake row.
        let decoys = format!(
            "{SOURCE}{}",
            r#"fun decoy(): Unit {
    val other = D(8)
    val second = Stored(move { other.n })
    println("${second.callback()}")
    println("tail")
}
"#
        );
        let mut decoy_sources = SourceMap::new();
        let (decoy_id, decoy_file) = parsed(&mut decoy_sources, "rcb08-decoy.ko", &decoys);
        let decoy_inputs = [if rooted {
            SourceUnitInput::new("root", "rcb08-decoy.ko", decoy_id, &decoy_file)
        } else {
            SourceUnitInput::memory_document(decoy_id, &decoy_file)
        }];
        let (dn, dt, do_) = analyze(&decoy_sources, &decoy_inputs, &ne, &te);
        let decoy_view =
            owned_compilation_unit_view(&decoy_sources, &decoy_inputs, &dn, &te, &dt, &do_)
                .expect("both real ordinary owners");
        // This two-construction Unit is deliberately outside the source seal:
        // recover identities from actual typed/source rows, NOT by weakening it.
        assert!(authenticate(&decoy_file, &dn, &dt, &do_, declaration(&dn, "main")).is_none());
        let unit = dn.names().index().source_units()[0].id();
        let locate = |text| {
            let [id] = decoy_file
                .ast()
                .expressions()
                .iter()
                .filter_map(|(id, row)| {
                    (decoy_sources.slice(row.span()) == Ok(text))
                        .then_some(UnitExpressionId::new(unit, id))
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("one actual decoy expression {text}");
            };
            id
        };
        let holder_for = |text| {
            let id = locate(text);
            let span = decoy_file
                .ast()
                .expressions()
                .get(id.expression())
                .unwrap()
                .span();
            let [reference] = dn.names().references_at(unit, span) else {
                panic!("one actual holder reference");
            };
            let UnitReferenceTarget::Symbol(holder) = *reference.target() else {
                panic!("actual holder symbol");
            };
            holder
        };
        let main_ctor = locate("Stored(move { d.n })");
        let main_resource = locate("D(7)");
        let decoy_ctor = locate("Stored(move { other.n })");
        let decoy_resource = locate("D(8)");
        let main_holder = holder_for("holder");
        let decoy_holder = holder_for("second");
        let main = declaration(&dn, "main");
        let decoy = declaration(&dn, "decoy");
        let main_row = &dn.names().index().declarations()[main.index()];
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(body),
                    ..
                },
            ..
        } = decoy_file
            .ast()
            .items()
            .get(main_row.root())
            .unwrap()
            .payload()
        else {
            panic!("actual main block");
        };
        let constructor = dt.types().construction(main_ctor).unwrap();
        let other_constructor = dt.types().construction(decoy_ctor).unwrap();
        let [actual] = constructor.arguments() else {
            panic!("actual sole field");
        };
        let formation = actual.argument();
        let [capture] = do_.ownership().captures_of(formation).collect::<Vec<_>>()[..] else {
            panic!("actual sole capture");
        };
        let UnitClosureCaptureSource::Symbol(captured) = capture.source() else {
            panic!("actual named capture");
        };
        let UnitConstructionTarget::Nominal(holder_declaration) = constructor.target() else {
            panic!("actual holder nominal");
        };
        let main_request = Request {
            caller: main,
            captured,
            resource_ctor: main_resource,
            holder: main_holder,
            holder_type: constructor.result_type(),
            holder_declaration,
            field: actual.parameter_symbol().unwrap(),
            formation,
            constructor: main_ctor,
            projection: locate("holder.callback"),
            invoke: locate("holder.callback()"),
            lexical_exit: UnitStatementId::new(unit, *body),
        };
        assert_ne!(main_resource, decoy_resource);
        assert_ne!(main_ctor, decoy_ctor);
        assert_ne!(main_holder, decoy_holder);
        assert_eq!(
            dt.types()
                .construction(main_resource)
                .unwrap()
                .result_type(),
            dt.types()
                .construction(decoy_resource)
                .unwrap()
                .result_type()
        );
        assert_eq!(constructor.result_type(), other_constructor.result_type());
        assert_eq!(
            dt.types().symbol_type(main_holder),
            dt.types().symbol_type(decoy_holder)
        );
        for forged in [
            Request {
                resource_ctor: decoy_resource,
                ..main_request
            },
            Request {
                constructor: decoy_ctor,
                ..main_request
            },
            Request {
                holder: decoy_holder,
                ..main_request
            },
            Request {
                caller: decoy,
                ..main_request
            },
        ] {
            assert!(
                probe(&decoy_view, forged).is_err(),
                "same-type source decoy cannot authorize this caller: {forged:?}"
            );
        }
        assert!(crate::ssa::unit_plan::direct_owned_field::nominate(&decoy_view, main).is_none());
        assert!(crate::ssa::unit_plan::direct_owned_field::nominate(&decoy_view, decoy).is_none());
        let ordinary = plan_unit_instances(&sources, &inputs, &names, &te, &typed, &owned, caller);
        assert_ordinary_boundary(view, &te, request, ordinary.expect("fact-only plan"));
    }
}

// The private probe is still independent: its receipt cannot leak into the
// legacy facts-only plan. The approved ordinary route instead nominates from
// the same validated source and carries its own final type receipt.
fn assert_ordinary_boundary(
    view: lang_frontend::ownership_checking::OwnedCompilationUnitView<'_, '_>,
    environment: &TypeEnvironment,
    request: crate::ssa::unit_plan::direct_owned_field::Request,
    facts_only: UnitInstancePlan,
) {
    use crate::ssa::unit_plan::direct_owned_field::{complete_plan, nominate, ordinary_plan};
    assert!(!view.has_final_type_receipt());
    assert!(
        facts_only
            .callable_plan()
            .direct_owned_field_probe()
            .is_none()
    );
    let private = complete_plan(&view, request).expect("independent private exact-source plan");
    let final_types = lang_frontend::type_checking::complete_compilation_unit_types(
        view.sources(),
        view.inputs(),
        view.names(),
        environment,
        view.types(),
    )
    .expect("genuine final type receipt")
    .to_owned_receipt();
    let view = view.with_final_types(&final_types).expect("same analysis");
    let authority = nominate(&view, request.caller).expect("exact approved ordinary nomination");
    let ordinary = ordinary_plan(&view, authority).expect("ordinary exact-source plan");
    let fact = ordinary
        .callable_plan()
        .direct_owned_field_probe()
        .expect("ordinary concrete field receipt");
    assert_eq!(fact.source, request);
    assert_eq!(
        ordinary, private.plan,
        "ordinary and independent authenticated plans agree"
    );
}

mod declared_layout;
