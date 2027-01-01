//! Ordinary Map.remove admission; nullable results are not by-value lookups.
use super::*;
use lang_frontend::name_resolution::UnitSymbolId;
use std::collections::BTreeMap;

/// Immutable inputs for the narrow flattened remove path. Build lazily once
/// per Checker, and compare full source-qualified roots (not local ordinals).
pub(in crate::ssa::refine::subset) struct FlattenedRemoveRoots {
    captures: BTreeSet<UnitSymbolId>,
    formals: BTreeMap<UnitSymbolId, usize>,
}

impl FlattenedRemoveRoots {
    fn new(parameters: &[UnitSymbolId], captures: impl Iterator<Item = UnitSymbolId>) -> Self {
        let mut formals = BTreeMap::new();
        for (ordinal, &symbol) in parameters.iter().enumerate() {
            // Preserve the first actual formal, matching the old position query.
            formals.entry(symbol).or_insert(ordinal);
        }
        Self {
            captures: captures.collect(),
            formals,
        }
    }
}

impl Checker<'_, '_> {
    pub(super) fn map_remove(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.map_remove(id) else {
            return false;
        };
        let Some(map_ty) = self.expression_type_of(descriptor.receiver()) else {
            return false;
        };
        let Some((key_ty, value_ty)) = self.map_kv(map_ty) else {
            return false;
        };
        let res_ty = self.c(descriptor.result_type());
        if descriptor.expression() != id
            || descriptor.receiver().source_unit() != self.inputs.source_unit
            || descriptor.key().source_unit() != self.inputs.source_unit
            || self.c(descriptor.key_type()) != key_ty
            || self.c(descriptor.value_type()) != value_ty
            || self.expression_type(expression) != Some(res_ty)
        {
            return false;
        }
        let flattened = matches!(self.kind(value_ty), Some(UnitTypeKind::Nullable(_)));
        let shape_ok = if flattened {
            crate::ssa::lowering_support::flattened_heap_map_remove_source(
                self.inputs.typed,
                key_ty,
                value_ty,
                res_ty,
            ) && self.expression_type_of(descriptor.key()) == Some(key_ty)
                && self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(descriptor.receiver().expression())
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name))
                && self
                    .named_container_binding(descriptor.receiver().expression(), map_ty)
                    .is_some_and(|symbol| self.flattened_map_remove_root(symbol))
        } else {
            (self.scalar(value_ty)
                || matches!(
                    self.kind(value_ty),
                    Some(UnitTypeKind::Builtin(
                        BuiltinType::Float | BuiltinType::Double
                    ))
                )
                || self.range_type(value_ty)
                || self.enum_type(value_ty)
                || self.value_class(value_ty)
                || self.view_inner(value_ty))
                && matches!(self.kind(res_ty), Some(UnitTypeKind::Nullable(inner)) if *inner == value_ty)
        };
        if !shape_ok
            || !matches!(
                self.kind(map_ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::MutableMap,
                    ..
                })
            )
            // The flattened branch has already authenticated an exact mutable
            // named root. Only other shapes use the legacy container gate.
            || (!flattened && !self.mutable_container(descriptor.receiver().expression(), map_ty))
        {
            return false;
        }
        self.note_nullable(res_ty);
        let key = descriptor.key().expression();
        let ok = self.map_query_key(key, key_ty);
        self.migrated |= ok;
        ok
    }

    /// The general parameter_mode also accepts writable captures/persistent
    /// slots. The narrow nullable-remove contract is for an authored ordinary
    /// direct Inout formal or the current function's formed owned local only.
    fn flattened_map_remove_root(
        &self,
        symbol: lang_frontend::name_resolution::UnitSymbolId,
    ) -> bool {
        use crate::ssa::refine::RefineBody;
        use lang_frontend::{
            name_resolution::SymbolKind, ownership_checking::OwnershipBindingKind,
        };

        let inputs = self.inputs;
        if symbol.source_unit() != inputs.source_unit
            || inputs.function_item.is_none()
            || inputs.function_owner.is_some()
            || inputs.receiver.is_some()
            || inputs.direct_capture_worker.is_some()
            || !inputs.substitutions.is_empty()
            || inputs.static_self.is_some()
            || matches!(&inputs.body, RefineBody::Lambda(_))
            // `parameter_mode` previously checked this dynamic lexical set
            // before inspecting captures or formals. Keep that exclusion.
            || self.for_borrowed.contains(&symbol)
        {
            return false;
        }
        let roots = self.flattened_remove_roots.get_or_init(|| {
            FlattenedRemoveRoots::new(
                &inputs.parameters,
                inputs
                    .callables
                    .values()
                    .flat_map(|callable| callable.captures.iter().map(|capture| capture.symbol)),
            )
        });
        // Any capture disqualifies this root, including exclusive captures
        // living in a persistent slot. No separate lives_in_slot scan needed.
        if roots.captures.contains(&symbol) {
            return false;
        }
        if let Some(&index) = roots.formals.get(&symbol) {
            return inputs.modes.get(index) == Some(&ParameterMode::Inout)
                && inputs.binding_symbol_kind(symbol) == Some(SymbolKind::ValueParameter)
                && inputs.owned.binding_kind(symbol) == Some(OwnershipBindingKind::Exclusive);
        }
        inputs.binding_symbol_kind(symbol) == Some(SymbolKind::Variable)
            && inputs.owned.binding_kind(symbol).is_none()
            && inputs
                .owned
                .formed_owned_locals()
                .binary_search(&symbol)
                .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::FlattenedRemoveRoots;
    use crate::ssa::unit_lower_test_support::{analyze, parsed};
    use lang_frontend::{
        name_resolution::{SourceUnitInput, UnitSymbolId},
        source::SourceMap,
        type_checking::standard_environments,
    };
    use std::cell::{Cell, OnceCell};

    #[test]
    fn flattened_remove_root_index_reuses_rows_and_preserves_source_identity() {
        let mut sources = SourceMap::new();
        let (a, first) = parsed(&mut sources, "first.ko", "fun first(x: Int): Unit {}");
        let (b, second) = parsed(&mut sources, "second.ko", "fun second(x: Int): Unit {}");
        let inputs = [
            SourceUnitInput::new("root", "first.ko", a, &first),
            SourceUnitInput::new("root", "second.ko", b, &second),
        ];
        let (env, types) = standard_environments();
        let (names, typed, _) = analyze(&sources, &inputs, &env, &types);
        let formal = |name: &str| {
            let declaration = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|row| row.name() == name)
                .unwrap();
            typed
                .types()
                .signatures()
                .declaration(declaration.id())
                .unwrap()
                .callable()
                .unwrap()
                .parameters()[0]
                .symbol()
                .unwrap()
        };
        let root = formal("first");
        let other = formal("second");
        let foreign = UnitSymbolId::new(other.source_unit(), root.symbol());
        assert_ne!(root, foreign);
        let visits = Cell::new(0);
        let cache = OnceCell::new();
        for _ in 0..64 {
            let rows = cache.get_or_init(|| {
                FlattenedRemoveRoots::new(
                    &[root, foreign, root],
                    [foreign, foreign]
                        .into_iter()
                        .inspect(|_| visits.set(visits.get() + 1)),
                )
            });
            assert!(!rows.captures.contains(&root));
            assert!(rows.captures.contains(&foreign));
            assert_eq!(rows.formals.get(&root), Some(&0));
            assert_eq!(rows.formals.get(&foreign), Some(&1));
        }
        assert_eq!(visits.get(), 2, "capture rows traversed only once");
    }
}
