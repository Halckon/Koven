//! 调用方文件中直线正常返回流的一个 Shared 结果绑定。宿主提供全部用途及完整语句边界。
use super::{Proof, UnitLengths};
use crate::Failure;
pub use crate::input::ValueParameter;
use crate::input::{Argument, Mode, Span, TypeClass};

/// 结果绑定建立后，调用方直线流中按源码顺序发生的一个事件。
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// 宿主已解析为对唯一结果绑定的同步只读使用。
    Use {
        /// 读取结果绑定的操作数区间。
        operand: Span,
        /// 该使用所在的完整语句区间。
        statement: Span,
    },
    /// 一个已解析的单实参、正常完成的 Unit 调用。
    Consume {
        /// 交付的实参：被移交的局部与其源码区间。
        argument: Argument,
        /// 所选形参在 [`Input::parameters`] 中的下标。
        parameter: usize,
        /// 该调用所在的完整语句区间。
        statement: Span,
    },
    /// 完整的最后使用语句或宿主给定词法作用域的结束字节。
    End {
        /// 借用结束处的字节偏移。
        at: usize,
    },
}

/// 两个已绑定实参在源码中的求值顺序。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgumentOrder {
    /// 源码中的实参顺序与形参声明顺序相同。
    Declaration,
    /// 源码中的实参顺序与形参声明顺序相反（具名实参交换了顺序）。
    Reversed,
}

/// 调用方一次借用 wrapper 结果的完整直线流：结果绑定、wrapper 调用及之后的全部事件。
pub struct Input {
    /// 所有具名、已初始化的根 owner 的实例化类型，沿用来源证明的类型表。
    pub owners: Vec<usize>,
    /// 事件中被调用函数的 Value 形参，供 [`Event::Consume`] 按下标引用。
    pub parameters: Vec<ValueParameter>,
    /// 结果绑定的整个初始化语句区间，须包含 wrapper 调用。
    pub initializer: Span,
    /// wrapper 调用表达式的区间，须包含两个实参。
    pub call: Span,
    /// wrapper 的两个 Shared 实参，始终按形参声明顺序排列。
    pub arguments: [Argument; 2],
    /// 结果绑定之后按源码顺序发生的事件。
    pub events: Vec<Event>,
}

/// 调用方检查结果：首个拒绝，或借用从哪个实参来、在何处结束。
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// 整条流通过。
    Accepted {
        /// 结果借用来源实参的局部。
        source: usize,
        /// 来源证明选出的字段下标。
        field: usize,
        /// 借用结束处的字节偏移。
        end: usize,
    },
    /// 首个未能完成的交付，字段含义同 [`Rejection`]。
    Rejected {
        /// 诊断码。
        code: &'static str,
        /// 出错的局部。
        local: usize,
        /// 主区间：本次交付的实参。
        primary: Span,
        /// 起因：借用来源实参，或该局部首次成功移动的位置。
        origin: Span,
        /// 所选形参的声明区间。
        parameter: Span,
    },
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.start <= inner.start && inner.start < inner.end && inner.end <= outer.end
}

impl Input {
    fn validate_argument(
        &self,
        arg: Argument,
        expected_type: usize,
        within: Span,
    ) -> Result<(), Failure> {
        if arg.element.is_some()
            || self.owners.get(arg.local) != Some(&expected_type)
            || !contains(within, arg.span)
        {
            return Err(Failure::Invalid(
                "incorrect owner type or argument location",
            ));
        }
        Ok(())
    }

