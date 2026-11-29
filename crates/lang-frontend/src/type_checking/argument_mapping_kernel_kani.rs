//! F6 Slice 35：实参映射与参数模式兼容性共享纯内核的 Kani 有界验证 harness。

use super::{
    ParameterMode,
    argument_mapping_kernel::{
        ArgMapStepState, ArgModeTag, StepError, argument_mode_matches, is_mapping_complete,
        requires_inout_place_check, step_argument_mapping,
    },
};

fn any_arg_mode() -> Option<ArgModeTag> {
    let tag: u8 = kani::any();
    kani::assume(tag < 4);
    match tag {
        0 => None,
        1 => Some(ArgModeTag::Own),
        2 => Some(ArgModeTag::Borrow),
        _ => Some(ArgModeTag::Inout),
    }
}

fn any_param_mode() -> ParameterMode {
    let tag: u8 = kani::any();
    kani::assume(tag < 3);
    match tag {
        0 => ParameterMode::Value,
        1 => ParameterMode::Borrow,
        _ => ParameterMode::Inout,
    }
}

#[kani::proof]
fn verify_argument_mode_matches_and_shortcircuit() {
    let arg_mode = any_arg_mode();
    let param_mode = any_param_mode();
    let is_inout_place: bool = kani::any();

    let matched = argument_mode_matches(arg_mode, param_mode, is_inout_place);
    let expected = match (arg_mode, param_mode) {
        (None, ParameterMode::Value) => true,
        (None, ParameterMode::Borrow) => true,
        (Some(ArgModeTag::Borrow), ParameterMode::Borrow) => true,
        (Some(ArgModeTag::Inout), ParameterMode::Inout) => is_inout_place,
        _ => false,
    };
    assert_eq!(matched, expected);
    if matches!(arg_mode, Some(ArgModeTag::Own)) {
        assert!(!matched);
    }

    if !requires_inout_place_check(arg_mode, param_mode) {
        assert_eq!(
            argument_mode_matches(arg_mode, param_mode, true),
            argument_mode_matches(arg_mode, param_mode, false)
        );
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn verify_argument_mapping_bijection_and_errors_len_5() {
    const N: usize = 5;
    let param_count: usize = kani::any();
    let arg_count: usize = kani::any();
    kani::assume(param_count <= N && arg_count <= N);

    let mut used = [false; N];
    let mut mapping = [0usize; N];
    let mut state = ArgMapStepState::new();
    let mut saw_named_spec = false;
    let mut failed = false;

    let mut i = 0;
    while i < arg_count {
        let kind: u8 = kani::any();
        kani::assume(kind < 3);
        let target = match kind {
            0 => None,
            1 => Some(None),
            _ => {
                let idx: usize = kani::any();
                kani::assume(idx <= N);
                Some(Some(idx))
            }
        };
        let step = step_argument_mapping(&mut state, &mut used[..param_count], target);
        match step {
            Ok(idx) => {
                assert!(idx < param_count);
                if target.is_none() {
                    assert!(!saw_named_spec);
                } else {
                    saw_named_spec = true;
                }
                let mut prev = 0;
                while prev < i {
                    assert_ne!(mapping[prev], idx);
                    prev += 1;
                }
                mapping[i] = idx;
            }
            Err(err) => {
                if target.is_none() && saw_named_spec {
                    assert_eq!(err, StepError::Named);
                }
                failed = true;
                break;
            }
        }
        i += 1;
    }

    if !failed && is_mapping_complete(state.used_count, param_count) {
        assert_eq!(arg_count, param_count);
        let mut p = 0;
        while p < param_count {
            assert!(used[p]);
            p += 1;
        }
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn verify_positional_mapping_is_identity_len_5() {
    const N: usize = 5;
    let param_count: usize = kani::any();
    kani::assume(param_count <= N);

    let mut used = [false; N];
    let mut state = ArgMapStepState::new();
    let mut i = 0;
    while i < param_count {
        let idx = step_argument_mapping(&mut state, &mut used[..param_count], None)
            .expect("positional call with exact arity must succeed");
        assert_eq!(idx, i);
        i += 1;
    }
    assert!(is_mapping_complete(state.used_count, param_count));
    assert_eq!(
        step_argument_mapping(&mut state, &mut used[..param_count], None),
        Err(StepError::Arity)
    );
}
