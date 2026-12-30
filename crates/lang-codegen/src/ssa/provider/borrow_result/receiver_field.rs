//! `borrow val q = this.xs`：来源是当前接收者的字段链，由 Refine 就地借用该字段。
use super::*;
use lang_frontend::{
    ownership_checking::UnitOwnershipPlace, type_checking::UnitAggregateProjectionKind,
};

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;

/// 前端以链上第一个字段为根登记来源位置；初始化式须是同一条字段链，或是这种绑定的整体别名。
pub(super) fn admitted(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &Binding,
    place: &UnitOwnershipPlace,
) -> bool {
    let bindings = owned.borrow_results().bindings();
    let mut fact = fact;
    // 每个父绑定都在子绑定之前声明，沿父链上溯必定终止。
    while let Some(parent) = fact.parent() {
        let Ok(index) = bindings.binary_search_by_key(&parent, |binding| binding.binding()) else {
            return false;
        };
        let source = &bindings[index];
        if initializer(file, fact)
            .is_none_or(|root| !matches!(node(file, root), Some(Expression::Name)))
            || source.storage() != BorrowBindingStorage::BorrowedStorage
            || source.origin() != fact.origin()
            || source.marker_span().start() >= fact.marker_span().start()
        {
            return false;
        }
        fact = source;
    }
    fact.source_loan().is_none()
        && initializer(file, fact)
            .and_then(|root| chain(file, typed, fact, root))
            .is_some_and(|fields| {
                fields.split_first().is_some_and(|(root, rest)| {
                    *root == place.root() && place.as_field_path() == Some(rest)
                })
            })
}

fn node(file: &ParsedFile, expression: ExpressionId) -> Option<&Expression> {
    file.ast()
        .expressions()
        .get(expression)
        .ok()
        .map(|node| node.payload())
}

fn initializer(file: &ParsedFile, fact: &Binding) -> Option<ExpressionId> {
    crate::ssa::borrow_result_support::ungroup(
        file,
        fact.initializer().expression(),
        fact.marker_span(),
    )
    .ok()
}

/// `this.f1...fn` 的字段，由外到内；根不是当前接收者时返回 `None`。
fn chain(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    fact: &Binding,
    mut expression: ExpressionId,
) -> Option<Vec<UnitSymbolId>> {
    let unit = fact.binding().source_unit();
    let mut fields = Vec::new();
    loop {
        let field = typed.aggregate_projection(UnitExpressionId::new(unit, expression))?;
        if field.kind() != UnitAggregateProjectionKind::Field {
            return None;
        }
        fields.push(field.field());
        match field.receiver() {
            UnitAggregateProjectionReceiver::This(_) => break,
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != unit {
                    return None;
                }
                expression = crate::ssa::borrow_result_support::ungroup(
                    file,
                    receiver.expression(),
                    fact.marker_span(),
                )
                .ok()?;
                if matches!(node(file, expression)?, Expression::This) {
                    break;
                }
            }
        }
    }
    fields.reverse();
    Some(fields)
}