    /// 校验完整事件流后才发布语义拒绝，防止错误的提前结束掩盖后续使用。
    fn validate<S>(
        &self,
        proof: &Proof<'_, S>,
        order: ArgumentOrder,
        source_len: usize,
        scope: Option<Span>,
    ) -> Result<usize, Failure> {
        let source = Span {
            start: 0,
            end: source_len,
        };
        let types = &proof.input.types;
        if self.owners.iter().any(|&ty| ty >= types.len())
            || self
                .parameters
                .iter()
                .any(|p| p.ty >= types.len() || !contains(source, p.span))
        {
            return Err(Failure::Invalid("invalid caller declaration"));
        }
        let [first, second] = self.arguments.map(|arg| arg.span);
        let in_order = match order {
            ArgumentOrder::Declaration => first.end <= second.start,
            ArgumentOrder::Reversed => second.end <= first.start,
        };
        if !contains(source, self.initializer)
            || !contains(self.initializer, self.call)
            || !in_order
        {
            return Err(Failure::Invalid(
                "invalid borrow initializer or call operand order",
            ));
        }
        for (actual, formal) in self.arguments.iter().zip(proof.signature().parameters) {
            self.validate_argument(*actual, formal.ty, self.call)?;
        }

        if let Some(scope) = scope
            && (!contains(source, scope) || !contains(scope, self.initializer))
        {
            return Err(Failure::Invalid("invalid borrow binding scope"));
        }
        let mut previous_end = self.initializer.end;
        let mut previous_read = None;
        let mut required_end = (0, scope.map_or(previous_end, |s| s.end));
        let mut witness = None;
        let mut has_non_own_call = false;
        for (index, &event) in self.events.iter().enumerate() {
            let (statement, same_read_statement) = match event {
                Event::End { at } => {
                    if witness.replace((index, at)).is_some() {
                        return Err(Failure::Invalid("duplicate borrow end"));
                    }
                    previous_read = None;
                    continue;
                }
                Event::Use { operand, statement } => {
                    if !contains(statement, operand) {
                        return Err(Failure::Invalid("invalid borrow use location"));
                    }
                    // 一个只读调用可多次使用同一绑定，每个实参都占据独立的源码区间。
                    let same = previous_read
                        .is_some_and(|(prior, end)| prior == statement && end <= operand.start);
                    previous_read = Some((statement, operand.end));
                    (statement, same)
                }
                Event::Consume {
                    argument,
                    parameter,
                    statement,
                } => {
                    let param = self
                        .parameters
                        .get(parameter)
                        .ok_or(Failure::Invalid("unknown selected value parameter"))?;
                    self.validate_argument(argument, param.ty, statement)?;
                    has_non_own_call |= param.mode != Mode::Own;
                    previous_read = None;
                    (statement, false)
                }
            };
            if !contains(source, statement)
                || (statement.start < previous_end && !same_read_statement)
            {
                return Err(Failure::Invalid(
                    "invalid caller statement location or order",
                ));
            }
            if let Some(scope) = scope {
                // 内部最后一条语句之后、外部第一条语句之前，只有一个合法的 End 事件位置。
                if contains(scope, statement) {
                    required_end = (index + 1, scope.end);
                } else if statement.start < scope.end || matches!(event, Event::Use { .. }) {
                    return Err(Failure::Invalid(
                        "invalid statement across borrow scope exit",
                    ));
                }
            } else if matches!(event, Event::Use { .. }) {
                required_end = (index + 1, statement.end);
            }
            previous_end = statement.end;
        }
        if witness != Some(required_end) {
            return Err(Failure::Invalid(if scope.is_some() {
                "expected borrow end at the binding scope exit"
            } else {
                "expected borrow end after the complete last use or unused initializer"
            }));
        }
        if has_non_own_call
            || self.owners.iter().any(|&ty| {
                !matches!(
                    types[ty],
                    TypeClass::PureMoveOnly | TypeClass::LexicalResource
                )
            })
        {
            return Err(Failure::Unsupported(
                "requires MoveOnly owners and consuming value parameters",
            ));
        }
        Ok(required_end.1)
    }
}

/// 正常返回时只延续所选实参及其结果；提供的 End 必须与全部用途算出的边界一致。
pub fn check(proof: &Proof<'_>, input: &Input) -> Result<Outcome, Failure> {
    check_with_order(proof, input, ArgumentOrder::Declaration)
}

