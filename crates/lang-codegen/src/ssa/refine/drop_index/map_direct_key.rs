//! Source/loan seal for the narrow independent owned String key of requireValue.
use super::{
    RefineDropIndex, SourceUnitId, UnitExpressionId, UnitLoanFact, UnitLoanTarget, UnitSymbolId,
};
use lang_frontend::{
    ast::ItemId,
    name_resolution::{DeclarationId, SymbolKind, ValidatedCompilationUnitNames},
    ownership_checking::LoanKind,
    parser::{Item, NameMarker, ParsedFile, VariableKind},
    source::Span,
    type_checking::{CompilationUnitTypes, UnitTypeId},
};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct SourceRows {
    immutable_local: HashMap<Span, bool>,
    immutable_field: HashMap<Span, Option<ItemId>>,
}

impl SourceRows {
    fn build(parsed: &ParsedFile) -> Self {
        let mut rows = Self::default();
        for (item, node) in parsed.ast().items().iter() {
            match node.payload() {
                Item::Variable {
                    kind,
                    name: NameMarker::Present(name),
                    ..
                } => {
                    rows.immutable_local
                        .entry(*name)
                        .and_modify(|old| *old = false)
                        .or_insert(*kind == VariableKind::Val);
                }
                Item::Classifier(class) => {
                    if let Some(constructor) = &class.primary_constructor {
                        for field in &constructor.fields {
                            if let NameMarker::Present(name) = field.name {
                                rows.immutable_field
                                    .entry(name)
                                    .and_modify(|old| *old = None)
                                    .or_insert((field.kind == VariableKind::Val).then_some(item));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        rows
    }
}

impl RefineDropIndex {
    /// A narrowed nullable owner is not an ordinary concrete local key source.
    pub(in crate::ssa) fn direct_map_key_nonnullable_owner(
        &self,
        typed: &CompilationUnitTypes,
        owner: UnitSymbolId,
        parent: UnitExpressionId,
        key: UnitExpressionId,
        owner_ty: UnitTypeId,
    ) -> bool {
        typed.symbol_type(owner) == Some(owner_ty)
            && [parent, key].into_iter().all(|expression| {
                self.fresh_non_null_use(expression, typed.non_null_uses())
                    .is_none()
            })
    }

    /// Resolve the actual immutable local and primary-constructor field through
    /// the canonical source roster and source-qualified symbol identity. Index
    /// AST declarations only once per source, preserving ambiguous rows as false.
    pub(in crate::ssa::refine) fn direct_map_key_source(
        &self,
        parsed: &ParsedFile,
        names: &ValidatedCompilationUnitNames,
        unit: SourceUnitId,
        owner: UnitSymbolId,
        nominal: DeclarationId,
        field: UnitSymbolId,
    ) -> bool {
        let source = parsed.source_id();
        let names = names.names();
        let (Some(canonical), Some(local), Some(declaration)) = (
            names.index().source_units().get(unit.index()),
            names.source_units().get(unit.index()),
            names.index().declarations().get(nominal.index()),
        ) else {
            return false;
        };
        if canonical.id() != unit
            || canonical.source_id() != source
            || local.source_unit() != unit
            || owner.source_unit() != unit
            || field.source_unit() != unit
            || declaration.id() != nominal
            || declaration.source_unit() != unit
            || declaration.name_span().source_id() != source
        {
            return false;
        }
        let (Some(owner_row), Some(field_row)) = (
            local.resolution().symbols().get(owner.symbol().index()),
            local.resolution().symbols().get(field.symbol().index()),
        ) else {
            return false;
        };
        if owner_row.id() != owner.symbol()
            || owner_row.kind() != SymbolKind::Variable
            || field_row.id() != field.symbol()
            || owner_row.span().source_id() != source
            || field_row.span().source_id() != source
        {
            return false;
        }
        let mut sources = self.map_direct_keys.borrow_mut();
        let rows = sources
            .entry((unit, source))
            .or_insert_with(|| SourceRows::build(parsed));
        rows.immutable_local.get(&owner_row.span()) == Some(&true)
            && rows.immutable_field.get(&field_row.span()) == Some(&Some(declaration.root()))
    }

    /// The intrinsic has exactly two real shared call loans: named Map root
    /// and independent direct heap-field key. Reject missing, duplicate and
    /// overlapping roots without first-row or type-only reconstruction.
    pub(in crate::ssa) fn direct_map_key_loan_rows(
        &self,
        call: UnitExpressionId,
        receiver: UnitExpressionId,
        key: UnitExpressionId,
        roots: (UnitSymbolId, UnitSymbolId, UnitSymbolId),
        rows: &[UnitLoanFact],
    ) -> bool {
        let (map_owner, key_owner, field) = roots;
        if map_owner == key_owner
            || call.source_unit() != receiver.source_unit()
            || call.source_unit() != key.source_unit()
            || map_owner.source_unit() != call.source_unit()
            || key_owner.source_unit() != call.source_unit()
            || field.source_unit() != call.source_unit()
            || self.call_loan_count(call, rows) != 2
        {
            return false;
        }
        let (Some(map), Some(key)) = (
            self.exact_call_loan(call, receiver, rows),
            self.exact_call_loan(call, key, rows),
        ) else {
            return false;
        };
        map.kind() == LoanKind::Shared
            && key.kind() == LoanKind::Shared
            && matches!(map.target(),UnitLoanTarget::Place(place) if place.root()==map_owner && place.is_root())
            && matches!(key.target(),UnitLoanTarget::Place(place) if place.root()==key_owner && place.as_field_path()==Some(&[field][..]))
    }
}
