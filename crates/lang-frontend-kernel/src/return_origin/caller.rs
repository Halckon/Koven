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
mod tests;

#[cfg(kani)]
mod kani_proofs;
