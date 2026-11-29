//! 单文件与 compilation-unit checker 共用的确定性实参映射内核。

use crate::{
    ast::ExpressionId,
    parser::{CallArgument, ParameterModeMarker},
    source::{SourceMap, Span},
};

use super::{
    ParameterMode, TypeCheckingError,
    argument_mapping_kernel::{
        ArgMapStepState, StepError, arg_mode_tag, argument_mode_matches, is_mapping_complete,
        requires_inout_place_check, step_argument_mapping,
    },
};

#[derive(Clone)]
pub(in crate::type_checking) struct MappedParameter<T> {
    pub(in crate::type_checking) name: Option<String>,
    pub(in crate::type_checking) mode: ParameterMode,
    pub(in crate::type_checking) ty: T,
    pub(in crate::type_checking) span: Option<Span>,
}

#[derive(Clone, Copy)]
pub(in crate::type_checking) enum MappingError {
    Named(Span),
    Arity(Span),
    Mode {
        primary: Span,
        parameter: Option<Span>,
    },
}

pub(in crate::type_checking) fn map_arguments<T>(
    sources: &SourceMap,
    parameters: &[MappedParameter<T>],
    arguments: &[CallArgument],
    call_span: Span,
    mut is_inout_place: impl FnMut(ExpressionId) -> Result<bool, TypeCheckingError>,
) -> Result<Result<Vec<usize>, MappingError>, TypeCheckingError> {
    let mut mapping = Vec::with_capacity(arguments.len());
    let mut used = vec![false; parameters.len()];
    let mut state = ArgMapStepState::new();
    for argument in arguments {
        let named_target = if let Some(prefix) = argument.named_prefix {
            let name = sources.slice(prefix.name_span)?;
            Some(
                parameters
                    .iter()
                    .position(|parameter| parameter.name.as_deref() == Some(name)),
            )
        } else {
            None
        };
        let parameter_index = match step_argument_mapping(&mut state, &mut used, named_target) {
            Ok(index) => index,
            Err(StepError::Named) => {
                let span = argument
                    .named_prefix
                    .map(|prefix| prefix.name_span)
                    .unwrap_or(argument.span);
                return Ok(Err(MappingError::Named(span)));
            }
            Err(StepError::Arity) => return Ok(Err(MappingError::Arity(argument.span))),
        };
        let parameter = &parameters[parameter_index];
        let arg_mode = argument.mode_marker.map(arg_mode_tag);
        let inout_ok = if requires_inout_place_check(arg_mode, parameter.mode) {
            is_inout_place(argument.value)?
        } else {
            false
        };
        if !argument_mode_matches(arg_mode, parameter.mode, inout_ok) {
            return Ok(Err(MappingError::Mode {
                primary: argument
                    .mode_marker
                    .map(parameter_mode_span)
                    .unwrap_or(argument.span),
                parameter: parameter.span,
            }));
        }
        mapping.push(parameter_index);
    }
    if !is_mapping_complete(state.used_count, parameters.len()) {
        return Ok(Err(MappingError::Arity(call_span)));
    }
    Ok(Ok(mapping))
}

pub(in crate::type_checking) const fn parameter_mode_span(marker: ParameterModeMarker) -> Span {
    match marker {
        ParameterModeMarker::Own(span)
        | ParameterModeMarker::Borrow(span)
        | ParameterModeMarker::Inout(span) => span,
    }
}
