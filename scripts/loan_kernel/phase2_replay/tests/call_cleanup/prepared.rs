//! 独立检查 Refine 准入。普通清理表仍为 deferred，不据此推断后端的实际动作。
use super::{CONDITIONAL, Comparison, Own, Return, actions, instance, project, with_source};
use lang_frontend::{
    name_resolution::SymbolKind,
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction as Cleanup, UnitLoanAction,
        UnitLoanActionCoverage, prepared_resource_refine_view,
    },
    parser::{Item, NameMarker, Statement},
    type_checking::UnitItemId,
};

#[test]
fn prepared_two_roots_admit_the_exact_native_caller() -> Result<(), String> {
    let source = include_str!(
        "../../../../../crates/lang-codegen/tests/fixtures/prepared-partial-resource/two-roots.ko"
    );
    with_source(source, |unit| check_join(unit, "run", "sink", 0, true))
}

#[test]
fn explicit_join_requires_the_consumed_owner_to_be_declared_first() -> Result<(), String> {
    // 与 cleanup_drift_replay.py::declaration_cases 一致，只交换相邻的资源声明。
    let forward = CONDITIONAL.replace(
        "    }\n    println(\"join\")\n",
        "    } else {}\n    println(\"join\")\n    return\n",
    );
    let original = "    val original = Resource(\"original\")\n";
    let unrelated = "    val unrelated = Resource(\"unrelated\")\n";
    let reverse = forward.replace(
        &format!("{original}{unrelated}"),
        &format!("{unrelated}{original}"),
    );
    for (text, slot, admitted) in [
        (CONDITIONAL, 0, false),
        (&reverse, 1, false),
        (&forward, 0, true),
    ] {
        with_source(text, |unit| {
            check_join(unit, "atJoin", "consume", slot, admitted)
        })?;
    }
    Ok(())
}

