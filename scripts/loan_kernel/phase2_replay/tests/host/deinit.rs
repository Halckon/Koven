//! 两个投影分别限制析构体内容，共用声明和语句身份检查。
use super::Source;
use crate::host::message;
use lang_frontend::{
    ast::{ItemId, StatementId},
    parser::Item,
    type_checking::{UnitDeinitDescriptor, UnitItemId, UnitStatementId},
};

pub(super) fn body<'a>(
    source: &Source<'a>,
    member: ItemId,
    descriptor: Option<UnitDeinitDescriptor>,
) -> Result<&'a [StatementId], String> {
    let Item::Deinit { body, .. } = source.ast.items().get(member).map_err(message)?.payload()
    else {
        return Err("missing deinit".into());
    };
    let descriptor = descriptor.ok_or("missing resolved deinit")?;
    if descriptor.item() != UnitItemId::new(source.unit, member)
        || descriptor.body() != UnitStatementId::new(source.unit, *body)
    {
        return Err("deinit must resolve to this body".into());
    }
    source.block(*body)
}
