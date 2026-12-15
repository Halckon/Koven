//! SPEC-0967（Guide v0.85）：唯一候选调用中，lambda 结果补解类型实参的第二段推导。
//!
//! 第一段（receiver 与非 lambda 实参的结构匹配）沿用既有预检；本模块按源码顺序逐个处理被推迟的
//! lambda：参数类型代入已有解后完全确定、而结果类型仍含未解类型参数时，以参数类型作为 expected
//! 检查 lambda，并把其 `(P…) -> R` 类型作为已定型实参交给既有实例化。不回溯，冲突与未解仍由实例化
//! 报 L0140；参数类型含未解变量或返回类型已确定的 lambda 保持原有推迟路径。

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    name_resolution::{SourceUnitId, UnitSymbolId},
    parser::{CallArgument, Expression},
    source::Span,
    type_checking::{CompilationUnitTypeError, UnitExpressionId, UnitTypeId, UnitTypeKind},
};

use super::super::type_graph::substitute;
use super::{
    BodyChecker, CallCandidate,
    generic::{ArgumentFlow, PrecheckedArguments},
};

impl BodyChecker<'_> {
    /// 第二段：返回补解后的预检结果；没有任何 lambda 参与补解时返回 `None`。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn infer_lambda_results(
        &mut self,
        source: SourceUnitId,
        return_type: UnitTypeId,
        template: &CallCandidate,
        mapping: &[usize],
        arguments: &[CallArgument],
        callee_span: Span,
        base: &PrecheckedArguments,
    ) -> Result<Option<PrecheckedArguments>, CompilationUnitTypeError> {
        if base.postponed.is_empty() || template.type_parameters.is_empty() {
            return Ok(None);
        }
        let mut candidate = template.clone();
        let owner = self.specialize_member_owner(&mut candidate)?;
        if !owner.is_empty()
            && self
                .substitute_candidate_types(&mut candidate, &owner)?
                .is_some()
        {
            return Ok(None);
        }
        let parameters = candidate
            .type_parameters
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let mut types = base.types.clone();
        let mut postponed = base.postponed.clone();
        let mut changed = false;
        for (index, argument) in arguments.iter().enumerate() {
            if !postponed.contains_key(&index) {
                continue;
            }
            let Some(formal) = mapping
                .get(index)
                .and_then(|&parameter| candidate.parameters.get(parameter))
                .cloned()
            else {
                continue;
            };
            let Some(UnitTypeKind::Function {
                move_only,
                parameters: formal_parameters,
                ..
            }) = self.signatures.types().get(formal.ty).cloned()
            else {
                continue;
            };
            if !self.lambda_shape_fits(source, argument, formal_parameters.len(), move_only) {
                continue;
            }
            // 冲突的部分解留给实例化按既有规则报告，不在这里提前补解。
            let Some(solved) =
                self.partial_lambda_solution(&candidate, mapping, &types, &parameters, callee_span)
            else {
                break;
            };
            let unsolved = parameters
                .iter()
                .copied()
                .filter(|parameter| !solved.contains_key(parameter))
                .collect::<BTreeSet<_>>();
            let expected = substitute(
                self.signatures.types_mut(),
                formal.ty,
                &solved,
                &mut BTreeMap::new(),
            )?;
            let Some(UnitTypeKind::Function {
                parameters: expected_parameters,
                return_type: expected_return,
                ..
            }) = self.signatures.types().get(expected).cloned()
            else {
                continue;
            };
            let contains = |checker: &Self, ty| {
                checker
                    .first_contained_unit_parameter(ty, &unsolved, &mut BTreeSet::new())
                    .is_some()
            };
            // 参数类型未定时不从 body 猜（实例化报 L0140）；返回类型已定时按普通 expected 检查。
            if expected_parameters
                .iter()
                .any(|parameter| contains(self, parameter.ty()))
                || !contains(self, expected_return)
            {
                continue;
            }
            let flow = postponed.remove(&index).expect("postponed lambda flow");
            types[index] = Some(self.check_result_lambda(
                source,
                argument,
                expected,
                formal.span,
                return_type,
                flow,
            )?);
            changed = true;
        }
        Ok(changed.then_some(PrecheckedArguments { types, postponed }))
    }

    /// 在 lambda 原位置的 flow 输入下检查它，并请求 lambda 检查按 body 定型结果类型。
    fn check_result_lambda(
        &mut self,
        source: SourceUnitId,
        argument: &CallArgument,
        expected: UnitTypeId,
        expected_span: Option<Span>,
        return_type: UnitTypeId,
        flow: ArgumentFlow,
    ) -> Result<UnitTypeId, CompilationUnitTypeError> {
        let facts = std::mem::replace(&mut self.flow_facts, flow.facts);
        let versions = std::mem::replace(&mut self.flow_versions, flow.versions);
        // expected 只交给 lambda 自身：外层不能再按含未解类型参数的结果类型比较。
        self.lambda_results.target =
            Some((UnitExpressionId::new(source, argument.value), expected));
        let result = self.check_loop_paths(flow.ordinary, flow.pending, |checker| {
            checker.check_expression(source, argument.value, None, expected_span, return_type)
        });
        self.lambda_results.target = None;
        self.flow_facts = facts;
        self.flow_versions = versions;
        Ok(result?.ty)
    }

    /// 由 receiver 与已定型实参求部分解；出现冲突时返回 `None`。
    fn partial_lambda_solution(
        &self,
        candidate: &CallCandidate,
        mapping: &[usize],
        types: &[Option<UnitTypeId>],
        parameters: &BTreeSet<UnitSymbolId>,
        callee_span: Span,
    ) -> Option<BTreeMap<UnitSymbolId, UnitTypeId>> {
        let mut solved = BTreeMap::new();
        let mut origins = BTreeMap::new();
        let mut ignored = Vec::new();
        // receiver 模板与第一段同源：范围扩展优先，其次可信扩展（SPEC-0971 的 `map` 依赖后者求 `T`）。
        let receiver = self
            .range_extension_receiver_types(candidate)
            .or_else(|| self.trusted_extension_receiver_types(candidate));
        let arguments = mapping
            .iter()
            .zip(types)
            .filter_map(|(&parameter, actual)| {
                actual.map(|actual| (candidate.parameters[parameter].ty, actual))
            });
        for (template, actual) in receiver.into_iter().chain(arguments) {
            if self.is_error(actual) {
                return None;
            }
            self.infer_unit_type_arguments_tracking(
                template,
                actual,
                parameters,
                &mut solved,
                &mut origins,
                callee_span,
                &mut Some(&mut ignored),
            )
            .ok()?;
        }
        Some(solved)
    }

    /// 试探期间：`parameter` 只出现在某个推迟 lambda 对应 Function 形参的结果位置时可由第二段补解。
    pub(super) fn lambda_result_pending(
        &self,
        source: SourceUnitId,
        candidate: &CallCandidate,
        mapping: &[usize],
        arguments: &[CallArgument],
        inference_types: &[Option<UnitTypeId>],
        parameter: UnitSymbolId,
    ) -> bool {
        if !self.lambda_results.probing {
            return false;
        }
        let requested = BTreeSet::from([parameter]);
        arguments.iter().enumerate().any(|(index, argument)| {
            inference_types.get(index).copied().flatten().is_none()
                && self.is_lambda_syntax(source, argument.value)
                && mapping
                    .get(index)
                    .and_then(|&formal| candidate.parameters.get(formal))
                    .and_then(|formal| match self.signatures.types().get(formal.ty) {
                        Some(UnitTypeKind::Function { return_type, .. }) => Some(*return_type),
                        _ => None,
                    })
                    .is_some_and(|result| {
                        self.first_contained_unit_parameter(
                            result,
                            &requested,
                            &mut BTreeSet::new(),
                        )
                        .is_some()
                    })
        })
    }

    /// lambda 的语法形状（参数个数、`move`）与 Function 形参相容；不相容者留给既有诊断。
    fn lambda_shape_fits(
        &self,
        source: SourceUnitId,
        argument: &CallArgument,
        arity: usize,
        move_only: bool,
    ) -> bool {
        let mut expression = argument.value;
        loop {
            let Ok(node) = self.file(source).ast().expressions().get(expression) else {
                return false;
            };
            match node.payload() {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Lambda {
                    parameters,
                    arrow_span,
                    move_span,
                    ..
                } => {
                    return (!move_only || move_span.is_some())
                        && if arrow_span.is_some() {
                            parameters.len() == arity
                        } else {
                            arity <= 1
                        };
                }
                _ => return false,
            }
        }
    }
}
