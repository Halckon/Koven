//! 单次同步 inout 方法调用的整值接收者。宿主给出已初始化的 Own 根与已解析的实参效果。
//! 进入调用时两根均无既有活跃借用，实参只产生一个效果。
use crate::Failure;
use crate::input::{Argument, Span};

/// 实参借用的结束点。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedEnd {
    /// 内层只读调用正常返回，在外层接收者激活前释放。
    InnerReturn(Span),
    /// 实参借用持续到外层方法正常返回。
    CallReturn,
}

/// 外层调用的单个实参所产生的效果。
#[derive(Clone, Copy, Debug)]
pub enum Effect {
    /// 实参按值移动出根。
    Move,
    /// 实参共享借用根，结束点见 [`SharedEnd`]。
    Shared(SharedEnd),
}

/// 同步 inout 方法调用中整值接收者与单个实参的输入。
pub struct Input<'a> {
    /// 输入源的字节长度，所有区间须落在其内。
    pub source_len: usize,
    /// 以 LocalId 索引的可变性事实。
    pub root_mutability: &'a [bool],
    /// 外层 inout 方法的接收者，须为整根。
    pub receiver: Argument,
    /// 外层调用的实参操作数。
    pub operand: Argument,
    /// 实参产生的效果。
    pub effect: Effect,
    /// 外层调用实参求值完成的位置。
    pub activation: Span,
}

/// 核对整值接收者预留期间的实参求值，以及所有实参求值完毕时的激活。
pub fn check(input: &Input<'_>) -> Result<(), Failure> {
    let receiver = input.receiver;
    let operand = input.operand;
    if receiver.element.is_some() || operand.element.is_some() {
        return Err(Failure::Invalid("整根接收者检查不接受元素"));
    }
    let Some(&mutable) = input.root_mutability.get(receiver.local) else {
        return Err(Failure::Invalid("invalid receiver root"));
    };
    if operand.local >= input.root_mutability.len() {
        return Err(Failure::Invalid("invalid operand root"));
    }
    let mut previous_end = 0;
    valid_span_step(receiver.span, &mut previous_end, input.source_len)?;
    valid_span_step(operand.span, &mut previous_end, input.source_len)?;
    if let Effect::Shared(SharedEnd::InnerReturn(span)) = input.effect {
        valid_span_step(span, &mut previous_end, input.source_len)?;
    }
    valid_span_step(input.activation, &mut previous_end, input.source_len)?;
    if !mutable {
        return Err(Failure::Unsupported("requires a mutable receiver root"));
    }
    if receiver.local != operand.local {
        return Ok(());
    }
    let code = match input.effect {
        Effect::Move => "LOAN_CONFLICT",
        Effect::Shared(SharedEnd::CallReturn) => "LOAN_ACTIVATION_CONFLICT",
        Effect::Shared(SharedEnd::InnerReturn(_)) => return Ok(()),
    };
    Err(Failure::Reject {
        code,
        local: receiver.local,
        span: operand.span,
        conflict: Some(receiver.span),
    })
}

/// 核对同一次调用后立即按值返回的根。所有根在调用前均已初始化，
/// 调用正常完成后只有唯一的 Move 实参可能使根不可用。
pub fn check_then_return(input: &Input<'_>, returned: Argument) -> Result<(), Failure> {
    if returned.element.is_some() || returned.local >= input.root_mutability.len() {
        return Err(Failure::Invalid("invalid return root"));
    }
    let span = returned.span;
    if span.start < input.activation.end || span.start >= span.end || span.end > input.source_len {
        return Err(Failure::Invalid("invalid return span or source order"));
    }
    check(input)?;
    if matches!(input.effect, Effect::Move) && input.operand.local == returned.local {
        return Err(Failure::Reject {
            code: "MOVE_UNAVAILABLE",
            local: returned.local,
            span,
            conflict: None,
        });
    }
    Ok(())
}

fn valid_span_step(
    span: Span,
    previous_end: &mut usize,
    source_len: usize,
) -> Result<(), Failure> {
    if span.start < *previous_end || span.start >= span.end || span.end > source_len {
        return Err(Failure::Invalid(
            "invalid receiver event span or source order",
        ));
    }
    *previous_end = span.end;
    Ok(())
}

#[cfg(kani)]
#[path = "receiver_kani.rs"]
mod kani_proofs;

#[cfg(test)]
mod tests {
    use super::*;
    const INNER_RETURN: Span = Span { start: 10, end: 11 };

