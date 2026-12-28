//! LP-X03 authenticates the actual alternate transfer in the sealed three-root receipt.
use super::*;
use crate::ownership_checking::{MixedLoopTransfer, UnitDropPoint, UnitDropTarget};

const ORIGINAL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../conformance/refine-extended/pending/lp01_three_same_round_roots_exact.ko"
));

#[test]
#[ignore = "LP-X03 actual prepared ownership gate"]
fn same_round_three_roots_report_actual_alternate_transfer_first_gate() {
    const OLD: &str = "if (i == 3) { println(\"jump\"); continue }";
    assert_eq!(ORIGINAL.matches(OLD).count(), 1);
    for keyword in ["break", "return"] {
        let changed = OLD.replace("continue", keyword);
        let text = ORIGINAL.replacen(OLD, &changed, 1);
        assert_eq!(text.replacen(&changed, OLD, 1), ORIGINAL);
        for rooted in [false, true] {
            diagnose(&text, keyword, rooted);
        }
    }
}

fn diagnose(text: &str, keyword: &str, rooted: bool) {
    let fixture = Fixture::standard_source("lp-x03-alternate-exit.ko", text, rooted);
    let source = fixture.source(0);
    let parsed = &fixture.parsed[0];
    assert_eq!(fixture.sources.source_text(parsed.source_id()), Ok(text));
    let ast = parsed.ast();
    let expr = |fragment| UnitExpressionId::new(source, fixture.expression(0, fragment));
    let condition = expr("i < 4");
    let guard = expr("i == 3");
    let split = expr("if (take) { sink(item) } else { once({ show(item) }) }");
    // `return` is also used nowhere else in this exact source. Bind the actual
    // jump by the AST arm statement and source text, not a spelling heuristic.
    let [jump] = ast
        .expressions()
        .iter()
        .filter_map(|(id, node)| {
            (fixture.sources.slice(node.span()) == Ok(keyword)
                && matches!(
                    (keyword, node.payload()),
                    ("break", Expression::Break { .. })
                        | ("return", Expression::Return { value: None, .. })
                ))
            .then_some(UnitExpressionId::new(source, id))
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual alternate jump")
    };
    let [body] = ast
        .statements()
        .iter()
        .filter_map(|(_, row)| match row.payload() {
            Statement::While {
                condition: actual,
                body,
                ..
            } if *actual == condition.expression() => Some(UnitStatementId::new(source, *body)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual loop body")
    };
    let [guard_body] = ast
        .expressions()
        .iter()
        .filter_map(|(_, row)| match row.payload() {
            Expression::If {
                condition,
                then_branch,
                else_branch: None,
                ..
            } if *condition == guard.expression() => Some(*then_branch),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one actual reached guard arm")
    };
    let (Statement::ControlBody { elements } | Statement::Block { elements }) =
        ast.statements().get(guard_body).unwrap().payload()
    else {
        panic!("actual guarded block")
    };
    let [_, last] = elements.as_slice() else {
        panic!("actual output then jump")
    };
    assert!(
        matches!(ast.statements().get(*last).unwrap().payload(), Statement::Expression{expression} if *expression==jump.expression())
    );
    let births = [
        r#"Guard("older ${i}")"#,
        r#"Guard("drop ${i}")"#,
        r#"Guard("peer ${i}")"#,
    ]
    .map(expr);
    let resolution = fixture.names.names().source_units()[source.index()].resolution();
    let roots = births.map(|birth| {
        let [marker] = ast
            .items()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Item::Variable {
                    kind: VariableKind::Val,
                    name: crate::parser::NameMarker::Present(marker),
                    initializer,
                    ..
                } if *initializer == birth.expression() => Some(*marker),
                _ => None,
            })
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual lexical constructor binding")
        };
        let [symbol] = resolution
            .symbols()
            .iter()
            .filter(|symbol| symbol.span() == marker)
            .collect::<Vec<_>>()[..]
        else {
            panic!("one actual local source symbol")
        };
        (UnitSymbolId::new(source, symbol.id()), marker)
    });
    assert_eq!(
        roots.map(|(_, marker)| fixture.sources.slice(marker).unwrap()),
        ["older", "item", "peer"]
    );
    let typed = fixture.typed.types();
    for (birth, (root, _)) in births.into_iter().zip(roots) {
        let construct = typed
            .construction(birth)
            .expect("typed actual resource constructor");
        assert_eq!(typed.symbol_type(root), Some(construct.result_type()));
        assert_eq!(typed.is_resource_type(construct.result_type()), Some(true));
    }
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
    THREE_ROOT_GUARD_CAPTURE.with(|slot| assert!(slot.replace(Some(Vec::new())).is_none()));
    let checked = crate::ownership_checking::check_with_mixed_loop_cleanup(
        &fixture.sources,
        &inputs,
        &fixture.names,
        &fixture.environment,
        &fixture.typed,
        &final_types,
    );
    let rows = THREE_ROOT_CAPTURE.with(|slot| slot.replace(None).unwrap());
    let guard_rows = THREE_ROOT_GUARD_CAPTURE.with(|slot| slot.replace(None).unwrap());
    let (owned, proof) = checked.expect("actual alternate ordinary ownership attempt");
    let guard_observations = guard_rows
        .iter()
        .filter(|row| row.0 == guard)
        .collect::<Vec<_>>();
    let natural = UnitDropPoint::AfterStatement(body);
    let explicit = UnitDropPoint::ControlTransfer(jump);
    let evidence=owned.drops().iter().filter(|row| row.point()==natural || row.point()==explicit || matches!(row.target(),UnitDropTarget::Named(root) if roots.iter().any(|(actual,_)|*actual==root))).collect::<Vec<_>>();
    println!(
        "LP-X03 rooted={rooted} transfer={keyword} actual source={source:?} body={body:?} split={split:?} guard={guard:?} jump={jump:?} roots={roots:?} births={births:?}"
    );
    println!(
        "actual typed jump falls={:?} guard observations={guard_observations:?} sealed trace={rows:?} receipt_present={} diagnostics={:?} deferred={:?}",
        typed.expression_falls_through(jump),
        proof.is_some(),
        owned.diagnostics(),
        owned.deferred()
    );
    println!(
        "actual natural={natural:?} explicit={explicit:?} checked scoped retirement rows={evidence:?}"
    );
    assert_eq!(typed.expression_falls_through(jump), Some(false));
    assert!(owned.diagnostics().is_empty());
    assert!(!guard_observations.is_empty() && guard_observations.iter().all(|row| row.1));
    let proof = proof.expect("sealed actual alternate receipt");
    assert!(proof.matches_ownership(&owned));
    let plan = proof
        .validated_plan(&fixture.typed, &final_types, &owned)
        .expect("revalidate actual receipt, never infer from source alone");
    assert_eq!(
        plan.transfer,
        if keyword == "break" {
            MixedLoopTransfer::Break
        } else {
            MixedLoopTransfer::Return
        }
    );
    assert_eq!(
        (plan.generation.0, plan.generation.1, plan.generation.2),
        (roots[1].0, births[1], roots[1].1)
    );
    assert_eq!(plan.points, [natural, explicit]);
    assert!(plan.ordered_peer.is_none());
    assert!(plan.invariant_outers().is_empty());
    let peers = plan.same_round_peers().expect("exact two peer roots");
    let [row] = rows.as_slice() else {
        panic!("expected one actual trace: {rows:?}")
    };
    assert_eq!(
        row.births,
        std::array::from_fn(|i| (roots[i].0, births[i], row.frame))
    );
    assert_eq!(row.split, (split, 1));
    assert_eq!(row.body, body);
    assert_eq!(row.points, plan.points);
    assert_eq!(peers.frame(), row.frame);
    assert_eq!(
        [peers.natural_drops(), peers.explicit_drops()],
        [&row.rows[0], &row.rows[1]]
    );
    for (point, actual) in plan.points.into_iter().zip(&row.rows) {
        for (drop, index) in actual.iter().zip([2, 0]) {
            assert_eq!(drop.point(), point);
            assert_eq!(drop.target(), UnitDropTarget::Named(roots[index].0));
            assert_eq!(drop.value_origin(), roots[index].1);
        }
    }
    for (peer, index) in peers.births().iter().zip([0, 2]) {
        assert_eq!(peer.symbol(), roots[index].0);
        assert_eq!(peer.formation(), births[index]);
        assert_eq!(peer.declaration(), roots[index].1);
    }
    let callback = plan
        .retained_callback
        .as_ref()
        .expect("actual retained Borrow callback");
    assert_eq!(callback.root, roots[1].0);
    assert_eq!(callback.birth, births[1]);
    assert_eq!(callback.frame, row.frame);
    assert_eq!(
        callback.environment_drop.point(),
        UnitDropPoint::CallReturn(callback.call)
    );
    assert!(
        owned.validate().is_err(),
        "prepared proof is not ordinary admission"
    );
}
