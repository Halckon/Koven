//! 闭包以 `move` 移入或只读借用的另一个闭包（SPEC-1567、SPEC-1568）。函数类型不含环境布局，布局只能取自不可变局部的初始化式。
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{SymbolKind, ValidatedCompilationUnitNames},
    ownership_checking::{
        ClosureCaptureEffect, ClosureCaptureMode, LoanKind, UnitClosureCaptureDescriptor,
        UnitClosureCaptureSource,
    },
    parser::{Expression, Item, NameMarker, ParsedFile, VariableKind},
    type_checking::{CompilationUnitTypes, UnitExpressionId, UnitTypeKind},
};

use super::UnitLoweringFacts;

/// 被整体移入环境或只读借用的函数值，其 `val` 局部的初始化式（去掉分组）。可变绑定与形参没有唯一布局。
pub(in crate::ssa) fn captured_initializer(
    names: &ValidatedCompilationUnitNames,
    parsed: &ParsedFile,
    capture: &UnitClosureCaptureDescriptor,
) -> Option<UnitExpressionId> {
    let UnitClosureCaptureSource::Symbol(symbol) = capture.source() else {
        return None;
    };
    if !matches!(
        (capture.mode(), capture.effect(), capture.borrow_kind()),
        (ClosureCaptureMode::Owned, ClosureCaptureEffect::Move, None)
            | (
                ClosureCaptureMode::Shared,
                ClosureCaptureEffect::Borrow,
                Some(LoanKind::Shared)
            )
    ) || capture.lambda().source_unit() != symbol.source_unit()
    {
        return None;
    }
    let declared = names
        .names()
        .source_units()
        .get(symbol.source_unit().index())?
        .resolution()
        .symbols()
        .get(symbol.symbol().index())
        .filter(|declared| declared.kind() == SymbolKind::Variable)?
        .span();
    let mut initializer: ExpressionId =
        parsed
            .ast()
            .items()
            .iter()
            .find_map(|(_, item)| match item.payload() {
                Item::Variable {
                    kind: VariableKind::Val,
                    name: NameMarker::Present(name),
                    initializer,
                    ..
                } if *name == declared => Some(*initializer),
                _ => None,
            })?;
    while let Expression::Group { expression } =
        parsed.ast().expressions().get(initializer).ok()?.payload()
    {
        initializer = *expression;
    }
    Some(UnitExpressionId::new(symbol.source_unit(), initializer))
}

/// 捕获的函数值能否取得唯一布局。
pub(super) fn known(
    names: &ValidatedCompilationUnitNames,
    parsed: &[&ParsedFile],
    capture: &UnitClosureCaptureDescriptor,
) -> bool {
    parsed
        .get(capture.lambda().source_unit().index())
        .is_some_and(|parsed| captured_initializer(names, parsed, capture).is_some())
}

/// 选中的闭包会调用并析构它捕获的闭包，因此后者的函数体同样需要登记析构。
pub(super) fn extend_selected(
    selected: &mut BTreeSet<UnitExpressionId>,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    names: &ValidatedCompilationUnitNames,
    parsed: &ParsedFile,
) {
    let mut pending: Vec<_> = selected.iter().copied().collect();
    while let Some(lambda) = pending.pop() {
        for capture in owned.captures().iter().filter(|capture| {
            capture.lambda() == lambda
                && matches!(
                    typed.types().get(capture.ty()),
                    Some(UnitTypeKind::Function { .. })
                )
        }) {
            if let Some(inner) = captured_initializer(names, parsed, capture)
                && owned.closure(inner).is_some()
                && selected.insert(inner)
            {
                pending.push(inner);
            }
        }
    }
}
