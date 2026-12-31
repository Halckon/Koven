//! `borrow val q = this.xs`：来源是当前接收者的字段链，由 Refine 就地借用该字段。
use super::*;
use lang_frontend::{
    ownership_checking::UnitOwnershipPlace, type_checking::UnitAggregateProjectionKind,
};

type Binding = BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>;

/// 前端以链上第一个字段为根登记来源位置；初始化式须是同一条字段链，或借自外层绑定。
pub(super) fn admitted(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &Binding,
    place: &UnitOwnershipPlace,
) -> bool {
    lexical_child(file, typed, owned, fact)
        || fact.parent().is_none()
            && fact.source_loan().is_none()
            && initializer(file, fact)
                .and_then(|root| chain(file, typed, fact, root))
                .is_some_and(|fields| {
                    fields.split_first().is_some_and(|(root, rest)| {
                        *root == place.root() && place.as_field_path() == Some(rest)
                    })
                })
}

/// 父绑定的整体别名，或它的字段与载荷：`borrow val j = i`、`borrow val n = i.item.name`。
/// 子绑定只在父绑定的存续期内再借出，不带来新的来源；父绑定由自己的准入判断。
fn lexical_child(
    file: &ParsedFile,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &Binding,
) -> bool {
    let bindings = owned.borrow_results().bindings();
    let Some(parent) = fact
        .parent()
        .and_then(|parent| {
            bindings
                .binary_search_by_key(&parent, |binding| binding.binding())
                .ok()
        })
        .map(|index| &bindings[index])
    else {
        return false;
    };
    let unit = fact.binding().source_unit();
    let mut root = initializer(file, fact);
    while let Some(field) =
        root.and_then(|root| typed.aggregate_projection(UnitExpressionId::new(unit, root)))
    {
        root = match field.receiver() {
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                crate::ssa::borrow_result_support::ungroup(
                    file,
                    receiver.expression(),
                    fact.marker_span(),
                )
                .ok()
            }
            UnitAggregateProjectionReceiver::This(_) => None,
        };
    }
    root.is_some_and(|root| matches!(node(file, root), Some(Expression::Name)))
        && fact.source_loan().is_none()
        && [fact, parent].into_iter().all(|binding| {
            binding.storage() == BorrowBindingStorage::BorrowedStorage && !binding.is_cursor()
        })
        && parent.marker_span().start() < fact.marker_span().start()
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

/// 声明的调用借出普通类或 MoveOnly 值类对象，或从字段借出 `String`：`borrow val i = h.it()`、
/// `borrow val n = h.item.name()`。这类绑定只由 Refine 降级，其借用跨分支与循环的存续由 Refine
/// 和校验器核对，不需要旧路线的全函数控制流限制。
pub(super) fn lends_object(typed: &CompilationUnitTypes, fact: &Binding) -> bool {
    typed.symbol_type(fact.binding()).is_some_and(|ty| {
        typed.copyability(ty) == lang_frontend::type_checking::Copyability::MoveOnly
            && match typed.types().get(ty) {
                Some(UnitTypeKind::Nominal { .. }) => true,
                Some(UnitTypeKind::Builtin(BuiltinType::String)) => {
                    matches!(fact.origin(), UnitLoanTarget::Place(place) if !place.is_root())
                }
                _ => false,
            }
    })
}
