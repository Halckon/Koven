//! `move` 闭包整体移入的闭包的环境布局（SPEC-1567）。
use super::{capture_layout::CapturedLayout, *};
use crate::ssa::{
    lowering_support::callable_instances::{CallableKey, SourceToken},
    unit_plan::{UnitCallablePlan, UnitPlannedInstance, captured_callables::captured_initializer},
};
use lang_frontend::{
    ownership_checking::UnitClosureCaptureDescriptor, parser::ParsedFile,
    type_checking::CompilationUnitTypes,
};

enum Moved {
    Lambda((SourceToken, UnitExpressionId)),
    Pointer,
}

/// 被移入的函数值来自本实例的 lambda、函数引用，或所调用工厂的返回值。
fn source(
    token: SourceToken,
    plan: Option<&UnitCallablePlan>,
    names: &ValidatedCompilationUnitNames,
    parsed: &ParsedFile,
    capture: &UnitClosureCaptureDescriptor,
) -> Option<Moved> {
    let id = captured_initializer(names, parsed, capture)?;
    match parsed
        .ast()
        .expressions()
        .get(id.expression())
        .ok()?
        .payload()
    {
        Expression::Lambda { .. } => Some(Moved::Lambda((token, id))),
        Expression::CallableReference { receiver: None, .. } => Some(Moved::Pointer),
        _ => {
            let plan = plan?;
            let (_, _, returned) = plan.direct_callable_return_at(token, id)?;
            Some(match plan.callable(returned.callable())? {
                CallableKey::Lambda { owner, expression } => Moved::Lambda((*owner, *expression)),
                CallableKey::KnownFunction { .. } => Moved::Pointer,
            })
        }
    }
}

pub(super) fn layout(
    (layouts, token): (&CallableLayouts, SourceToken),
    plan: Option<&UnitCallablePlan>,
    names: &ValidatedCompilationUnitNames,
    parsed: &ParsedFile,
    capture: &UnitClosureCaptureDescriptor,
) -> Option<CapturedLayout> {
    match source(token, plan, names, parsed, capture)? {
        Moved::Lambda(key) => layouts
            .get(&key)
            .map(|layout| CapturedLayout::Closure(layout.callable)),
        Moved::Pointer => Some(CapturedLayout::Pointer),
    }
}

/// 布局次序：返回闭包的工厂先于把该闭包移入环境的实例，与声明次序无关。没有这类依赖时保持原次序；
/// 成环的实例保持原次序，取不到布局的捕获随后照常被拒绝。
pub(super) fn order(
    instances: &[UnitPlannedInstance],
    plan: Option<&UnitCallablePlan>,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    parsed_by_source: &[&ParsedFile],
) -> Vec<usize> {
    let by_token: BTreeMap<_, _> = instances
        .iter()
        .enumerate()
        .map(|(index, instance)| (instance.source_token(), index))
        .collect();
    let mut factories = vec![Vec::new(); instances.len()];
    for capture in owned.captures().iter().filter(|capture| {
        matches!(
            typed.types().get(capture.ty()),
            Some(UnitTypeKind::Function { .. })
        )
    }) {
        let unit = capture.lambda().source_unit();
        let Some(parsed) = parsed_by_source.get(unit.index()) else {
            continue;
        };
        for (index, instance) in instances.iter().enumerate() {
            if instance.source_unit() == unit
                && span_contains(instance.span(), capture.reference_span())
                && let Some(Moved::Lambda((owner, _))) =
                    source(instance.source_token(), plan, names, parsed, capture)
                && let Some(&factory) = by_token.get(&owner)
                && factory != index
            {
                factories[index].push(factory);
            }
        }
    }
    let mut ordered = Vec::with_capacity(instances.len());
    let mut seen = vec![false; instances.len()];
    for root in 0..instances.len() {
        // 显式栈的后序遍历：`true` 表示依赖已全部排入。
        let mut stack = vec![(root, false)];
        while let Some((index, ready)) = stack.pop() {
            if ready {
                ordered.push(index);
            } else if !std::mem::replace(&mut seen[index], true) {
                stack.push((index, true));
                stack.extend(factories[index].iter().rev().map(|&next| (next, false)));
            }
        }
    }
    ordered
}
