//! Bound the local preparation to a direct call, not arbitrary uses of its callable.
use crate::{
    name_resolution::{CompilationUnitNames, DeclarationId, Namespace, UnitReferenceTarget},
    parser::{Expression, ParsedFile},
    type_checking::UnitExpressionId,
};

/// Called only after checking the typed direct-call inventory. A standalone
/// reference (including an overload candidate) need not appear in that inventory.
/// Unknown spellings stay out of this bounded staging path.
pub(in crate::ownership_checking::compilation_unit) fn has_only_authored_call_use(
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    declaration: DeclarationId,
    call: UnitExpressionId,
) -> bool {
    let source = call.source_unit();
    if !names
        .index()
        .source_units()
        .get(source.index())
        .is_some_and(|unit| unit.source_id() == parsed.source_id())
    {
        return false;
    }
    let expressions = parsed.ast().expressions();
    let Ok(node) = expressions.get(call.expression()) else {
        return false;
    };
    let Expression::Call { callee, .. } = node.payload() else {
        return false;
    };
    let Ok(name) = expressions.get(*callee) else {
        return false;
    };
    if !matches!(name.payload(), Expression::Name) {
        return false;
    }
    let span = name.span();
    let symbol = names.declaration_symbol(declaration);
    let mut found = false;
    for reference in names.references() {
        let includes_decl = match reference.target() {
            UnitReferenceTarget::Declaration(id) => *id == declaration,
            UnitReferenceTarget::OverloadSet(ids) => ids.contains(&declaration),
            UnitReferenceTarget::Symbol(id) => Some(*id) == symbol,
            UnitReferenceTarget::Symbols(ids) => symbol.is_some_and(|id| ids.contains(&id)),
            _ => false,
        };
        if includes_decl {
            if found
                || reference.source_unit() != source
                || reference.span() != span
                || reference.namespace() != Some(Namespace::Value)
            {
                return false;
            }
            found = true;
        }
    }
    found
}
