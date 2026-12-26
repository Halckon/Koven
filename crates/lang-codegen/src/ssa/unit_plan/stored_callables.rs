//! 存入 `Result` 载荷的 lambda（SPEC-1383）。
//!
//! 载荷在取出后才被调用，调用点只有 callable view，没有 route 可以选中这个 lambda。它的 thunk 随
//! 构造一起生成，因此 body 用到的资源类型要在构造所在的实例里登记析构。
use std::collections::BTreeSet;

use lang_frontend::{
    name_resolution::{DeclarationId, ValidatedCompilationUnitNames},
    ownership_checking::UnitCallableOrigin,
    parser::{Expression, ParsedFile},
    type_checking::{CompilationUnitTypes, UnitConstructionTarget, UnitExpressionId, UnitTypeKind},
};

use super::{UnitFunctionTemplate, UnitLoweringFacts, span_contains};

/// 本实例中直接写在 `Ok`/`Err` 实参里，或经局部绑定存入载荷的 lambda。
pub(super) fn result_lambdas(
    typed: &CompilationUnitTypes,
    owned: &dyn UnitLoweringFacts,
    names: &ValidatedCompilationUnitNames,
    parsed: &ParsedFile,
    template: &UnitFunctionTemplate,
) -> BTreeSet<UnitExpressionId> {
    let mut lambdas = BTreeSet::new();
    let Some(result) = names.builtin_result_declaration() else {
        return lambdas;
    };
    let expressions = parsed.ast().expressions();
    for construction in typed.constructions() {
        let id = construction.expression();
        if id.source_unit() != template.source_unit
            || !is_result_case(
                typed,
                construction.target(),
                construction.result_type(),
                result,
            )
            || !expressions
                .get(id.expression())
                .is_ok_and(|node| span_contains(template.span, node.span()))
        {
            continue;
        }
        for argument in construction.arguments() {
            if !matches!(
                typed.types().get(argument.parameter_type()),
                Some(UnitTypeKind::Function { .. })
            ) {
                continue;
            }
            let value = argument.argument();
            if let Some(UnitCallableOrigin::Lambda(lambda)) =
                owned.callable_origin(value).map(|fact| fact.origin())
            {
                lambdas.insert(lambda);
            }
            let Ok(root) = expressions.get(value.expression()) else {
                continue;
            };
            // `if`/`when` 实参的各分支都可能提供载荷。
            lambdas.extend(
                expressions
                    .iter()
                    .filter(|(_, node)| {
                        matches!(node.payload(), Expression::Lambda { .. })
                            && span_contains(root.span(), node.span())
                    })
                    .map(|(expression, _)| UnitExpressionId::new(template.source_unit, expression)),
            );
        }
    }
    lambdas.retain(|&lambda| owned.closure(lambda).is_some() && owned.lambda_was_entered(lambda));
    lambdas
}

fn is_result_case(
    typed: &CompilationUnitTypes,
    target: UnitConstructionTarget,
    ty: lang_frontend::type_checking::UnitTypeId,
    result: DeclarationId,
) -> bool {
    matches!(target, UnitConstructionTarget::EnumCase(_))
        && matches!(typed.types().get(ty),
            Some(UnitTypeKind::Nominal { declaration, .. }) if *declaration == result)
}
