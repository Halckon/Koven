use lang_frontend::ownership_checking::CompilationUnitOwnership;

// 检查基础 Unit 能力和公开的执行事实。恢复用的绑定、调用合同仍可查询。
pub(super) fn assert_unpublished(old: &CompilationUnitOwnership) {
    let recovered = old
        .clone()
        .validate()
        .expect_err("diagnosed unit granted execution");
    assert!(recovered.is_same_analysis(old));
    assert_eq!(&*recovered, old);
    assert!(old.deferred().is_empty());
    assert!(old.formed_owned_locals().is_empty());
    assert!(old.value_deliveries().is_empty());
    assert!(old.drops().is_empty());
    assert!(old.construction_plans().is_empty());
    assert!(old.owner_observations().is_empty());
    assert!(old.loan_action_observations().is_empty());
    assert!(old.conditional_receiver_drops().is_empty());
    assert!(old.conditional_receiver_deliveries().is_empty());
    assert!(old.receiver_facts().is_empty());
    assert!(old.delegations().is_empty());
    assert!(old.call_receiver_contracts().is_empty());
    assert!(old.captures().is_empty());
    assert!(old.closures().is_empty());
    assert!(old.callable_origins().is_empty());
    assert!(old.pointer_callable_returns().is_empty());
    assert!(old.closure_callable_returns().is_empty());
    assert!(old.interpolation_evaluations().is_empty());
    assert!(old.borrow_return_origins().is_empty());
    for arg in old.call_argument_contracts() {
        assert!(old.transferability(arg.parameter_type()).is_some());
        assert!(!old.call_site_was_entered(arg.call()));
        assert!(!old.call_argument_completed(arg.argument()));
        assert_eq!(old.call_may_dispatch(arg.call()), None);
        assert!(old.return_borrow_retirements_at(arg.call()).is_empty());
    }
    assert_eq!(old.borrow_results(), &Default::default());
    assert!(old.borrow_call_handoffs().is_empty());
    assert!(old.borrow_call_transports().is_empty());
    assert!(old.borrow_binding_transports().is_empty());
    assert!(old.borrow_forward_transports().is_empty());
    assert!(old.loans().is_empty());
    assert!(old.direct_call_loan_ends().is_empty());
    assert!(old.class_result_argument_unwinds().is_empty());
    assert!(old.singleton_temporary_argument_unwinds().is_empty());
    assert!(old.string_clone_loan_ends().is_empty());
    assert!(old.borrow_call_prefix_ends().is_empty());
    assert!(old.exclusive_call_prefix_ends().is_empty());
    assert!(old.receiver_call_prefix_ends().is_empty());
    assert!(old.receiver_call_return_ends().is_empty());
    assert!(old.string_effects().is_empty());
    assert!(old.rc_effects().is_empty());
    assert!(old.ownership_primitives().is_empty());
    assert!(old.field_replacements().is_empty());
    assert!(old.non_null_assertions().is_empty());
    assert!(old.nullable_whens().is_empty());
    assert!(old.iterations().is_empty());
    assert!(old.map_iterations().is_empty());
    assert!(old.no_carry_loops().is_empty());
    assert!(old.no_carry_branches().is_empty());
    assert!(old.no_carry_break_branches().is_empty());
    assert!(old.no_carry_break_prefixes().is_empty());
    assert!(old.no_carry_counter_branches().is_empty());
    assert!(old.no_carry_counter_break_branches().is_empty());
    assert!(old.no_carry_prefix_counter_breaks().is_empty());
}
