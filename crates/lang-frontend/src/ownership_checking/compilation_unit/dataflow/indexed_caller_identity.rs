//! Bind the observed caller body to a real ordinary declaration, never a guessed entry.
use super::{Checker, borrow_result::authored_item};
use crate::{
    name_resolution::{DeclarationId, SymbolKind},
    parser::{Item, NameMarker},
    type_checking::{UnitCallableTarget, UnitItemId},
};

impl Checker<'_> {
    pub(super) fn indexed_caller_declaration(&self, item: UnitItemId) -> Option<DeclarationId> {
        let unit = item.source_unit();
        let index = self.names.index();
        if unit != self.source_unit
            || index.source_units().get(unit.index())?.source_id() != self.parsed.source_id()
        {
            return None;
        }
        let Item::Function {
            name: NameMarker::Present(name),
            extension_receiver: None,
            type_parameters,
            ..
        } = self.parsed.ast().items().get(item.item()).ok()?.payload()
        else {
            return None;
        };
        if !type_parameters.is_empty() {
            return None;
        }
        let declarations = index.declarations();
        let start = declarations.partition_point(|row| row.source_unit().index() < unit.index());
        let mut exact = declarations[start..]
            .iter()
            .take_while(|row| row.source_unit() == unit)
            .filter(|row| {
                row.kind() == SymbolKind::Function
                    && row.name_span() == *name
                    && authored_item(self.parsed, row.root()) == Some(item.item())
            });
        let declaration = exact.next()?.id();
        if exact.next().is_some() {
            return None;
        }
        let signature = self.typed.signatures().declaration(declaration)?;
        let callable = signature.callable()?;
        (signature.declaration() == declaration
            && self.names.declaration_symbol(declaration) == Some(signature.symbol())
            && signature.symbol().source_unit() == unit
            && callable.target() == UnitCallableTarget::Declaration(declaration)
            && callable.name_span() == *name
            && callable.receiver().is_none()
            && callable.extension_receiver_symbol().is_none()
            && callable.type_parameters().is_empty()
            && callable.has_body())
        .then_some(declaration)
    }
}
