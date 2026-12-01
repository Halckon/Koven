//! 核对词法资源的实际类体，使 Own 参数退出时调用的用户析构也在本切片内。
use super::Source;
use crate::host::message;
use lang_frontend::{
    name_resolution::DeclarationId,
    parser::{ClassifierKind, Expression, Item, VariableKind},
    type_checking::{BuiltinType, UnitAggregateProjectionReceiver, UnitItemId, UnitStatementId},
};

pub(super) fn check(source: &Source<'_>, id: DeclarationId) -> Result<(), String> {
    let decl = source
        .names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == id)
        .ok_or("missing resource declaration")?;
    let unit = source.unit;
    let Item::Classifier(class) = source.item(decl.root())? else {
        return Err("requires a direct resource class".into());
    };
    let nominal = source
        .typed
        .signatures()
        .declaration(id)
        .and_then(|d| d.nominal())
        .ok_or("missing nominal signature")?;
    let constructor = class
        .primary_constructor
        .as_ref()
        .ok_or("missing primary constructor")?;
    let [field] = nominal.fields() else {
        return Err("requires one stored field".into());
    };
    if !matches!(class.kind, ClassifierKind::Class { .. })
        || !class.type_parameters.is_empty()
        || !class.supertypes.is_empty()
        || !matches!(constructor.fields.as_slice(), [f] if f.kind == VariableKind::Val)
        || source.builtin(BuiltinType::String)? != field.ty()
    {
        return Err("requires a non-generic resource with a stored val String".into());
    }
    let body = class.body.as_ref().ok_or("missing resource body")?;
    let [member] = body.members.as_slice() else {
        return Err("requires only deinit in the resource body".into());
    };
    let Item::Deinit { body, .. } = source.ast.items().get(*member).map_err(message)?.payload()
    else {
        return Err("missing deinit".into());
    };
    let descriptor = nominal.deinit().ok_or("missing resolved deinit")?;
    if descriptor.item() != UnitItemId::new(unit, *member)
        || descriptor.body() != UnitStatementId::new(unit, *body)
    {
        return Err("deinit must resolve to this body".into());
    }
    let [statement] = source.block(*body)? else {
        return Err("requires one deinit print".into());
    };
    let value = source.print_operand(source.expr_statement(*statement)?)?;
    let Expression::Member {
        receiver,
        safe: false,
        ..
    } = source.expression(value)?.payload()
    else {
        return Err("deinit must print its own stored field".into());
    };
    let projection = source
        .typed
        .aggregate_projection(source.id(value))
        .ok_or("missing deinit field projection")?;
    if !matches!(source.expression(*receiver)?.payload(), Expression::This)
        || projection.field() != field.symbol()
        || projection.receiver()
            != UnitAggregateProjectionReceiver::Expression(source.id(*receiver))
    {
        return Err("deinit must read the selected constructor field through this".into());
    }
    Ok(())
}
