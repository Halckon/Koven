//! 投影的合并判定：外层与各 lambda 体的内核输入依次检查，按前端的捕获检查次序与循环报告次序
//! 合并为一个判定（SPEC-0990、SPEC-0996、SPEC-1012、SPEC-1017）。
use super::Projection;
use lang_frontend_kernel::Failure;
use lang_frontend_kernel::input::{BlockId, Input, Span};
use lang_frontend_kernel::ownership::check_flow_in_evaluation_order;

impl Projection {
    /// 没有 lambda 体或来源错误时的唯一内核输入；否则须改用 [`Projection::check`]。只有需要
    /// 轨迹的测试使用。中立输入中字段根复核落在实际读取点 `]`，不携带完整下标诊断区间、
    /// 循环与整根替换的报告次序，首错以 [`Projection::check`] 为准。
    pub fn single(&self) -> Result<&Input, String> {
        if !self.return_errors.is_empty() {
            Err("general: projection has a return-origin error; use the combined verdict".into())
        } else if self.lambdas.is_empty() {
            Ok(&self.input)
        } else {
            Err("general: projection has lambda bodies; use the combined verdict".into())
        }
    }

    /// 合并判定：各输入依次检查，任一非拒绝的失败（范围外、输入无效）优先；否则任一拒绝即拒绝，
    /// 取区间最靠前者。整根替换前，右值内实际检查过的 lambda 体拒绝也先于目标冲突。
    ///
    /// 前端在 lambda 形成处先查捕获可用，捕获不可用时报在体内的首次引用处，不再检查这个 lambda 的体
    /// （SPEC-0990）；捕获与持有中的借用冲突时同样（SPEC-1017）：外层因不可用或冲突被拒绝在某个
    /// lambda 区间内时，忽略该 lambda 体的拒绝。体仍照常检查，
    /// 其范围外等非拒绝失败依旧优先；其中嵌套的 lambda 的体同样忽略（SPEC-1010）。循环内形成的
    /// lambda 只在外层的拒绝来自首轮时适用（SPEC-1012）：那时捕获首轮已不可用，前端同样不查体；
    /// 只经回边造成的不可用（如 move 捕获在形成处的移出到下一轮）前端首轮照常检查体。
    ///
    /// 前端的循环体（含其中 lambda 的体）有错误时不做该循环的回边检查（SPEC-0996）：lambda 的体被
    /// 拒绝时，把形成处词法外层的循环头交给外层检查。
    pub fn check(&self) -> Result<(), Failure> {
        let bodies: Vec<_> = self
            .lambdas
            .iter()
            .map(|lambda| {
                check_flow_in_evaluation_order(
                    &lambda.input,
                    &[],
                    &lambda.bodies,
                    &lambda.replacements,
                )
                .0
            })
            .collect();
        let quiet: Vec<BlockId> = self
            .lambdas
            .iter()
            .zip(&bodies)
            .filter(|(_, body)| matches!(body, Err(Failure::Reject { .. })))
            .flat_map(|(lambda, _)| lambda.loops.iter().copied())
            .chain(
                self.return_errors
                    .iter()
                    .flat_map(|error| error.loops.iter().copied()),
            )
            .collect();
        let (mut outer, first_round) =
            check_flow_in_evaluation_order(&self.input, &quiet, &self.bodies, &self.replacements);
        // 同一访问两臂均被内核拒绝。合流保留真臂已有顺序，再追加假臂独有的持有。
        // 仅在整条拒绝精确命中假臂见证时，使用已由内核给出的真臂拒绝。
        if let Err(error) = &mut outer
            && let Some(pair) = &self.selected_conflicts
            && *error == pair[1]
        {
            *error = pair[0].clone();
        }
        // 仅为内核独立拒绝的这次交付补充来源，保留更早的移动或捕获错误。
        if let Err(Failure::Reject {
            code: "CLOSURE_ESCAPE",
            span,
            conflict,
            ..
        }) = &mut outer
            && let Some((at, formed)) = self.selected_escape
            && at == *span
        {
            *conflict = Some(formed);
        }
        let failed_capture = match &outer {
            Err(Failure::Reject { code, span, .. })
                if matches!(
                    *code,
                    "MOVE_UNAVAILABLE"
                        | "LOAN_UNAVAILABLE"
                        | "LOAN_CONFLICT"
                        | "ILLEGAL_OWNED_CAPTURE"
                ) =>
            {
                Some(*span)
            }
            _ => None,
        };
        // 嵌套 move 闭包的捕获由父体判定。L0138 来自静态权限，在首轮就会阻止检查子体。
        let nested: Vec<_> = self
            .lambdas
            .iter()
            .zip(&bodies)
            .filter_map(|(parent, body)| match body {
                Err(Failure::Reject {
                    code: "ILLEGAL_OWNED_CAPTURE",
                    span,
                    ..
                }) => Some((parent.formed, *span)),
                _ => None,
            })
            .collect();
        // 不查体的 lambda 的区间：其中嵌套的 lambda 的体同样不查（前端不进入这个体）。
        let unchecked: Vec<Span> = self
            .lambdas
            .iter()
            .filter(|lambda| {
                let formed = lambda.formed;
                failed_capture.is_some_and(|at| {
                    formed.start <= at.start
                        && at.end <= formed.end
                        && (!lambda.looped || first_round)
                }) || nested.iter().any(|(parent, at)| {
                    parent.start < formed.start
                        && formed.end < parent.end
                        && formed.start <= at.start
                        && at.end <= formed.end
                })
            })
            .map(|lambda| lambda.formed)
            .collect();
        let mut first: Option<Failure> = None;
        let mut target_rhs: Option<Span> = None;
        let mut selected_reads = &self.field_reads;
        let lambdas = self.lambdas.iter().zip(bodies).map(|(lambda, body)| {
            let formed = lambda.formed;
            let skipped = unchecked
                .iter()
                .any(|outer| outer.start <= formed.start && formed.end <= outer.end);
            (
                body,
                skipped,
                Some(formed),
                &lambda.replacements,
                &lambda.field_reads,
            )
        });
        let outer = (outer, false, None, &self.replacements, &self.field_reads);
        for (verdict, unchecked, formed, replacements, reads) in
            std::iter::once(outer).chain(lambdas)
        {
            // 循环中的拒绝按前端的报告次序取位置（SPEC-0978），判定与 check_flow 相同。
            match verdict {
                Ok(()) => {}
                Err(Failure::Reject { .. }) if unchecked => {}
                Err(reject @ Failure::Reject { code, span, .. }) => {
                    let earlier = match &first {
                        None => true,
                        Some(Failure::Reject { span: old, .. }) => span.start < old.start,
                        _ => false,
                    };
                    // 外层先于体，父体先于嵌套体。仅当当前首错确是该形成处所在赋值的目标时让位。
                    let in_rhs = target_rhs
                        .zip(formed)
                        .is_some_and(|(rhs, at)| rhs.start <= at.start && at.end <= rhs.end);
                    if earlier || in_rhs {
                        target_rhs = replacements.iter().find_map(|&(name, rhs)| {
                            (code == "LOAN_CONFLICT" && name == span).then_some(rhs)
                        });
                        selected_reads = reads;
                        first = Some(reject);
                    }
                }
                Err(other) => return Err(other),
            }
        }
        // 先按真实求值位置选出首错。局部槽号只在各自的函数或 lambda 体内有效。
        if let Some(Failure::Reject {
            code: "LOAN_UNAVAILABLE",
            local,
            span,
            ..
        }) = &mut first
            && let Some((_, _, full)) = selected_reads
                .iter()
                .find(|(root, at, _)| root == local && at == span)
        {
            *span = *full;
        }
        // 来源错误不能掩盖对实参、返回读取及其余函数体的流检查。
        first
            .or_else(|| {
                self.return_errors
                    .first()
                    .map(|error| error.failure.clone())
            })
            .map_or(Ok(()), Err)
    }
}
