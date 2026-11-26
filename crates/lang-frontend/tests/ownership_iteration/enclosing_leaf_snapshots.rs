use super::*;

#[test]
fn loop_phi_preserves_leaf_enclosing_closure_capture() {
    use lang_frontend::ownership_checking::{
        CleanupCaptureValue, DropPoint, DropTarget, IterationCleanupAction as Action,
        IterationPhiIncomingKind,
    };

    let (sources, parsed, owned) = checked(
        "fun run() { val base: move () -> Unit = move {}\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    assert_eq!(owned.iterations().len(), 1);
    let incoming = owned.iterations()[0]
        .closure_phi_incomings()
        .iter()
        .find(|incoming| incoming.kind() == IterationPhiIncomingKind::Entry)
        .unwrap();
    let source = incoming
        .bindings()
        .iter()
        .flat_map(|binding| binding.origins())
        .flat_map(|origin| origin.environments())
        .flat_map(|environment| environment.sources())
        .find(|source| matches!(source.value(), CleanupCaptureValue::Environment { .. }))
        .unwrap();
    let CleanupCaptureValue::Environment { slot, .. } = source.value() else {
        unreachable!()
    };
    let formed_slot = source.source_capture_slot().unwrap();
    assert_ne!(
        slot, formed_slot,
        "phi must read the formed inner environment"
    );
    assert!(
        source
            .captured()
            .iter()
            .any(|nested| !nested.environments().is_empty()),
        "the captured leaf environment must retain its origin"
    );
    let call = parsed
        .ast()
        .expressions()
        .iter()
        .find_map(|(id, node)| (sources.slice(node.span()).unwrap() == "f()").then_some(id))
        .unwrap();
    assert!(owned.cleanup_steps().iter().any(|(point, action)| {
        *point == DropPoint::CallReturn(call)
            && matches!(action, Action::Drop(fact) if matches!(fact.target(), DropTarget::Captured { value: CleanupCaptureValue::Environment { .. }, .. }))
    }));
}

#[test]
fn loop_phi_keeps_two_leaf_enclosing_capture_sources_distinct() {
    use lang_frontend::ownership_checking::{
        CleanupCaptureValue, IterationCleanupAction as Action, IterationPhiIncomingKind,
    };

    let (_, _, owned) = checked(
        "fun run() { val a: move () -> Unit = move {}\nval b: move () -> Unit = move {}\nval outer: move () -> Unit = move { var f: move () -> Unit = move { val x = a()\nval y = b() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    let incoming = owned.iterations()[0]
        .closure_phi_incomings()
        .iter()
        .find(|incoming| incoming.kind() == IterationPhiIncomingKind::Entry)
        .unwrap();
    let mut child_owners = std::collections::BTreeSet::new();
    for source in incoming
        .bindings()
        .iter()
        .flat_map(|binding| binding.origins())
        .flat_map(|origin| origin.environments())
        .flat_map(|environment| environment.sources())
    {
        let CleanupCaptureValue::Environment { slot, .. } = source.value() else {
            continue;
        };
        let formed = owned
            .cleanup_steps()
            .iter()
            .find_map(|(_, action)| match action {
                Action::SaveClosureCapture { target, input, .. } if *target == slot => {
                    Some(input.value())
                }
                _ => None,
            })
            .unwrap();
        let CleanupCaptureValue::Owner(child) = formed else {
            panic!("outer environment must own a formed leaf closure")
        };
        assert!(source.captured().iter().any(|nested| {
            nested
                .environments()
                .iter()
                .any(|environment| environment.owner() == child)
        }));
        child_owners.insert(child);
    }
    assert_eq!(child_owners.len(), 2, "each capture keeps its own child");
}

#[test]
fn loop_phi_publishes_conditional_leaf_after_phi_carries_choice() {
    use std::collections::BTreeMap;

    use lang_frontend::ownership_checking::{
        CleanupCondition, CleanupConditionId, CleanupConditions, CleanupSelectorId,
        CleanupSelectorSource, IterationPhiIncomingKind,
    };

    // 收集条件 DAG 引用的 selector；用于区分“形成时的控制选择”与“循环 presence”。
    fn referenced_selectors(
        conditions: &CleanupConditions,
        condition: CleanupConditionId,
    ) -> Vec<(CleanupSelectorId, CleanupSelectorSource)> {
        let mut out = Vec::new();
        let mut pending = vec![condition];
        while let Some(condition) = pending.pop() {
            if let CleanupCondition::Choice { selector, branches } =
                conditions.get(condition).unwrap()
            {
                out.push((*selector, conditions.selector(*selector).unwrap().source()));
                pending.extend(branches.iter().copied());
            }
        }
        out
    }

    // 未显式赋值的 selector 视为选中分支 1，只用于隔离出 flag 控制选择的影响。
    fn selected(
        conditions: &CleanupConditions,
        condition: CleanupConditionId,
        choices: &BTreeMap<CleanupSelectorId, usize>,
    ) -> bool {
        match conditions.get(condition).unwrap() {
            CleanupCondition::Always => true,
            CleanupCondition::Never => false,
            CleanupCondition::Choice { selector, branches } => selected(
                conditions,
                branches[choices.get(selector).copied().unwrap_or(1)],
                choices,
            ),
        }
    }

    let (_, _, owned) = checked(
        "fun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (move {})\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert!(owned.deferred().is_empty(), "{:?}", owned.deferred());
    assert!(!owned.iterations().is_empty());
    assert!(!owned.cleanup_steps().is_empty());
    assert!(!owned.drops().is_empty());

    let conditions = owned.cleanup_conditions();
    let plan = &owned.iterations()[0];
    let incoming = |kind| {
        plan.closure_phi_incomings()
            .iter()
            .find(|incoming| incoming.kind() == kind)
            .unwrap()
    };
    // 嵌套的 leaf 来源存在位；根 binding origins 自身不直接对应条件分支。
    let entry_leaves: Vec<_> = incoming(IterationPhiIncomingKind::Entry)
        .bindings()
        .iter()
        .flat_map(|binding| binding.origins())
        .flat_map(|origin| origin.environments())
        .flat_map(|environment| environment.sources())
        .flat_map(|source| source.captured())
        .collect();
    assert!(
        entry_leaves.len() >= 2,
        "conditional base must expose both leaf presence slots"
    );

    let flag_selector = entry_leaves
        .iter()
        .flat_map(|leaf| referenced_selectors(conditions, leaf.condition()))
        .find_map(|(id, source)| matches!(source, CleanupSelectorSource::Control(_)).then_some(id))
        .expect("the conditional leaf depends on a source control selection");

    // Entry 必须把形成时的控制选择写成两个互补的 leaf presence 位。
    let mut active_target = BTreeMap::new();
    for flag in [0usize, 1] {
        let choices = BTreeMap::from([(flag_selector, flag)]);
        let active: Vec<_> = entry_leaves
            .iter()
            .filter(|leaf| selected(conditions, leaf.condition(), &choices))
            .map(|leaf| leaf.target())
            .collect();
        assert_eq!(
            active.len(),
            1,
            "exactly one leaf presence is set for flag branch {flag}: {active:?}"
        );
        active_target.insert(flag, active[0]);
    }
    assert_ne!(
        active_target[&0], active_target[&1],
        "the two flag branches select different leaf presence slots"
    );

    // Exhaustion 必须从 header phi presence 转发，而不是重新读取源码控制选择。
    let exhaustion_leaves: Vec<_> = incoming(IterationPhiIncomingKind::Exhaustion)
        .bindings()
        .iter()
        .flat_map(|binding| binding.origins())
        .flat_map(|origin| origin.environments())
        .flat_map(|environment| environment.sources())
        .flat_map(|source| source.captured())
        .collect();
    assert_eq!(exhaustion_leaves.len(), entry_leaves.len());
    for leaf in &exhaustion_leaves {
        let sources = referenced_selectors(conditions, leaf.condition());
        assert!(
            sources
                .iter()
                .any(|(_, source)| matches!(source, CleanupSelectorSource::IterationPhi { .. })),
            "exhaustion presence must be transported from the header phi: {sources:?}"
        );
    }
}

#[test]
fn loop_phi_transports_conditional_leaf_presence_across_jump_edges() {
    use lang_frontend::ownership_checking::{
        CleanupCondition, CleanupConditionId, CleanupConditions, CleanupSelectorSource,
        IterationPhiIncomingKind,
    };

    fn referenced_selectors(
        conditions: &CleanupConditions,
        condition: CleanupConditionId,
    ) -> Vec<CleanupSelectorSource> {
        let mut out = Vec::new();
        let mut pending = vec![condition];
        while let Some(condition) = pending.pop() {
            if let CleanupCondition::Choice { selector, branches } =
                conditions.get(condition).unwrap()
            {
                out.push(conditions.selector(*selector).unwrap().source());
                pending.extend(branches.iter().copied());
            }
        }
        out
    }

    for body in ["continue", "break"] {
        let source = format!(
            "fun run(flag: Boolean) {{\nval base: move () -> Unit = if (flag) (move {{}}) else (move {{}})\nval outer: move () -> Unit = move {{ var f: move () -> Unit = move {{ base() }}\nfor (_ in listOf(1)) {{ {body} }}\nval used = f() }}\nval used = outer() }}"
        );
        let (_, _, owned) = checked(&source);
        assert!(
            owned.diagnostics().is_empty(),
            "body={body}: {:?}",
            owned.diagnostics()
        );
        assert!(
            owned.deferred().is_empty(),
            "body={body}: {:?}",
            owned.deferred()
        );
        let conditions = owned.cleanup_conditions();
        let plan = &owned.iterations()[0];
        let kinds: Vec<_> = plan
            .closure_phi_incomings()
            .iter()
            .map(|incoming| incoming.kind())
            .collect();
        let jump = kinds.iter().any(|kind| {
            matches!(
                (body, kind),
                ("continue", IterationPhiIncomingKind::Continue(_))
                    | ("break", IterationPhiIncomingKind::Break(_))
            )
        });
        assert!(jump, "body={body} must record its jump edge: {kinds:?}");

        // 除 Entry（形成时写入控制选择）外，每条边都必须从 header phi presence 转发。
        for incoming in plan.closure_phi_incomings() {
            if incoming.kind() == IterationPhiIncomingKind::Entry {
                continue;
            }
            let leaves: Vec<_> = incoming
                .bindings()
                .iter()
                .flat_map(|binding| binding.origins())
                .flat_map(|origin| origin.environments())
                .flat_map(|environment| environment.sources())
                .flat_map(|source| source.captured())
                .collect();
            for leaf in leaves {
                let sources = referenced_selectors(conditions, leaf.condition());
                assert!(
                    sources
                        .iter()
                        .any(|source| matches!(source, CleanupSelectorSource::IterationPhi { .. })),
                    "body={body} {:?} leaf presence must be transported from the header phi: {sources:?}",
                    incoming.kind()
                );
            }
        }
    }
}

#[test]
fn loop_phi_defers_known_or_opaque_leaf_enclosing_capture() {
    use lang_frontend::ownership_checking::OwnershipDeferredReason;

    let (_, _, owned) = checked(
        "fun make(): move () -> Unit = move {}\nfun run(flag: Boolean) {\nval base: move () -> Unit = if (flag) (move {}) else (make())\nval outer: move () -> Unit = move { var f: move () -> Unit = move { base() }\nfor (_ in listOf(1)) {}\nval used = f() }\nval used = outer() }",
    );
    assert!(owned.diagnostics().is_empty(), "{:?}", owned.diagnostics());
    assert_eq!(owned.deferred().len(), 1, "{:?}", owned.deferred());
    assert_eq!(
        owned.deferred()[0].reason(),
        OwnershipDeferredReason::AmbiguousClosureInstanceTransport
    );
    assert!(owned.iterations().is_empty());
    assert!(owned.cleanup_steps().is_empty());
    assert!(owned.drops().is_empty());
    assert!(owned.loan_ends().is_empty());
}
