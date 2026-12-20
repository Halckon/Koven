//! 单块正常返回没有合流。沿实际检查次序记录每个空槽最近一次成功交付的位置。
use super::{FlowEvent, FlowPass, FlowState, validate_move_only_flow, visit_block};
use crate::{
    Failure,
    input::{Block, Edge, Input, LocalId, Span},
};

/// 单块正常返回流中的一次拒绝，按检查次序记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinearRejection {
    /// 同区间的不同语句仍有独立身份。
    pub statement: usize,
    /// 诊断码。
    pub code: &'static str,
    /// 出错的局部。
    pub local: LocalId,
    /// 出错操作数在源码中的区间。
    pub span: Span,
    /// 关联的冲突位置，没有则为 `None`。
    pub conflict: Option<Span>,
    /// 仅在当前值已被成功交付时提供。未初始化的槽没有来源。
    pub prior_move: Option<Span>,
}

/// 按语句和实参求值顺序返回全部拒绝，失败实参不建立借用或移走值，后续实参继续检查。
/// 结构或存储错误使整次查询失败。旧的首错查询仍按源码区间选取。
pub fn linear_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    validate_move_only_flow(input, true)?;
    let [
        block @ Block {
            edge: Edge::Return, ..
        },
    ] = input.blocks.as_slice()
    else {
        return Err(Failure::Unsupported(
            "linear diagnostics require one returning block",
        ));
    };
    let mut prior = vec![None; input.locals.len()];
    let mut errors = Vec::new();
    visit_block(
        input,
        block,
        &mut FlowState::entry(input),
        FlowPass::Linear,
        |statement, event| match event {
            FlowEvent::Moved(local, span) => prior[local] = Some(span),
            FlowEvent::Forget(local) => prior[local] = None,
            FlowEvent::Rejected((span, local, code, conflict)) => {
                let prior_move = match code {
                    "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => prior[local],
                    _ => None,
                };
                errors.push(LinearRejection {
                    statement,
                    code,
                    local,
                    span,
                    conflict,
                    prior_move,
                });
            }
        },
    )?;
    Ok(errors)
}