    fn call(effect: Effect) -> Input<'static> {
        Input {
            source_len: 12,
            root_mutability: &[true, false],
            receiver: Argument {
                local: 0,
                span: Span { start: 1, end: 4 },
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            operand: Argument {
                local: 0,
                span: Span { start: 7, end: 10 },
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            effect,
            activation: Span { start: 11, end: 12 },
        }
    }

    #[test]
    fn moving_the_reserved_root_conflicts_during_argument_evaluation() {
        let input = call(Effect::Move);
        assert_eq!(
            check(&input),
            Err(Failure::Reject {
                code: "LOAN_CONFLICT",
                local: 0,
                span: input.operand.span,
                conflict: Some(input.receiver.span),
            })
        );
    }

    #[test]
    fn moving_the_shared_end_across_activation_changes_the_same_call() {
        let mut input = call(Effect::Shared(SharedEnd::InnerReturn(INNER_RETURN)));
        input.root_mutability = &[false, true];
        input.receiver.local = 1;
        input.operand.local = 1;
        assert_eq!(check(&input), Ok(()));
        input.effect = Effect::Shared(SharedEnd::CallReturn);
        assert_eq!(
            check(&input),
            Err(Failure::Reject {
                code: "LOAN_ACTIVATION_CONFLICT",
                local: 1,
                span: input.operand.span,
                conflict: Some(input.receiver.span),
            })
        );
    }

    #[test]
    fn a_distinct_operand_root_is_available_during_both_phases() {
        for effect in [Effect::Move, Effect::Shared(SharedEnd::CallReturn)] {
            let mut input = call(effect);
            input.operand.local = 1;
            assert_eq!(check(&input), Ok(()));
        }
    }

    #[test]
    fn only_a_successful_move_can_make_the_immediate_return_unavailable() {
        let mut input = call(Effect::Move);
        input.source_len = 13;
        let mut returned = Argument {
            local: 0,
            span: Span { start: 12, end: 13 },
            field: None,
            element: None,
            receiver: false,
            name: None,
        };
        assert_eq!(check_then_return(&input, returned), check(&input));
        input.operand.local = 1;
        assert_eq!(check_then_return(&input, returned), Ok(()));
        returned.local = 1;
        assert_eq!(
            check_then_return(&input, returned),
            Err(Failure::Reject {
                code: "MOVE_UNAVAILABLE",
                local: 1,
                span: returned.span,
                conflict: None,
            })
        );
        input.root_mutability = &[true, false, false];
        assert_eq!(
            check_then_return(
                &input,
                Argument {
                    local: 2,
                    ..returned
                }
            ),
            Ok(())
        );
        for end in [SharedEnd::CallReturn, SharedEnd::InnerReturn(INNER_RETURN)] {
            input.effect = Effect::Shared(end);
            assert_eq!(check_then_return(&input, returned), Ok(()));
        }
    }

    #[test]
    fn malformed_return_facts_precede_even_a_conflicting_call() {
        let mut input = call(Effect::Move);
        input.source_len = 13;
        for (local, start, end) in [
            (2, 12, 13),
            (0, 11, 13),
            (0, 12, 12),
            (0, 13, 12),
            (0, 12, 14),
        ] {
            let returned = Argument {
                local,
                span: Span { start, end },
                field: None,
                element: None,
                receiver: false,
                name: None,
            };
            assert!(matches!(
                check_then_return(&input, returned),
                Err(Failure::Invalid(_))
            ));
        }
    }

    #[test]
    fn whole_root_effects_cannot_silently_treat_an_element_as_its_owner() {
        let mut input = call(Effect::Move);
        input.source_len = 13;
        let element = Some(crate::input::ElementIndex::Known(0));
        let returned = Argument {
            span: Span { start: 12, end: 13 },
            element,
            ..input.operand
        };
        assert!(matches!(
            check_then_return(&input, returned),
            Err(Failure::Invalid(_))
        ));
        input.receiver.element = element;
        assert!(matches!(check(&input), Err(Failure::Invalid(_))));
        input.receiver.element = None;
        input.operand.element = element;
        assert!(matches!(check(&input), Err(Failure::Invalid(_))));
    }

    #[test]
    fn invalid_roots_and_operand_positions_precede_receiver_admission() {
        let mut input = call(Effect::Move);
        input.receiver.local = 1;
        assert!(matches!(check(&input), Err(Failure::Unsupported(_))));
        input.operand.local = 2;
        assert!(matches!(check(&input), Err(Failure::Invalid(_))));
        input.operand.local = 0;
        for (receiver, operand) in [
            ((1, 1), (7, 10)),
            ((1, 4), (7, 7)),
            ((1, 4), (8, 7)),
            ((1, 4), (3, 6)),
            ((1, 4), (8, 13)),
        ] {
            input.receiver.span = Span {
                start: receiver.0,
                end: receiver.1,
            };
            input.operand.span = Span {
                start: operand.0,
                end: operand.1,
            };
            assert!(matches!(check(&input), Err(Failure::Invalid(_))));
        }
        input.receiver.local = 2;
        input.receiver.span = Span { start: 1, end: 4 };
        input.operand.span = Span { start: 4, end: 5 };
        assert!(matches!(check(&input), Err(Failure::Invalid(_))));
        input.receiver.local = 0;
        input.effect = Effect::Shared(SharedEnd::InnerReturn(INNER_RETURN));
        assert_eq!(check(&input), Ok(()));
    }

    #[test]
    fn nested_return_must_follow_the_read_and_complete_before_activation() {
        for inner in [
            Span { start: 9, end: 10 },
            Span { start: 10, end: 10 },
            Span { start: 11, end: 12 },
        ] {
            let input = call(Effect::Shared(SharedEnd::InnerReturn(inner)));
            assert!(matches!(check(&input), Err(Failure::Invalid(_))));
        }
        let mut input = call(Effect::Move);
        for activation in [
            Span { start: 8, end: 9 },
            Span { start: 12, end: 12 },
            Span { start: 12, end: 13 },
        ] {
            input.activation = activation;
            assert!(matches!(check(&input), Err(Failure::Invalid(_))));
        }
    }
}
