//! Private diagnostic presentation; no analysis facts or qualification decisions.
use crate::type_checking::DeferredReason;

pub(super) fn deferred_message(reason: DeferredReason) -> String {
    let detail = match reason {
        DeferredReason::AnyValueRepresentation => "the value representation of Any is unresolved",
        DeferredReason::NominalOrTypeParameter => {
            "the nominal type or type parameter is unresolved"
        }
        DeferredReason::QualifiedType => "the qualified type is unresolved",
        DeferredReason::FunctionContainsDeferred => {
            "a component of the function type is unresolved"
        }
        DeferredReason::UnboundExternalType | DeferredReason::ExternalConstraint(_) => {
            "the external symbol's type is unresolved"
        }
        DeferredReason::ForwardValueType => "the value's type is not yet determined",
        DeferredReason::OverloadSelection => {
            "this function cannot be used as a value here; call it directly, as in `name(...)`"
        }
        DeferredReason::ThisType => "the type of this is unresolved",
        DeferredReason::MemberAccess => "the member's type is unresolved",
        DeferredReason::Call => "the call's type is unresolved",
        DeferredReason::ContextualArgument | DeferredReason::ContextualInteger { .. } => {
            "the argument's expected type is unresolved"
        }
        DeferredReason::Index => "the indexed expression's type is unresolved",
        DeferredReason::Assignment => "assignment type checking is unresolved",
        DeferredReason::CastOrTypeTest => "the cast or type test is unresolved",
        DeferredReason::ErrorPropagation => "error propagation type checking is unresolved",
        DeferredReason::WhenTyping => "when type checking is unresolved",
        DeferredReason::ControlJoin => "the control-flow result type is unresolved",
        DeferredReason::Destructuring => "destructuring component types are unresolved",
        DeferredReason::LoopSource => "the iteration source type is unresolved",
    };
    format!("type checking could not complete: {detail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_messages_cover_all_deferred_reasons() {
        let external = crate::name_resolution::NameEnvironment::new()
            .declare_type("External")
            .unwrap();
        let cases = [
            (
                DeferredReason::AnyValueRepresentation,
                "type checking could not complete: the value representation of Any is unresolved",
            ),
            (
                DeferredReason::NominalOrTypeParameter,
                "type checking could not complete: the nominal type or type parameter is unresolved",
            ),
            (
                DeferredReason::QualifiedType,
                "type checking could not complete: the qualified type is unresolved",
            ),
            (
                DeferredReason::FunctionContainsDeferred,
                "type checking could not complete: a component of the function type is unresolved",
            ),
            (
                DeferredReason::UnboundExternalType,
                "type checking could not complete: the external symbol's type is unresolved",
            ),
            (
                DeferredReason::ExternalConstraint(external),
                "type checking could not complete: the external symbol's type is unresolved",
            ),
            (
                DeferredReason::ForwardValueType,
                "type checking could not complete: the value's type is not yet determined",
            ),
            (
                DeferredReason::OverloadSelection,
                "type checking could not complete: this function cannot be used as a value here; call it directly, as in `name(...)`",
            ),
            (
                DeferredReason::ThisType,
                "type checking could not complete: the type of this is unresolved",
            ),
            (
                DeferredReason::MemberAccess,
                "type checking could not complete: the member's type is unresolved",
            ),
            (
                DeferredReason::Call,
                "type checking could not complete: the call's type is unresolved",
            ),
            (
                DeferredReason::ContextualArgument,
                "type checking could not complete: the argument's expected type is unresolved",
            ),
            (
                DeferredReason::ContextualInteger {
                    widths: 8,
                    default: None,
                    nullable: false,
                },
                "type checking could not complete: the argument's expected type is unresolved",
            ),
            (
                DeferredReason::Index,
                "type checking could not complete: the indexed expression's type is unresolved",
            ),
            (
                DeferredReason::Assignment,
                "type checking could not complete: assignment type checking is unresolved",
            ),
            (
                DeferredReason::CastOrTypeTest,
                "type checking could not complete: the cast or type test is unresolved",
            ),
            (
                DeferredReason::ErrorPropagation,
                "type checking could not complete: error propagation type checking is unresolved",
            ),
            (
                DeferredReason::WhenTyping,
                "type checking could not complete: when type checking is unresolved",
            ),
            (
                DeferredReason::ControlJoin,
                "type checking could not complete: the control-flow result type is unresolved",
            ),
            (
                DeferredReason::Destructuring,
                "type checking could not complete: destructuring component types are unresolved",
            ),
            (
                DeferredReason::LoopSource,
                "type checking could not complete: the iteration source type is unresolved",
            ),
        ];
        assert_eq!(cases.len(), 21);
        let actual = cases.map(|(reason, _)| deferred_message(reason));
        let expected = cases.map(|(_, message)| message);
        assert_eq!(actual, expected);
    }
}
