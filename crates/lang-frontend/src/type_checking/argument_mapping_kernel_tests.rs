use super::{
    ParameterMode,
    argument_mapping_kernel::{
        ArgMapStepState, ArgModeTag, StepError, argument_mode_matches, is_mapping_complete,
        requires_inout_place_check, step_argument_mapping,
    },
};

#[test]
fn argument_mode_truth_table_and_shortcircuit() {
    assert!(argument_mode_matches(None, ParameterMode::Value, false));
    assert!(argument_mode_matches(None, ParameterMode::Borrow, false));
    assert!(!argument_mode_matches(None, ParameterMode::Inout, true));
    assert!(argument_mode_matches(
        Some(ArgModeTag::Borrow),
        ParameterMode::Borrow,
        false
    ));
    assert!(!argument_mode_matches(
        Some(ArgModeTag::Own),
        ParameterMode::Value,
        true
    ));
    assert!(requires_inout_place_check(
        Some(ArgModeTag::Inout),
        ParameterMode::Inout
    ));
    assert!(argument_mode_matches(
        Some(ArgModeTag::Inout),
        ParameterMode::Inout,
        true
    ));
    assert!(!argument_mode_matches(
        Some(ArgModeTag::Inout),
        ParameterMode::Inout,
        false
    ));
}

#[test]
fn step_argument_mapping_handles_mixed_reordering_and_rejects_positional_after_named() {
    let mut used = [false; 3];
    let mut state = ArgMapStepState::new();
    assert_eq!(step_argument_mapping(&mut state, &mut used, None), Ok(0));
    assert_eq!(
        step_argument_mapping(&mut state, &mut used, Some(Some(2))),
        Ok(2)
    );
    assert_eq!(
        step_argument_mapping(&mut state, &mut used, None),
        Err(StepError::Named)
    );
    assert_eq!(
        step_argument_mapping(&mut state, &mut used, Some(Some(2))),
        Err(StepError::Named)
    );
    assert_eq!(
        step_argument_mapping(&mut state, &mut used, Some(Some(1))),
        Ok(1)
    );
    assert!(is_mapping_complete(state.used_count, 3));
}
