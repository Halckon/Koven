use super::when_prefix_jumps_kernel::{
    CallCalleeShape, CallEvalScope, WhenConditionStepResult, call_callee_eval_scope, if_stops,
    sequence_stops_by, when_condition_outcome, when_condition_step, when_stops,
};

#[test]
fn when_condition_step_and_outcome_respect_subject_and_stop_contracts() {
    assert_eq!(
        when_condition_outcome(false, true, (true, false)),
        (true, false)
    );
    assert_eq!(
        when_condition_outcome(true, true, (false, true)),
        (true, true)
    );
    assert_eq!(
        when_condition_outcome(false, false, (false, true)),
        (true, true)
    );

    assert_eq!(
        when_condition_step(false, true, (true, false)),
        WhenConditionStepResult {
            may_match: false,
            terminates_when: true,
        }
    );
    assert_eq!(
        when_condition_step(false, false, (true, false)),
        WhenConditionStepResult {
            may_match: true,
            terminates_when: true,
        }
    );
    assert_eq!(
        when_condition_step(false, false, (false, true)),
        WhenConditionStepResult {
            may_match: false,
            terminates_when: false,
        }
    );
}

#[test]
fn syntactic_jump_stop_rules_and_call_scopes_match_contracts() {
    assert!(!if_stops(false, true, None));
    assert!(if_stops(true, false, None));
    assert!(if_stops(false, true, Some(true)));
    assert!(!if_stops(false, true, Some(false)));

    assert!(when_stops(true, true, true));
    assert!(when_stops(false, false, false));
    assert!(!when_stops(false, true, false));
    assert!(!when_stops(false, false, true));

    assert!(!sequence_stops_by(&[] as &[bool], |&b| b));
    assert!(!sequence_stops_by(&[false, false], |&b| b));
    let mut visited = 0usize;
    assert!(sequence_stops_by(&[false, true, false], |&b| {
        visited += 1;
        b
    }));
    assert_eq!(visited, 2);

    assert_eq!(
        call_callee_eval_scope(CallCalleeShape::NameOrSuper),
        CallEvalScope::ArgumentsOnly
    );
    assert_eq!(
        call_callee_eval_scope(CallCalleeShape::DirectMember),
        CallEvalScope::ReceiverAndArguments
    );
    assert_eq!(
        call_callee_eval_scope(CallCalleeShape::SafeMember),
        CallEvalScope::ReceiverOnly
    );
    assert_eq!(
        call_callee_eval_scope(CallCalleeShape::Other),
        CallEvalScope::ConservativeNoStop
    );
}