/// 按宿主给出的求值顺序校验实参位置；类型与来源按形参身份核对。
pub fn check_with_order(
    proof: &Proof<'_>,
    input: &Input,
    order: ArgumentOrder,
) -> Result<Outcome, Failure> {
    check_caller(proof, input, order, proof.input.source_len, None)
}

/// 宿主须将 caller、消费形参及全部事件取自 wrapper 文件，所选字段仍属于 leaf。
pub fn check_in_wrapper(
    proof: &Proof<'_, UnitLengths>,
    input: &Input,
    order: ArgumentOrder,
) -> Result<Outcome, Failure> {
    check_in_caller_file(proof, input, order, proof.input.source_len.wrapper)
}

/// 宿主在同一快照选定调用方文件。所有事件和消费形参区间均相对该文件，字段身份仍来自 leaf。
pub fn check_in_caller_file(
    proof: &Proof<'_, UnitLengths>,
    input: &Input,
    order: ArgumentOrder,
    caller_len: usize,
) -> Result<Outcome, Failure> {
    check_caller(proof, input, order, caller_len, None)
}

/// caller 的路径、词法作用域和结束事件均以 wrapper 文件为坐标。
pub fn check_in_wrapper_at_scope_exit(
    proof: &Proof<'_, UnitLengths>,
    input: &Input,
    order: ArgumentOrder,
    scope: Span,
) -> Result<Outcome, Failure> {
    check_caller(
        proof,
        input,
        order,
        proof.input.source_len.wrapper,
        Some(scope),
    )
}

/// 核对宿主给定词法作用域及其中一条完整正常路径的显式结束事件。
pub fn check_at_scope_exit(
    proof: &Proof<'_>,
    input: &Input,
    order: ArgumentOrder,
    scope: Span,
) -> Result<Outcome, Failure> {
    check_caller(proof, input, order, proof.input.source_len, Some(scope))
}

fn check_caller<S>(
    proof: &Proof<'_, S>,
    input: &Input,
    order: ArgumentOrder,
    source_len: usize,
    scope: Option<Span>,
) -> Result<Outcome, Failure> {
    let end = input.validate(proof, order, source_len, scope)?;
    let source = input.arguments[proof.source_parameter()];
    if let Some(rejection) = rejections(input, source).next() {
        return Ok(Outcome::Rejected {
            code: rejection.code,
            local: rejection.local,
            primary: rejection.primary,
            origin: rejection.origin,
            parameter: rejection.parameter,
        });
    }
    Ok(Outcome::Accepted {
        source: source.local,
        field: proof.field(),
        end,
    })
}

/// 一次未能完成的交付。起因指向借用来源实参或该局部首次成功移动的位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejection {
    /// 诊断码。
    pub code: &'static str,
    /// 出错的局部。
    pub local: usize,
    /// 主区间：本次交付的实参。
    pub primary: Span,
    /// 起因：借用来源实参，或该局部首次成功移动的位置。
    pub origin: Span,
    /// 所选形参的声明区间。
    pub parameter: Span,
}

/// 单文件直线调用方按最后使用结束借用。先校验整条路径，再按事件顺序报告全部拒绝。
pub fn diagnostics<'a>(
    proof: &Proof<'_>,
    input: &'a Input,
    order: ArgumentOrder,
) -> Result<impl Iterator<Item = Rejection> + 'a, Failure> {
    input.validate(proof, order, proof.input.source_len, None)?;
    Ok(rejections(input, input.arguments[proof.source_parameter()]))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CallerConflict {
    BorrowedSource(Span),
    PriorMove(Span),
}

