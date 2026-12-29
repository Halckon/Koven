use super::*;

fn source() -> String {
    const PENDING: &str = include_str!(
        "../../../../../../../../../../conformance/refine-extended/pending/lp01_three_same_round_roots.ko"
    );
    let inside = "        val older = Guard(\"older ${i}\")\n";
    let header = "    while (i < 4) {\n";
    let after = "    println(\"done\")\n";
    for fragment in [inside, header, after, "i >= 3"] {
        assert_eq!(PENDING.matches(fragment).count(), 1);
    }
    PENDING
        .replace(inside, "")
        .replace(
            header,
            &format!("    val older = Guard(\"older ${{i}}\")\n{header}"),
        )
        .replace(after, &format!("    show(older)\n{after}"))
        .replace("i >= 3", "i == 3")
}

pub(super) fn an_outer_owner_is_not_a_third_same_round_resource() {
    let source = source();
    assert_eq!(source.matches("continue").count(), 1);
    for keyword in ["continue", "break", "return"] {
        let alternate = source.replacen("continue", keyword, 1);
        for rooted in [false, true] {
            assert_outer_not_same_round(&alternate, keyword, rooted);
        }
    }
}

fn assert_outer_not_same_round(source: &str, keyword: &str, rooted: bool) {
    let fixture = Fixture::standard_source("lp01-outer-owner.ko", source, rooted);
    let older = fixture.local(0, "older");
    let formation = fixture.expression(0, r#"Guard("older ${i}")"#);
    let unit_formation = UnitExpressionId::new(fixture.source(0), formation);
    let typed = fixture.typed.types();
    let resource = typed
        .construction(unit_formation)
        .expect("the authored outer initializer constructs a resource")
        .result_type();
    assert_eq!(typed.symbol_type(older), Some(resource));
    assert_eq!(typed.is_resource_type(resource), Some(true));
    let ast = fixture.parsed[0].ast();
    let resolution = fixture.names.names().source_units()[older.source_unit().index()].resolution();
    let marker = resolution.symbols()[older.symbol().index()].span();
    let mut outer_blocks = ast.statements().iter().filter_map(|(_, block)| {
        let Statement::Block { elements } = block.payload() else {
            return None;
        };
        elements.windows(3).find_map(|triple| {
            let [first, second, third] = <[_; 3]>::try_from(triple).ok()?;
            let Statement::LocalVariable { declaration } =
                ast.statements().get(first).ok()?.payload()
            else {
                return None;
            };
            let Item::Variable {
                name: crate::parser::NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).ok()?.payload()
            else {
                return None;
            };
            let Statement::Expression { expression } = ast.statements().get(third).ok()?.payload()
            else {
                return None;
            };
            (*name == marker
                && *initializer == formation
                && matches!(
                    ast.statements().get(second).ok()?.payload(),
                    Statement::While { .. }
                )
                && *expression == fixture.expression(0, "show(older)"))
            .then_some(())
        })
    });
    assert_eq!(outer_blocks.next(), Some(()));
    assert!(outer_blocks.next().is_none());

    let inputs = fixture.inputs();
    let final_types = crate::type_checking::complete_compilation_unit_types(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        typed,
    )
    .unwrap()
    .to_owned_receipt();
    THREE_ROOT_CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
    let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        &fixture.typed,
        &final_types,
    )
    .unwrap();
    let rows = THREE_ROOT_CAPTURE.with(|slot| slot.replace(None).unwrap());
    if matches!(keyword, "continue" | "break") {
        println!(
            "LP-X04 original rooted={rooted} actual deferred={:?} diagnostics={:?} constructions={:?}",
            owned.deferred(),
            owned.diagnostics(),
            owned.construction_plans()
        );
        let proof = proof
            .as_ref()
            .expect("the exact invariant + younger-peer lane");
        let plan = proof
            .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
            .unwrap();
        assert!(plan.has_invariant_peer_compound());
        assert!(
            proof
                .validated_plan(&fixture.typed, &final_types, &owned)
                .is_none()
        );
        assert!(
            proof
                .scoped_facts(&fixture.typed, &final_types, &owned)
                .is_some()
        );
        let transfer = if keyword == "break" {
            crate::ownership_checking::MixedLoopTransfer::Break
        } else {
            crate::ownership_checking::MixedLoopTransfer::Continue
        };
        assert_eq!(plan.transfer, transfer);
        assert_eq!(
            plan.guard.3,
            UnitExpressionId::new(fixture.source(0), fixture.expression(0, keyword))
        );
        let outer = plan.invariant_outer().unwrap();
        assert_eq!(
            outer.break_exit(),
            (keyword == "break").then_some((plan.loop_scope.0, plan.loop_scope.1, plan.guard.3))
        );
        assert!(outer.return_drop().is_none());
        assert!(outer.common_borrow().is_none());
        assert_eq!(outer.symbol(), older);
        assert_eq!(outer.formation(), unit_formation);
        assert_eq!(outer.declaration(), marker);
        assert_eq!(outer.resource(), resource);
        // The original show(item: Guard) parameter and the work loop's
        // val item intentionally share a name. Authenticate the exact authored
        // local declaration in the selected function/while, not a global name.
        let [work] = fixture.parsed[0]
            .roots()
            .iter()
            .copied()
            .filter(|id| {
                matches!(ast.items().get(*id).unwrap().payload(),
                Item::Function { name: crate::parser::NameMarker::Present(name), .. }
                    if fixture.sources.slice(*name)==Ok("work"))
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("unique authored work function");
        };
        let Item::Function {
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(work_body),
                    ..
                },
            ..
        } = ast.items().get(work).unwrap().payload()
        else {
            panic!("ordinary work body");
        };
        let Statement::Block { elements } = ast.statements().get(*work_body).unwrap().payload()
        else {
            panic!("actual work statement roster");
        };
        let [loop_stmt] = elements
            .iter()
            .copied()
            .filter(|id| {
                matches!(
                    ast.statements().get(*id).unwrap().payload(),
                    Statement::While { .. }
                )
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one direct work while");
        };
        let Statement::While { body, .. } = ast.statements().get(loop_stmt).unwrap().payload()
        else {
            panic!("actual authored while");
        };
        let Statement::Block {
            elements: loop_elements,
        } = ast.statements().get(*body).unwrap().payload()
        else {
            panic!("actual while body");
        };
        let [carrier_stmt, peer_stmt, ..] = loop_elements.as_slice() else {
            panic!("two ordered fresh declarations");
        };
        let source_unit = fixture.source(0);
        assert_eq!(plan.caller, UnitItemId::new(source_unit, work));
        assert_eq!(
            plan.loop_scope.0,
            UnitStatementId::new(source_unit, loop_stmt)
        );
        assert_eq!(plan.loop_scope.2, UnitStatementId::new(source_unit, *body));
        assert_eq!(
            outer.function_body(),
            UnitStatementId::new(source_unit, *work_body)
        );
        let local = |statement, expected_name: &str, expected_constructor: &str| {
            let Statement::LocalVariable { declaration } =
                ast.statements().get(statement).unwrap().payload()
            else {
                panic!("actual local declaration");
            };
            let Item::Variable {
                kind: VariableKind::Val,
                name: crate::parser::NameMarker::Present(name),
                initializer,
                ..
            } = ast.items().get(*declaration).unwrap().payload()
            else {
                panic!("actual immutable local");
            };
            assert_eq!(fixture.sources.slice(*name), Ok(expected_name));
            assert_eq!(*initializer, fixture.expression(0, expected_constructor));
            let [symbol] = resolution
                .symbols()
                .iter()
                .filter(|symbol| {
                    symbol.span() == *name
                        && symbol.name() == expected_name
                        && symbol.kind() == crate::name_resolution::SymbolKind::Variable
                        && !symbol.is_synthetic()
                })
                .collect::<Vec<_>>()[..]
            else {
                panic!("unique source-qualified authored local marker");
            };
            let root = UnitSymbolId::new(source_unit, symbol.id());
            assert_eq!(typed.symbol_type(root), Some(resource));
            (root, UnitExpressionId::new(source_unit, *initializer))
        };
        let (carrier, carrier_birth) = local(*carrier_stmt, "item", r#"Guard("drop ${i}")"#);
        let (expected_peer, expected_birth) = local(*peer_stmt, "peer", r#"Guard("peer ${i}")"#);
        // The old source gate could silently refuse Break before observing
        // the retained callback's real CallReturn cleanup. Assert this exact
        // source identity and the original loan/drop evidence, not only the
        // eventual existence of a mixed plan.
        let callback = plan
            .retained_callback
            .as_ref()
            .expect("retained callback authority");
        assert_eq!((callback.root, callback.birth), (carrier, carrier_birth));
        assert_eq!(callback.frame, outer.frame() + 1);
        let call =
            UnitExpressionId::new(source_unit, fixture.expression(0, "once({ show(item) })"));
        let formation = UnitExpressionId::new(source_unit, fixture.expression(0, "{ show(item) }"));
        assert_eq!((callback.call, callback.formation), (call, formation));
        assert_eq!(callback.loan.call(), call);
        assert_eq!(callback.loan.argument(), formation);
        assert_eq!(
            callback.loan.kind(),
            crate::ownership_checking::LoanKind::Shared
        );
        assert_eq!(
            callback.loan.target(),
            &crate::ownership_checking::UnitLoanTarget::Temporary(formation)
        );
        assert_eq!(
            callback.environment_drop.point(),
            crate::ownership_checking::UnitDropPoint::CallReturn(call)
        );
        assert_eq!(
            callback.environment_drop.target(),
            crate::ownership_checking::UnitDropTarget::Temporary(formation)
        );
        let (peer, birth, drops) = plan.ordered_peer.unwrap();
        assert_eq!((peer, birth), (expected_peer, expected_birth));
        assert_eq!(
            (plan.generation.0, plan.generation.1),
            (carrier, carrier_birth)
        );
        assert_eq!(plan.points, drops.map(|row| row.point()));
        assert_eq!(
            plan.points,
            [
                crate::ownership_checking::UnitDropPoint::AfterStatement(plan.loop_scope.2),
                crate::ownership_checking::UnitDropPoint::ControlTransfer(plan.guard.3)
            ]
        );
        assert_eq!(plan.actions, drops.map(|row| vec![row]));
        assert_eq!(
            outer.post_drop().point(),
            crate::ownership_checking::UnitDropPoint::AfterStatement(outer.function_body())
        );
        assert_eq!(
            outer.post_drop().target(),
            crate::ownership_checking::UnitDropTarget::Named(older)
        );
        assert_eq!(outer.post_drop().value_origin(), marker);
        assert!(
            drops
                .iter()
                .all(|row| row.target() == crate::ownership_checking::UnitDropTarget::Named(peer))
        );
        assert!(plan.same_round_peers().is_none());
    } else {
        assert!(proof.as_ref().is_none_or(|proof| {
            proof
                .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
                .is_some_and(|plan| !plan.has_invariant_peer_compound())
        }));
    }
    assert!(
        proof.as_ref().is_none_or(|proof| proof
            .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
            .is_some_and(|plan| plan.same_round_peers().is_none())),
        "an existing independently valid route is not a three-root receipt"
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(
        rows.is_empty(),
        "outer owner must not join the paired receipt: {rows:?}"
    );
}

#[test]
fn lp_x04_rejects_wider_outer_roles_and_preserves_moved_root_diagnostic() {
    assert_wider_outer_roles("continue");
}

#[test]
fn lp_x04_break_rejects_wider_outer_roles_and_preserves_moved_roots() {
    assert_wider_outer_roles("break");
}

fn assert_wider_outer_roles(keyword: &str) {
    let original = source().replacen("continue", keyword, 1);
    for (old, new, diagnostic) in [
        ("val older =", "var older =", None),
        ("older ${i}", "older ${i + 0}", None),
        ("drop ${i}", "drop ${i + 0}", None),
        ("peer ${i}", "peer ${i + 0}", None),
        ("take = !take", "show(older); take = !take", None),
        ("show(older)\n", "show(older); show(older)\n", None),
        ("sink(item) }", "sink(item); show(item) }", Some("L0131")),
        (
            "take = !take",
            "sink(peer); show(peer); take = !take",
            Some("L0131"),
        ),
    ] {
        assert_eq!(original.matches(old).count(), 1);
        let text = original.replacen(old, new, 1);
        for rooted in [false, true] {
            let fixture = Fixture::standard_source("lp-x04-refusal.ko", &text, rooted);
            let inputs = fixture.inputs();
            let final_types = crate::type_checking::complete_compilation_unit_types(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                fixture.typed.types(),
            )
            .unwrap()
            .to_owned_receipt();
            let (owned, proof) = crate::ownership_checking::check_with_mixed_loop_cleanup(
                &fixture.sources,
                &inputs,
                &fixture.names,
                &fixture.environment,
                &fixture.typed,
                &final_types,
            )
            .unwrap();
            assert!(proof.as_ref().is_none_or(|proof| {
                proof
                    .validated_plan_with_invariant_outer(&fixture.typed, &final_types, &owned)
                    .is_some_and(|plan| !plan.has_invariant_peer_compound())
            }));
            if let Some(code) = diagnostic {
                assert!(
                    owned
                        .diagnostics()
                        .iter()
                        .any(|row| row.code().to_string() == code),
                    "{:?}",
                    owned.diagnostics()
                );
            } else {
                assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
            }
        }
    }
}
