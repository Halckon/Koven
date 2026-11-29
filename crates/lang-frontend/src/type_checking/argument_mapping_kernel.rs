//! 实参映射与参数模式兼容性共享纯内核（零堆分配，供生产类型检查器与 Kani 证明共用）。

use crate::parser::ParameterModeMarker;

use super::ParameterMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::type_checking) enum ArgModeTag {
    Own,
    Borrow,
    Inout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::type_checking) enum StepError {
    Named,
    Arity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::type_checking) struct ArgMapStepState {
    pub(in crate::type_checking) next_position: usize,
    pub(in crate::type_checking) saw_named: bool,
    pub(in crate::type_checking) used_count: usize,
}

impl ArgMapStepState {
    #[must_use]
    pub(in crate::type_checking) const fn new() -> Self {
        Self {
            next_position: 0,
            saw_named: false,
            used_count: 0,
        }
    }
}

#[must_use]
pub(in crate::type_checking) const fn arg_mode_tag(marker: ParameterModeMarker) -> ArgModeTag {
    match marker {
        ParameterModeMarker::Own(_) => ArgModeTag::Own,
        ParameterModeMarker::Borrow(_) => ArgModeTag::Borrow,
        ParameterModeMarker::Inout(_) => ArgModeTag::Inout,
    }
}

#[must_use]
pub(in crate::type_checking) const fn requires_inout_place_check(
    arg_mode: Option<ArgModeTag>,
    param_mode: ParameterMode,
) -> bool {
    matches!(
        (arg_mode, param_mode),
        (Some(ArgModeTag::Inout), ParameterMode::Inout)
    )
}

#[must_use]
pub(in crate::type_checking) const fn argument_mode_matches(
    arg_mode: Option<ArgModeTag>,
    param_mode: ParameterMode,
    is_inout_place: bool,
) -> bool {
    match (arg_mode, param_mode) {
        (None, ParameterMode::Value | ParameterMode::Borrow) => true,
        (Some(ArgModeTag::Borrow), ParameterMode::Borrow) => true,
        (Some(ArgModeTag::Inout), ParameterMode::Inout) => is_inout_place,
        _ => false,
    }
}

/// 单步确定性实参位置/具名映射。
///
/// - `named_target = None`：位置实参；
/// - `named_target = Some(None)`：未匹配任何形参名的具名实参；
/// - `named_target = Some(Some(idx))`：匹配到形参 `idx` 的具名实参。
pub(in crate::type_checking) fn step_argument_mapping(
    state: &mut ArgMapStepState,
    used: &mut [bool],
    named_target: Option<Option<usize>>,
) -> Result<usize, StepError> {
    if let Some(target) = named_target {
        state.saw_named = true;
        let Some(index) = target else {
            return Err(StepError::Named);
        };
        if index >= used.len() || used[index] {
            return Err(StepError::Named);
        }
        used[index] = true;
        state.used_count += 1;
        Ok(index)
    } else {
        if state.saw_named {
            return Err(StepError::Named);
        }
        while state.next_position < used.len() && used[state.next_position] {
            state.next_position += 1;
        }
        if state.next_position >= used.len() {
            return Err(StepError::Arity);
        }
        let index = state.next_position;
        used[index] = true;
        state.used_count += 1;
        state.next_position += 1;
        Ok(index)
    }
}

#[must_use]
pub(in crate::type_checking) const fn is_mapping_complete(
    used_count: usize,
    param_count: usize,
) -> bool {
    used_count == param_count
}