pub(crate) fn step_caller_consume(
    live: bool,
    source: Argument,
    argument: Argument,
    moved: &mut [Option<Span>],
) -> Option<CallerConflict> {
    let slot = &mut moved[argument.local];
    if live && argument.local == source.local {
        Some(CallerConflict::BorrowedSource(source.span))
    } else if let Some(prior) = *slot {
        Some(CallerConflict::PriorMove(prior))
    } else {
        // 只有成功交付才写入移动来源，拒绝后仍可继续检查其他局部。
        *slot = Some(argument.span);
        None
    }
}

fn rejections(input: &Input, source: Argument) -> impl Iterator<Item = Rejection> + '_ {
    let mut live = true;
    let mut moved = vec![None; input.owners.len()];
    input.events.iter().filter_map(move |&event| {
        let (argument, parameter) = match event {
            Event::Use { .. } => return None,
            Event::End { .. } => {
                live = false;
                return None;
            }
            Event::Consume {
                argument,
                parameter,
                ..
            } => (argument, parameter),
        };
        let (code, origin) = match step_caller_consume(live, source, argument, &mut moved)? {
            CallerConflict::BorrowedSource(origin) => ("L0135", origin),
            CallerConflict::PriorMove(origin) => ("L0131", origin),
        };
        Some(Rejection {
            code,
            local: argument.local,
            primary: argument.span,
            origin,
            parameter: input.parameters[parameter].span,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::return_origin::{self, Field, FieldReturn, Formal, Forward, Signature};

    const fn span(start: usize, end: usize) -> Span {
        Span { start, end }
    }

    fn callee() -> return_origin::Input {
        callee_with_len(500)
    }

    fn callee_with_len<S>(source_len: S) -> return_origin::Input<S> {
        let formal = |start| Formal {
            ty: 0,
            mode: Mode::Shared,
            span: span(start, start + 1),
        };
        let sig = |start| Signature {
            parameters: [formal(start), formal(start + 2)],
            from: 1,
            result: 1,
        };
        return_origin::Input {
            source_len,
            types: vec![
                TypeClass::PureMoveOnly,
                TypeClass::Copyable,
                TypeClass::PureMoveOnly,
            ],
            fields: vec![Field {
                owner: 0,
                ty: 1,
                span: span(1, 2),
                stable: true,
            }],
            leaf: sig(10),
            returned: FieldReturn {
                root: 1,
                field: 0,
                span: span(20, 25),
            },
            wrapper: sig(30),
            exits: vec![Forward {
                arguments: [0, 1],
                span: span(40, 50),
            }],
        }
    }

    #[test]
    fn wrapper_caller_keeps_leaf_field_identity_and_bounds_all_events_by_the_wrapper() {
        let mut callee = callee_with_len(return_origin::UnitLengths {
            leaf: 500,
            wrapper: 155,
        });
        callee.fields[0].span = span(420, 424);
        let proof = return_origin::prove_units(&callee).unwrap();
        assert!(std::ptr::eq(proof.field_declaration(), &callee.fields[0]));
        let mut caller = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
        caller.arguments[0].span = span(110, 111);
        caller.arguments[1].span = span(104, 105);
        assert_eq!(
            check_in_wrapper(&proof, &caller, ArgumentOrder::Reversed),
            Ok(Outcome::Rejected {
                code: "L0135",
                local: 1,
                primary: span(125, 126),
                origin: span(104, 105),
                parameter: span(60, 70),
            })
        );
        // 即使已有冲突，后续越过 wrapper 而仍在 leaf 长度内的事件也须先判为无效。
        caller.events.push(consume(0, 156));
        assert!(matches!(
            check_in_wrapper(&proof, &caller, ArgumentOrder::Reversed),
            Err(Failure::Invalid(_))
        ));

        callee.source_len.leaf = 25;
        callee.fields[0].span = span(1, 2);
        let proof = return_origin::prove_units(&callee).unwrap();
        let caller = input(vec![use_view(145), Event::End { at: 155 }]);
        assert_eq!(
            check_in_wrapper(&proof, &caller, ArgumentOrder::Declaration),
            Ok(Outcome::Accepted {
                source: 1,
                field: 0,
                end: 155
            })
        );
    }

    #[test]
    fn separate_caller_bounds_do_not_follow_either_callee_file() {
        let callee = callee_with_len(UnitLengths {
            leaf: 500,
            wrapper: 50,
        });
        let proof = return_origin::prove_units(&callee).unwrap();
        let caller = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
        let check = |len| check_in_caller_file(&proof, &caller, ArgumentOrder::Declaration, len);
        assert_eq!(
            check(155),
            Ok(Outcome::Rejected {
                code: "L0135",
                local: 1,
                primary: span(125, 126),
                origin: span(110, 111),
                parameter: span(60, 70),
            })
        );
        // 最后读取越过调用方边界时，先拒绝错图，即使前面已有借用冲突。
        assert!(matches!(check(154), Err(Failure::Invalid(_))));
        let mut foreign = caller;
        foreign.parameters[0].span = span(420, 424);
        assert!(matches!(
            check_in_caller_file(&proof, &foreign, ArgumentOrder::Declaration, 155),
            Err(Failure::Invalid(_))
        ));
    }

    #[test]
    fn a_wrapper_scope_must_end_in_its_own_file_even_when_a_move_already_conflicts() {
        let callee = callee_with_len(UnitLengths {
            leaf: 500,
            wrapper: 155,
        });
        let proof = return_origin::prove_units(&callee).unwrap();
        let order = ArgumentOrder::Declaration;
        let scope = span(90, 155);
        let valid = input(vec![consume(1, 120), Event::End { at: 155 }]);
        assert!(matches!(
            check_in_wrapper_at_scope_exit(&proof, &valid, order, scope),
            Ok(Outcome::Rejected { code: "L0135", .. })
        ));
        let beyond = input(vec![consume(1, 120), Event::End { at: 156 }]);
        assert_eq!(
            check_in_wrapper_at_scope_exit(&proof, &beyond, order, span(90, 156)),
            Err(Failure::Invalid("invalid borrow binding scope"))
        );
        let last_use = input(vec![use_view(125), Event::End { at: 135 }]);
        assert!(matches!(
            check_in_wrapper_at_scope_exit(&proof, &last_use, order, scope),
            Err(Failure::Invalid(_))
        ));
    }

    fn use_view(start: usize) -> Event {
        Event::Use {
            operand: span(start + 5, start + 6),
            statement: span(start, start + 10),
        }
    }

    fn consume(local: usize, start: usize) -> Event {
        Event::Consume {
            argument: Argument {
                local,
                span: span(start + 5, start + 6),
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            parameter: 0,
            statement: span(start, start + 10),
        }
    }

    fn input(events: Vec<Event>) -> Input {
        Input {
            owners: vec![0, 0],
            parameters: vec![ValueParameter {
                ty: 0,
                mode: Mode::Own,
                span: span(60, 70),
            }],
            initializer: span(98, 116),
            call: span(100, 115),
            arguments: [
                Argument {
                    local: 0,
                    span: span(104, 105),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                Argument {
                    local: 1,
                    span: span(110, 111),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
            ],
            events,
        }
    }

    #[test]
    fn reversed_operands_keep_formal_types_and_the_selected_source_occurrence() {
        let mut callee = callee();
        callee.leaf.parameters[0].ty = 2;
        callee.wrapper.parameters[0].ty = 2;
        let proof = return_origin::check(&callee).unwrap();
        let mut cfg = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
        cfg.owners[0] = 2;
        cfg.arguments[0].span = span(110, 111);
        cfg.arguments[1].span = span(104, 105);
        assert_eq!(
            check_with_order(&proof, &cfg, ArgumentOrder::Reversed),
            Ok(Outcome::Rejected {
                code: "L0135",
                local: 1,
                primary: span(125, 126),
                origin: span(104, 105),
                parameter: span(60, 70),
            })
        );
        assert_eq!(
            check(&proof, &cfg),
            Err(Failure::Invalid(
                "invalid borrow initializer or call operand order"
            ))
        );
        cfg.owners.swap(0, 1);
        assert_eq!(
            check_with_order(&proof, &cfg, ArgumentOrder::Reversed),
            Err(Failure::Invalid(
                "incorrect owner type or argument location"
            ))
        );
    }

    #[test]
    fn recovery_preserves_each_first_move_and_the_actual_consuming_parameter() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let mut cfg = input(vec![
            consume(0, 120),
            consume(1, 130),
            consume(0, 140),
            use_view(150),
            Event::End { at: 160 },
            consume(1, 160),
            Event::Consume {
                argument: Argument {
                    local: 0,
                    span: span(175, 176),
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
                },
                parameter: 1,
                statement: span(170, 180),
            },
            consume(1, 180),
        ]);
        cfg.parameters.push(ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: span(70, 82),
        });
        let rejected = |code, local, start, origin, parameter: usize| Rejection {
            code,
            local,
            primary: span(start, start + 1),
            origin: span(origin, origin + 1),
            parameter: cfg.parameters[parameter].span,
        };
        assert_eq!(
            diagnostics(&proof, &cfg, ArgumentOrder::Declaration)
                .unwrap()
                .collect::<Vec<_>>(),
            [
                rejected("L0135", 1, 135, 110, 0),
                rejected("L0131", 0, 145, 125, 0),
                rejected("L0131", 0, 175, 125, 1),
                rejected("L0131", 1, 185, 165, 0),
            ]
        );
    }

    #[test]
    fn a_late_invalid_or_unsupported_event_prevents_even_the_first_diagnostic() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let mut cfg = input(vec![consume(1, 120), use_view(130), Event::End { at: 140 }]);
        cfg.events.push(consume(99, 150));
        assert!(matches!(
            diagnostics(&proof, &cfg, ArgumentOrder::Declaration),
            Err(Failure::Invalid(_))
        ));
        cfg.parameters.push(ValueParameter {
            ty: 0,
            mode: Mode::Shared,
            span: span(72, 80),
        });
        cfg.events[3] = Event::Consume {
            argument: Argument {
                local: 0,
                span: span(155, 156),
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            parameter: 1,
            statement: span(150, 160),
        };
        assert!(matches!(
            diagnostics(&proof, &cfg, ArgumentOrder::Declaration),
            Err(Failure::Unsupported(_))
        ));
    }

    #[test]
    fn either_order_requires_disjoint_nonempty_operands_within_the_call() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let mut cfg = input(vec![Event::End { at: 116 }]);
        for order in [ArgumentOrder::Declaration, ArgumentOrder::Reversed] {
            for (first, second, valid) in [
                (span(100, 105), span(105, 115), true),
                (span(105, 115), span(100, 105), false),
                (span(101, 108), span(107, 111), false),
                (span(103, 107), span(103, 107), false),
                (span(103, 103), span(106, 108), false),
                (span(103, 104), span(106, 106), false),
                (span(99, 101), span(106, 109), false),
                (span(101, 104), span(114, 116), false),
            ] {
                let spans = match order {
                    ArgumentOrder::Declaration => [first, second],
                    ArgumentOrder::Reversed => [second, first],
                };
                for (argument, span) in cfg.arguments.iter_mut().zip(spans) {
                    argument.span = span;
                }
                let result = check_with_order(&proof, &cfg, order);
                if valid {
                    assert!(
                        matches!(result, Ok(Outcome::Accepted { .. })),
                        "{order:?} {spans:?}"
                    );
                } else {
                    assert!(
                        matches!(result, Err(Failure::Invalid(_))),
                        "{order:?} {spans:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_source_can_move_after_the_inner_scope_and_remains_borrowed_through_its_exit() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let scope = span(90, 160);
        let end = Event::End { at: scope.end };
        let mut cfg = input(vec![use_view(125), consume(0, 150), end, consume(1, 160)]);
        assert_eq!(
            check_at_scope_exit(&proof, &cfg, ArgumentOrder::Declaration, scope),
            Ok(Outcome::Accepted {
                source: 1,
                field: 0,
                end: 160
            })
        );
        assert_eq!(
            check(&proof, &cfg),
            Err(Failure::Invalid(
                "expected borrow end after the complete last use or unused initializer"
            ))
        );

        cfg.arguments[0].span = span(110, 111);
        cfg.arguments[1].span = span(104, 105);
        cfg.events[1] = consume(1, 150);
        assert_eq!(
            check_at_scope_exit(&proof, &cfg, ArgumentOrder::Reversed, scope),
            Ok(Outcome::Rejected {
                code: "L0135",
                local: 1,
                primary: span(155, 156),
                origin: span(104, 105),
                parameter: span(60, 70)
            })
        );

        let cfg = input(vec![end, consume(1, 160)]);
        assert!(matches!(
            check_at_scope_exit(&proof, &cfg, ArgumentOrder::Declaration, scope),
            Ok(Outcome::Accepted { end: 160, .. })
        ));
    }

    #[test]
    fn a_scope_path_requires_one_end_in_order_even_when_an_earlier_move_conflicts() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let scope = span(90, 160);
        let end = |at| Event::End { at };
        for events in [
            vec![],
            vec![end(116)],
            vec![end(159)],
            vec![end(161)],
            vec![end(160), end(160)],
            vec![end(160), consume(1, 140)],
            vec![consume(1, 160), end(160)],
            vec![consume(1, 155), end(160)],
            vec![end(160), consume(1, 155)],
            vec![use_view(155), end(160)],
            vec![consume(1, 120), end(160), use_view(160)],
        ] {
            assert!(
                matches!(
                    check_at_scope_exit(
                        &proof,
                        &input(events.clone()),
                        ArgumentOrder::Declaration,
                        scope
                    ),
                    Err(Failure::Invalid(_))
                ),
                "{events:?}"
            );
        }
        for bad_scope in [span(90, 501), span(98, 98), span(99, 160), span(90, 115)] {
            let cfg = input(vec![end(bad_scope.end)]);
            assert!(
                matches!(
                    check_at_scope_exit(&proof, &cfg, ArgumentOrder::Declaration, bad_scope),
                    Err(Failure::Invalid(_))
                ),
                "{bad_scope:?}"
            );
        }
    }

    #[test]
    fn only_the_selected_argument_survives_normal_return_even_when_both_alias() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let mut cfg = input(vec![
            consume(0, 120),
            use_view(145),
            Event::End { at: 155 },
            consume(1, 160),
        ]);
        assert_eq!(
            check(&proof, &cfg),
            Ok(Outcome::Accepted {
                source: 1,
                field: 0,
                end: 155
            })
        );
        cfg.arguments[1].local = 0;
        assert_eq!(
            check(&proof, &cfg),
            Ok(Outcome::Rejected {
                code: "L0135",
                local: 0,
                primary: span(125, 126),
                origin: span(110, 111),
                parameter: span(60, 70),
            })
        );
    }

    #[test]
    fn an_unused_result_ends_at_its_binding_and_repeated_handoffs_name_both_call_sites() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let mut cfg = input(vec![Event::End { at: 116 }, consume(1, 120)]);
        assert_eq!(
            check(&proof, &cfg),
            Ok(Outcome::Accepted {
                source: 1,
                field: 0,
                end: 116
            })
        );
        cfg.parameters.push(ValueParameter {
            ty: 0,
            mode: Mode::Own,
            span: span(70, 82),
        });
        cfg.events.push(Event::Consume {
            argument: Argument {
                local: 1,
                span: span(155, 156),
                field: None,
                element: None,
                receiver: false,
                name: None,
            },
            parameter: 1,
            statement: span(150, 160),
        });
        assert_eq!(
            check(&proof, &cfg),
            Ok(Outcome::Rejected {
                code: "L0131",
                local: 1,
                primary: span(155, 156),
                origin: span(125, 126),
                parameter: span(70, 82),
            })
        );
    }

    #[test]
    fn end_is_unique_and_exactly_after_the_last_complete_use_statement() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let end = |at| Event::End { at };
        for events in [
            vec![],
            vec![use_view(145)],
            vec![end(115)],
            vec![end(116), end(116)],
            vec![use_view(145), end(151)],
            vec![use_view(145), end(155), use_view(170)],
            vec![use_view(145), consume(0, 160), end(155)],
            vec![consume(1, 120), end(116), use_view(145)],
        ] {
            assert!(
                matches!(
                    check(&proof, &input(events.clone())),
                    Err(Failure::Invalid(_))
                ),
                "{events:?}"
            );
        }
        let cfg = input(vec![use_view(145), use_view(170), end(180)]);
        assert!(matches!(
            check(&proof, &cfg),
            Ok(Outcome::Accepted { end: 180, .. })
        ));
    }

    #[test]
    fn two_view_operands_of_one_statement_end_only_after_the_whole_call() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let use_at = |start, end| Event::Use {
            operand: span(start, end),
            statement: span(145, 165),
        };
        let first = use_at(149, 153);
        let second = use_at(155, 159);
        let end = Event::End { at: 165 };
        assert!(matches!(
            check(&proof, &input(vec![first, second, end, consume(1, 170)])),
            Ok(Outcome::Accepted { end: 165, .. })
        ));
        for bad in [
            vec![second, first, end],
            vec![first, first, end],
            vec![first, use_at(152, 155), end],
            vec![first, end, second],
        ] {
            assert!(matches!(
                check(&proof, &input(bad)),
                Err(Failure::Invalid(_))
            ));
        }
    }

    #[test]
    fn validate_the_entire_typed_caller_before_any_move_conflict() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let bad: &[fn(&mut Input)] = &[
            |i| i.owners[1] = 2,
            |i| i.owners[0] = usize::MAX,
            |i| i.arguments.swap(0, 1),
            |i| i.arguments[0].local = 2,
            |i| i.arguments[0].span = span(98, 99),
            |i| i.arguments[0].element = Some(crate::input::ElementIndex::Unknown),
            |i| i.call.end = 119,
            |i| i.parameters[0].ty = 2,
            |i| i.parameters[0].span = span(500, 501),
            |i| {
                i.events[1] = Event::Use {
                    operand: span(160, 161),
                    statement: span(145, 155),
                }
            },
            |i| i.events.push(consume(2, 170)),
            |i| i.events.push(consume(0, 125)),
        ];
        for change in bad {
            let mut cfg = input(vec![consume(1, 120), use_view(145), Event::End { at: 155 }]);
            change(&mut cfg);
            assert!(matches!(check(&proof, &cfg), Err(Failure::Invalid(_))));
        }
    }

    #[test]
    fn a_copyable_operand_or_a_non_own_parameter_is_outside_the_move_profile() {
        let callee = callee();
        let proof = return_origin::check(&callee).unwrap();
        let mut cfg = input(vec![Event::End { at: 116 }, consume(2, 120)]);
        cfg.owners.push(1);
        cfg.parameters[0].ty = 1;
        assert!(matches!(check(&proof, &cfg), Err(Failure::Unsupported(_))));
        cfg.owners[2] = 0;
        cfg.parameters[0].ty = 0;
        cfg.parameters[0].mode = Mode::Shared;
        assert!(matches!(check(&proof, &cfg), Err(Failure::Unsupported(_))));
    }
}
