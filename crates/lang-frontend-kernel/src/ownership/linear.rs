//! 单块正常返回没有合流。沿实际检查次序记录每个空槽最近一次成功交付的位置。
use super::{FlowEvent, FlowPass, FlowState, validate_move_only_flow, visit_block};
use crate::{
    Failure,
    input::{Block, Edge, Input, LocalId, Op, Span},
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
    collect_linear_diagnostics(input)
}

/// 放宽单块多错误检查到 `check_flow` 的局部与操作集合（含 Copyable、Inout/Borrow 形参根、
/// 借用局部、两阶段 receiver、写入、分量移出、逃逸与跨线程捕获），仍要求单块正常返回。
/// 保留原有 `linear_diagnostics` 的窄切片契约不变。
pub fn linear_flow_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    super::validate_locals(input, true)?;
    collect_linear_diagnostics(input)
}

fn single_returning_block(input: &Input) -> Result<&Block, Failure> {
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
    Ok(block)
}

struct LinearCollector {
    prior: Vec<Option<Span>>,
    errors: Vec<LinearRejection>,
}

impl LinearCollector {
    fn new(locals: usize) -> Self {
        Self {
            prior: vec![None; locals],
            errors: Vec::new(),
        }
    }

    fn observe(&mut self, block: &Block, statement: usize, event: FlowEvent) {
        match event {
            FlowEvent::Moved(local, span) => self.prior[local] = Some(span),
            FlowEvent::Forget(local) => self.prior[local] = None,
            FlowEvent::Rejected((span, local, code, conflict)) => {
                // `borrow val x = call(...)` 在投影中拆成 CallUnit + BorrowOpen：
                // 若同一语句区间内的右值求值已对该局部报过拒绝，BorrowOpen 不再重复报第二次不可用。
                let stmt = &block.statements[statement];
                if matches!(stmt.op, Op::BorrowOpen { .. })
                    && code == "LOAN_UNAVAILABLE"
                    && self.errors.iter().any(|prev| {
                        prev.local == local
                            && stmt.span.start <= prev.span.start
                            && prev.span.end <= stmt.span.end
                    })
                {
                    return;
                }
                let prior_move = match code {
                    "MOVE_UNAVAILABLE" | "LOAN_UNAVAILABLE" => self.prior[local],
                    _ => None,
                };
                self.errors.push(LinearRejection {
                    statement,
                    code,
                    local,
                    span,
                    conflict,
                    prior_move,
                });
            }
        }
    }
}

fn collect_linear_diagnostics(input: &Input) -> Result<Vec<LinearRejection>, Failure> {
    let block = single_returning_block(input)?;
    let mut collector = LinearCollector::new(input.locals.len());
    visit_block(
        input,
        block,
        &mut FlowState::entry(input),
        FlowPass::Linear,
        |statement, event| collector.observe(block, statement, event),
    )?;
    Ok(collector.errors)
}

#[cfg(kani)]
#[path = "linear_kani.rs"]
mod kani_proofs;
