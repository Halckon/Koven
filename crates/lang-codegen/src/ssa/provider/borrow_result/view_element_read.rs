//! SPEC-1336：函数读取 `View` 元素时，局部视图绑定不再套用首片的控制流语法门。
use super::*;
use lang_frontend::parser::Item;

/// `fact` 所在函数是否以下标读取 `View` 元素。
///
/// 首片语法门按表达式形状放行控制流，逐一登记元素读取会让 `w[0]` 在 `when`、循环或逻辑运算中
/// 通过检查却无法构建。这类函数只由 refine 路径构建，描述符、来源借用与清理随基本块显式传递，
/// 并由 SSA 校验器逐边核对。没有元素读取的函数维持原有边界。
pub(super) fn in_function(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
) -> bool {
    if !matches!(
        fact.storage(),
        BorrowBindingStorage::NewRangeDescriptor | BorrowBindingStorage::BorrowedCarrierMetadata
    ) || typed.range_element_places().is_empty()
    {
        return false;
    }
    let contains = crate::ssa::unit_lower::span_contains;
    let Some(function) = file
        .ast()
        .items()
        .iter()
        .filter(|(_, node)| {
            matches!(node.payload(), Item::Function { .. })
                && contains(node.span(), fact.marker_span())
        })
        .map(|(_, node)| node.span())
        .min_by_key(|span| span.end() - span.start())
    else {
        return false;
    };
    typed.range_element_places().iter().any(|place| {
        place.expression().source_unit() == fact.binding().source_unit()
            && file
                .ast()
                .expressions()
                .get(place.expression().expression())
                .is_ok_and(|node| contains(function, node.span()))
    })
}

/// 绑定来源须是具名根或其字段路径；两条准入路径共用。
pub(super) fn validate_origin(
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
) -> Result<(), LoweringError> {
    if !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.as_field_path().is_some()) {
        return Err(lowering_error(
            LoweringErrorKind::UnsupportedNode,
            fact.marker_span(),
        ));
    }
    Ok(())
}