fn check_join(
    unit: &crate::call_graph::Unit<'_>,
    caller_name: &str,
    sink_name: &str,
    slot: usize,
    admitted: bool,
) -> Result<(), String> {
    let reference = project(unit, caller_name)?;
    let body = unit.function(caller_name)?;
    let f = body.facts();
    let caller = UnitItemId::new(f.unit, body.declaration().root());
    let (block, _) = f
        .ast
        .statements()
        .iter()
        .find(|(_, node)| node.span() == body.span())
        .ok_or("missing caller body")?;
    let [first, second, branch, _, tail @ ..] = f.block(block)? else {
        return Err("expected two declarations, a branch and a join".into());
    };
    let control = f.id(f.expr_statement(*branch)?);
    let binding = |id| -> Result<_, String> {
        if let Statement::LocalVariable { declaration } = *f.statement(id)?.payload()
            && let Item::Variable {
                name: NameMarker::Present(name),
                ..
            } = *f.item(declaration)?
        {
            return Ok((f.symbol_at(name, SymbolKind::Variable)?, name));
        }
        Err("missing owner declaration".into())
    };
    let roots = [binding(*first)?, binding(*second)?];
    let peer = 1 - slot;
    let sources = unit.snapshot.sources();
    assert_eq!(sources.slice(roots[slot].1), Ok("original"));
    assert_eq!(sources.slice(roots[peer].1), Ok("unrelated"));
    let [(call, argument, moved)] = reference.moves().collect::<Vec<_>>()[..] else {
        return Err("expected one handoff".into());
    };
    assert_eq!(moved, roots[slot].0);
    assert_eq!(f.named_symbol(argument.expression())?, moved);
    assert!(
        reference
            .drops
            .iter()
            .map(|row| row.root)
            .eq([roots[peer].0])
    );
    assert_eq!(reference.traces.len(), 2);
    // 两条路径都有三个块。交付发生在真臂首句，作用域退出只在公共出口。
    let exit = (2, reference.input.blocks[3].statements.len());
    for event in reference.traces.values().flatten() {
        let position = match event.disposition {
            Own { .. } => (1, 0),
            Return => exit,
            _ => return Err("unexpected action at the conditional join".into()),
        };
        assert_eq!((event.step, event.statement), position);
    }
    assert_eq!(
        actions(&reference, &[0, 1, 3]),
        [
            (Own { argument: 0 }, slot, instance(0, slot, 1)),
            (Return, peer, instance(0, peer, 1))
        ]
    );
    let mut retained = actions(&reference, &[0, 2, 3]);
    assert_eq!(
        retained,
        [
            (Return, 1, instance(0, 1, 1)),
            (Return, 0, instance(0, 0, 1))
        ]
    );

    let owned = unit
        .observe()?
        .validate()
        .expect_err("ordinary ownership must stay deferred");
    assert_eq!(
        reference.compare(&owned)?,
        Comparison::Deferred {
            deliveries: 1,
            drops: usize::from(admitted),
            conditional: 1,
            unpublished: usize::from(!admitted)
        }
    );
    assert_eq!(owned.deferred()[0].expression(), control);
    let snapshot = unit.snapshot;
    let inputs = snapshot.inputs();
    let view = prepared_resource_refine_view(
        snapshot.sources(),
        &inputs,
        snapshot.validated_names().ok_or("missing names")?,
        unit.environment,
        unit.validated,
        &owned,
    )
    .map_err(crate::host::message)?;
    assert_eq!(view.is_some(), admitted);
    let Some(view) = view else {
        return Ok(());
    };
    assert!(view.when_resource().is_none());
    assert_eq!(view.callers().len(), 1);
    let proof = view
        .callers()
        .get(&caller)
        .ok_or("different prepared caller")?;
    let [exit] = tail else {
        return Err("missing explicit common return".into());
    };
    let returned = f.id(f.expr_statement(*exit)?);
    assert_eq!(
        (proof.control(), proof.returned(), proof.absent_arm()),
        (control, returned, 0)
    );
    assert_eq!((proof.root(), proof.call()), (moved, call));
    assert_eq!(Some(proof.resource()), f.typed.symbol_type(moved));
    assert_eq!(
        proof.callee(),
        unit.function(sink_name)?.signature().target()
    );
    let ordinary = proof.ordinary().ok_or("missing ordinary peer")?;
    assert_eq!(ordinary.target(), UnitDropTarget::Named(roots[peer].0));
    assert_eq!(ordinary.value_origin(), roots[peer].1);
    assert_eq!(ordinary.point(), UnitDropPoint::ControlTransfer(returned));
    assert!(
        owned
            .drops()
            .iter()
            .filter(|row| row.point() == ordinary.point())
            .eq([&ordinary])
    );

    // 目录只有静态的部分证据。普通表中的兄弟根应在同一返回点出现一次，
    // 条件根的路径清理不能再算作一条已发布的普通动作。
    let [catalog] = owned.loan_action_observations() else {
        return Err("expected exactly one action catalog".into());
    };
    assert_eq!(catalog.source(), f.unit);
    assert_eq!(catalog.coverage(), UnitLoanActionCoverage::Partial);
    let owner_actions = catalog.actions().iter().filter(|row| {
        matches!(row, UnitLoanAction::Cleanup { point, action }
            if *point == ordinary.point() || matches!(action, Cleanup::Drop(drop)
                if [UnitDropTarget::Named(moved), ordinary.target()].contains(&drop.target())))
    });
    assert!(owner_actions.eq([&UnitLoanAction::Cleanup {
        point: ordinary.point(),
        action: Cleanup::Drop(ordinary),
    }]));

    // 普通表只有兄弟根。用凭据公开的先后关系还原保留路径，再检验错序反例。
    let mut order = [ordinary.target(), UnitDropTarget::Named(proof.root())];
    if proof.carrier_before_ordinary() {
        order.reverse();
    }
    let agrees = |actions: &[super::Action]| {
        actions
            .iter()
            .map(|&(_, owner, _)| UnitDropTarget::Named(roots[owner].0))
            .eq(order)
    };
    assert!(agrees(&retained));
    retained.reverse();
    assert!(!agrees(&retained));
    Ok(())
}
