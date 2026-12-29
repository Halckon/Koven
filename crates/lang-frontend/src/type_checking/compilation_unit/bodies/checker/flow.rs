//! SPEC-0197 compilation-unit type-test 与稳定 place 流事实。

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use crate::{
    ast::{ExpressionId, TypeRefId},
    diagnostic::codes,
    name_resolution::{
        Namespace, ReferenceTarget, ScopeKind, SourceUnitId, SymbolKind, UnitReferenceTarget,
        UnitSymbolId,
    },
    parser::{BinaryOperator, Expression, Item, NameMarker, PrefixOperator, VariableKind},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, NominalKind, TypeCheckingError, UnitTypeId,
        UnitTypeKind, UnitTypeRefId, UnitTypeTable,
    },
};

use super::{BodyChecker, ExpressionCheck};

mod snapshot;
use snapshot::Snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum FlowKey {
    Symbol(UnitSymbolId),
    This,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlowFact {
    Narrowed(UnitTypeId),
    // A guard proves payload access without retyping a later is, when or call.
    GuardPayload(UnitTypeId),
}

impl FlowFact {
    // A guard proves field access, not that the whole value has a case type.
    // Joining it with a stronger proof of the same case retains only access.
    fn common(self, other: Self) -> Option<Self> {
        match (self, other) {
            (Self::Narrowed(a), Self::GuardPayload(b))
            | (Self::GuardPayload(a), Self::Narrowed(b)) => {
                (a == b).then_some(Self::GuardPayload(a))
            }
            _ => (self == other).then_some(self),
        }
    }
}

/// Narrowings in the current body state. Snapshots share an unchanged map.
#[derive(Clone, Default)]
pub(super) struct FlowFacts(Snapshot<FlowFact>);

impl FlowFacts {
    fn set(&mut self, key: FlowKey, ty: Option<FlowFact>) -> usize {
        let copies = self.0.set(key, ty);
        #[cfg(test)]
        crate::type_checking::short_circuit_cost_tests::record_flow_fact_copies(copies);
        copies
    }

    pub(super) fn get(&self, key: &FlowKey) -> Option<&UnitTypeId> {
        match self.0.get(*key)? {
            FlowFact::Narrowed(ty) => Some(ty),
            FlowFact::GuardPayload(_) => None,
        }
    }

    pub(super) fn guarded_payload(&self, key: FlowKey) -> Option<UnitTypeId> {
        match self.0.get(key)? {
            FlowFact::GuardPayload(ty) => Some(*ty),
            FlowFact::Narrowed(_) => None,
        }
    }

    pub(super) fn insert(&mut self, key: FlowKey, ty: UnitTypeId) {
        self.set(key, Some(FlowFact::Narrowed(ty)));
    }

    pub(super) fn insert_if_absent(&mut self, key: FlowKey, ty: UnitTypeId) {
        if self.get(&key).is_none() {
            self.insert(key, ty);
        }
    }

    pub(super) fn remove(&mut self, key: &FlowKey) {
        self.set(*key, None);
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn extend(&mut self, facts: BTreeMap<FlowKey, UnitTypeId>) {
        for (key, ty) in facts {
            self.insert(key, ty);
        }
    }

    pub(super) fn with_conditions(
        &self,
        types: &UnitTypeTable,
        conditions: &BTreeMap<FlowKey, UnitTypeId>,
    ) -> Self {
        let mut result = self.clone();
        result.apply_conditions(types, conditions);
        result
    }

    pub(super) fn apply_conditions(
        &mut self,
        types: &UnitTypeTable,
        conditions: &BTreeMap<FlowKey, UnitTypeId>,
    ) {
        for (&key, &ty) in conditions {
            match self.get(&key).copied() {
                None => self.insert(key, ty),
                Some(existing) => match merge_narrowing(types, existing, ty) {
                    Some(merged) => self.insert(key, merged),
                    None => self.remove(&key),
                },
            }
        }
    }

    pub(super) fn intersect(&self, other: &Self) -> Self {
        let (joined, _visits) = self.0.join(&other.0, false, FlowFact::common);
        #[cfg(test)]
        crate::type_checking::short_circuit_cost_tests::record_flow_merge_visits(0, _visits);
        Self(joined)
    }
}

#[derive(Default)]
pub(super) struct FlowVersions {
    versions: Snapshot<u64>,
    // Snapshots usually differ only in which tracked bindings are pending.
    tracked_mutables: Arc<BTreeSet<FlowKey>>,
    pending_mutables: BTreeSet<FlowKey>,
}

impl Clone for FlowVersions {
    fn clone(&self) -> Self {
        #[cfg(test)]
        crate::type_checking::short_circuit_cost_tests::record_pending_snapshot_keys(
            self.pending_mutables.len(),
        );
        Self {
            versions: self.versions.clone(),
            tracked_mutables: Arc::clone(&self.tracked_mutables),
            pending_mutables: self.pending_mutables.clone(),
        }
    }
}

impl FlowVersions {
    fn set_version(&mut self, key: FlowKey, version: Option<u64>) -> usize {
        let copies = self.versions.set(key, version);
        #[cfg(test)]
        crate::type_checking::short_circuit_cost_tests::record_flow_version_copies(copies);
        copies
    }

    pub(super) fn copy_version_from(&mut self, key: FlowKey, other: &Self) {
        self.set_version(key, other.versions.get(key).copied());
    }

    pub(super) fn share_versions_from(&mut self, other: &Self) {
        self.versions = other.versions.clone();
    }

    pub(super) fn versions_changed(&self, before: &Self) -> bool {
        self.versions != before.versions
    }

    pub(super) fn restore_bypassed_writes<'a>(
        &mut self,
        facts: &mut FlowFacts,
        before_facts: &FlowFacts,
        before: &Self,
        bypassed: impl IntoIterator<Item = &'a FlowKey>,
    ) {
        for &key in bypassed {
            #[cfg(test)]
            crate::type_checking::short_circuit_cost_tests::record_bypassed_restore_key();
            let previous = before.versions.get(key).copied();
            let current = self.versions.get(key).copied();
            if crate::type_checking::flow_effects::result_edges::can_restore_bypassed_version(
                previous, current,
            ) {
                if let Some(&fact) = before_facts.get(&key) {
                    facts.insert_if_absent(key, fact);
                }
                self.set_version(key, previous);
            }
        }
    }

    pub(super) fn clear(&mut self) {
        self.versions = Snapshot::default();
        self.tracked_mutables = Arc::default();
        self.pending_mutables.clear();
    }

    pub(super) fn declare_mutable(&mut self, symbol: UnitSymbolId, pending: bool) {
        let key = FlowKey::Symbol(symbol);
        if !self.tracks_mutable(key) {
            Arc::make_mut(&mut self.tracked_mutables).insert(key);
        }
        self.replace_pending(key, pending);
    }

    pub(super) fn replace_pending(&mut self, key: FlowKey, pending: bool) {
        if !pending {
            self.pending_mutables.remove(&key);
        } else if self.tracks_mutable(key) {
            self.pending_mutables.insert(key);
        }
    }

    pub(super) fn mutable_is_pending(&self, symbol: UnitSymbolId) -> bool {
        self.pending_mutables.contains(&FlowKey::Symbol(symbol))
    }

    pub(super) fn merge_pending(&mut self, other: &Self) {
        if !Arc::ptr_eq(&self.tracked_mutables, &other.tracked_mutables) {
            Arc::make_mut(&mut self.tracked_mutables)
                .extend(other.tracked_mutables.iter().copied());
        }
        self.pending_mutables
            .extend(other.pending_mutables.iter().copied());
    }

    pub(super) fn take_pending_from(&mut self, other: Self) {
        self.tracked_mutables = other.tracked_mutables;
        self.pending_mutables = other.pending_mutables;
    }

    pub(super) fn tracks_mutable(&self, key: FlowKey) -> bool {
        self.tracked_mutables.contains(&key)
    }

    pub(super) fn pending_keys(&self) -> impl Iterator<Item = FlowKey> + '_ {
        let keys = self.pending_mutables.iter().copied();
        #[cfg(test)]
        let keys = keys.inspect(|_| {
            crate::type_checking::short_circuit_cost_tests::record_pending_scan_keys(1);
        });
        keys
    }

    pub(super) fn mark_pending(&mut self, keys: impl IntoIterator<Item = FlowKey>) -> bool {
        let mut changed = false;
        for key in keys {
            if self.tracks_mutable(key) {
                changed |= self.pending_mutables.insert(key);
            }
        }
        changed
    }

    pub(super) fn clear_pending(&mut self) {
        #[cfg(test)]
        crate::type_checking::short_circuit_cost_tests::record_pending_scan_keys(
            self.pending_mutables.len(),
        );
        self.pending_mutables.clear();
    }

    pub(super) fn set_pending_keys(&mut self, keys: impl IntoIterator<Item = FlowKey>) {
        self.clear_pending();
        self.mark_pending(keys);
    }
}

pub(super) fn merge_flow_versions(left: &FlowVersions, right: &FlowVersions) -> FlowVersions {
    let (versions, _visits) = left
        .versions
        .join(&right.versions, true, |a, b| Some(a.max(b)));
    #[cfg(test)]
    crate::type_checking::short_circuit_cost_tests::record_flow_merge_visits(_visits, 0);
    let mut merged = FlowVersions {
        versions,
        tracked_mutables: Arc::clone(&left.tracked_mutables),
        pending_mutables: left.pending_mutables.clone(),
    };
    merged.merge_pending(right);
    merged
}

pub(super) type ConditionFacts = (BTreeMap<FlowKey, UnitTypeId>, BTreeMap<FlowKey, UnitTypeId>);

pub(super) fn collect_stable_flow_symbols(checker: &BodyChecker<'_>) -> BTreeSet<UnitSymbolId> {
    let mut stable = BTreeSet::new();
    for unit in checker.names.source_units() {
        let source = unit.source_unit();
        let resolution = unit.resolution();
        let mutable = checker
            .file(source)
            .ast()
            .items()
            .iter()
            .filter_map(|(_, node)| match node.payload() {
                Item::Variable {
                    kind: VariableKind::Var | VariableKind::BorrowVar(_),
                    name: NameMarker::Present(span),
                    ..
                } => checker
                    .symbol_at(source, *span, Namespace::Value)
                    .map(UnitSymbolId::symbol),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let mut captured_mutable = BTreeSet::new();
        for reference in resolution.references() {
            let ReferenceTarget::Symbol(symbol) = reference.target() else {
                continue;
            };
            if !mutable.contains(symbol) {
                continue;
            }
            let declaration_scope = resolution.symbols()[symbol.index()].scope();
            let mut current = Some(reference.scope());
            while let Some(scope) = current {
                if scope == declaration_scope {
                    break;
                }
                if resolution.scopes()[scope.index()].kind() == ScopeKind::Lambda {
                    captured_mutable.insert(*symbol);
                    break;
                }
                current = resolution.scopes()[scope.index()].parent();
            }
        }
        stable.extend(resolution.symbols().iter().filter_map(|symbol| {
            let eligible = match symbol.kind() {
                // `for` 与局部解构只引入不可改写的绑定，等同 local `val`；每轮重新绑定，
                // 事实由循环作用域恢复，不会跨轮。
                SymbolKind::ValueParameter
                | SymbolKind::LambdaParameter
                | SymbolKind::ForBinding
                | SymbolKind::DestructuringBinding => true,
                SymbolKind::Variable => {
                    resolution.scopes()[symbol.scope().index()].kind() != ScopeKind::File
                }
                _ => false,
            };
            (eligible && !captured_mutable.contains(&symbol.id()))
                .then_some(UnitSymbolId::new(source, symbol.id()))
        }));
    }
    stable
}

impl BodyChecker<'_> {
    pub(super) fn flow_version(&self, key: FlowKey) -> u64 {
        self.flow_versions
            .versions
            .get(key)
            .copied()
            .unwrap_or_default()
    }

    pub(super) fn invalidate_flow_key(&mut self, key: FlowKey) {
        let _fact_copies = self.flow_facts.set(key, None);
        // MAX is a permanent invalid source witness, never a reusable snapshot version.
        let version = self.flow_version(key);
        let _version_copies = if version != u64::MAX {
            self.flow_versions.set_version(key, Some(version + 1))
        } else {
            0
        };
        #[cfg(test)]
        crate::type_checking::short_circuit_cost_tests::record_invalidation_copies(
            _version_copies,
            _fact_copies,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_type_test(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        operator_span: Span,
        type_ref: TypeRefId,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let actual = self.check_expression(source, expression, None, None, return_type)?;
        let target = self.resolve_type_test_ref(source, type_ref, Some(actual.ty))?;
        if !self.is_error(actual.ty)
            && !self.is_error(target)
            && !self.valid_type_test_relation(actual.ty, target)
        {
            let target_span = self
                .file(source)
                .ast()
                .type_refs()
                .get(type_ref)
                .map_err(TypeCheckingError::from)?
                .span();
            self.emit_maybe_label(
                codes::INVALID_TYPE_TEST,
                "type test target is not runtime-testable from the operand type",
                operator_span,
                Some(target_span),
                "invalid type-test target",
            )?;
        }
        Ok(ExpressionCheck {
            ty: self.builtin(BuiltinType::Boolean),
            falls_through: actual.falls_through,
        })
    }

    pub(super) fn condition_facts(
        &self,
        source: SourceUnitId,
        id: ExpressionId,
    ) -> Result<ConditionFacts, CompilationUnitTypeError> {
        enum Pending {
            Negate,
            Right(BinaryOperator, ExpressionId, ExpressionId),
            Join(BinaryOperator, ExpressionId, ExpressionId, ConditionFacts),
        }
        let ast = self.file(source).ast();
        let mut next = id;
        // Leave each frame on the heap until its children have supplied their facts.
        let mut pending = Vec::new();
        loop {
            #[cfg(test)]
            crate::type_checking::short_circuit_cost_tests::record_condition_visit();
            let payload = ast
                .expressions()
                .get(next)
                .map_err(TypeCheckingError::from)?
                .payload();
            let mut facts = match *payload {
                Expression::Group { expression } => {
                    next = expression;
                    continue;
                }
                Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand,
                    ..
                } => {
                    pending.push(Pending::Negate);
                    next = operand;
                    continue;
                }
                Expression::Binary {
                    left,
                    operator: operator @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
                    right,
                    ..
                } => {
                    pending.push(Pending::Right(operator, left, right));
                    next = left;
                    continue;
                }
                _ => self.atomic_condition_facts(source, payload)?,
            };
            loop {
                match pending.pop() {
                    None => return Ok(facts),
                    Some(Pending::Negate) => std::mem::swap(&mut facts.0, &mut facts.1),
                    Some(Pending::Right(operator, left, right)) => {
                        pending.push(Pending::Join(operator, left, right, facts));
                        next = right;
                        break;
                    }
                    Some(Pending::Join(operator, left, right, left_facts)) => {
                        facts = self.join_logical_condition_facts(
                            source, operator, left, left_facts, right, facts,
                        )?;
                    }
                }
            }
        }
    }

    pub(super) fn join_logical_condition_facts(
        &self,
        source: SourceUnitId,
        operator: BinaryOperator,
        left: ExpressionId,
        (mut left_true, mut left_false): ConditionFacts,
        right: ExpressionId,
        (right_true, right_false): ConditionFacts,
    ) -> Result<ConditionFacts, CompilationUnitTypeError> {
        // Only the facts on the edge reaching the right operand can be invalidated.
        let carried = if operator == BinaryOperator::LogicalAnd {
            &mut left_true
        } else {
            &mut left_false
        };
        if !carried.is_empty() {
            #[cfg(test)]
            crate::type_checking::short_circuit_cost_tests::record_condition_write_scan();
            let writes = self.expression_flow_writes(source, right)?;
            carried.retain(|key, _| !writes.contains(key));
        }
        let types = self.signatures.types();
        let (left_yes, left_no) =
            self.parts
                .structural_boolean_outcomes_at(source, self.file(source), left);
        let (right_yes, right_no) =
            self.parts
                .structural_boolean_outcomes_at(source, self.file(source), right);
        if operator == BinaryOperator::LogicalAnd {
            let when_true = extend_facts(types, &left_true, &right_true);
            let when_false = match (left_no, right_no) {
                (true, true) => {
                    let right_false_path = extend_facts(types, &left_true, &right_false);
                    intersect_facts(&left_false, &right_false_path)
                }
                (true, false) => left_false,
                (false, true) => extend_facts(types, &left_true, &right_false),
                (false, false) => BTreeMap::new(),
            };
            Ok((when_true, when_false))
        } else {
            let when_true = match (left_yes, right_yes) {
                (true, true) => {
                    let right_true_path = extend_facts(types, &left_false, &right_true);
                    intersect_facts(&left_true, &right_true_path)
                }
                (true, false) => left_true,
                (false, true) => extend_facts(types, &left_false, &right_true),
                (false, false) => BTreeMap::new(),
            };
            let when_false = extend_facts(types, &left_false, &right_false);
            Ok((when_true, when_false))
        }
    }

    fn atomic_condition_facts(
        &self,
        source: SourceUnitId,
        payload: &Expression,
    ) -> Result<ConditionFacts, CompilationUnitTypeError> {
        match *payload {
            Expression::TypeTest {
                expression,
                negated,
                type_ref,
                ..
            } => {
                let mut positive = BTreeMap::new();
                let target = self
                    .parts
                    .type_ref_types
                    .get(&UnitTypeRefId::new(source, type_ref))
                    .copied()
                    .or_else(|| {
                        self.signatures
                            .type_ref_type(UnitTypeRefId::new(source, type_ref))
                    });
                let actual = self
                    .parts
                    .expression_types
                    .get(&super::UnitExpressionId::new(source, expression))
                    .copied();
                if let (Some(key), Some(actual), Some(target)) =
                    (self.stable_flow_key(source, expression), actual, target)
                    && !self.is_error(actual)
                    && !self.is_error(target)
                    && self.valid_type_test_relation(actual, target)
                {
                    positive.insert(key, target);
                }
                if negated {
                    Ok((BTreeMap::new(), positive))
                } else {
                    Ok((positive, BTreeMap::new()))
                }
            }
            Expression::Binary {
                left,
                operator,
                right,
                ..
            } if matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) => {
                self.null_comparison_facts(source, left, operator, right)
            }
            _ => Ok((BTreeMap::new(), BTreeMap::new())),
        }
    }

    /// A direct positive Result case test in the left operand of `||` has a
    /// singleton false edge. Publish it only while checking that RHS; the
    /// normal condition joins and the separate diverging-guard payload fact
    /// must not be changed by this bounded proof.
    pub(super) fn logical_rhs_conditions<'a>(
        &mut self,
        source: SourceUnitId,
        mut left: ExpressionId,
        operator: BinaryOperator,
        ordinary: &'a BTreeMap<FlowKey, UnitTypeId>,
    ) -> Result<Cow<'a, BTreeMap<FlowKey, UnitTypeId>>, CompilationUnitTypeError> {
        use super::when::CoverageAtom;
        if operator != BinaryOperator::LogicalOr || !ordinary.is_empty() {
            return Ok(Cow::Borrowed(ordinary));
        }
        let (operand, type_ref) = loop {
            let node = self
                .file(source)
                .ast()
                .expressions()
                .get(left)
                .map_err(TypeCheckingError::from)?;
            match *node.payload() {
                Expression::Group { expression } => left = expression,
                Expression::TypeTest {
                    expression,
                    type_ref,
                    negated: false,
                    ..
                } => break (expression, type_ref),
                _ => return Ok(Cow::Borrowed(ordinary)),
            }
        };
        let Some(key @ FlowKey::Symbol(symbol)) = self.stable_flow_key(source, operand) else {
            return Ok(Cow::Borrowed(ordinary));
        };
        let symbols = self.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols();
        if !matches!(
            symbols[symbol.symbol().index()].kind(),
            SymbolKind::Variable | SymbolKind::ValueParameter
        ) || self.flow_versions.tracks_mutable(key)
            || self.flow_facts.get(&key).is_some()
            || self.flow_facts.guarded_payload(key).is_some()
        {
            return Ok(Cow::Borrowed(ordinary));
        }
        let Some(&actual) = self
            .parts
            .expression_types
            .get(&super::UnitExpressionId::new(source, operand))
        else {
            return Ok(Cow::Borrowed(ordinary));
        };
        let type_ref = UnitTypeRefId::new(source, type_ref);
        let Some(target) = self
            .parts
            .type_ref_types
            .get(&type_ref)
            .copied()
            .or_else(|| self.signatures.type_ref_type(type_ref))
        else {
            return Ok(Cow::Borrowed(ordinary));
        };
        let Some(&UnitTypeKind::EnumCase { root, case }) = self.signatures.types().get(target)
        else {
            return Ok(Cow::Borrowed(ordinary));
        };
        // Nonnullable, unrefined root; authenticate the host-authorized
        // declaration, not a user enum spelling or a raw case tag.
        if actual != root || !self.is_builtin_result_value(root) {
            return Ok(Cow::Borrowed(ordinary));
        }
        let Some(mut domain) = self.closed_domain(root) else {
            return Ok(Cow::Borrowed(ordinary));
        };
        if domain.len() != 2 || !domain.contains(&CoverageAtom::Case(case)) {
            return Ok(Cow::Borrowed(ordinary));
        }
        domain.retain(|atom| *atom != CoverageAtom::Case(case));
        let facts = self.facts_for_single_case(Some(root), Some(key), &domain)?;
        Ok(Cow::Owned(facts))
    }

    /// Only the false edge of a positive, diverging guard survives. Reuse
    /// the closed enum domain, without constructing a disjunctive flow fact.
    pub(super) fn retain_guard_complement(
        &mut self,
        source: SourceUnitId,
        mut condition: ExpressionId,
        positive: &BTreeMap<FlowKey, UnitTypeId>,
    ) -> Result<(), CompilationUnitTypeError> {
        use super::when::CoverageAtom;
        let operand = loop {
            let node = self
                .file(source)
                .ast()
                .expressions()
                .get(condition)
                .map_err(TypeCheckingError::from)?;
            match *node.payload() {
                Expression::Group { expression } => condition = expression,
                Expression::TypeTest {
                    expression,
                    negated: false,
                    ..
                } => break expression,
                _ => return Ok(()),
            }
        };
        let Some(key @ FlowKey::Symbol(symbol)) = self.stable_flow_key(source, operand) else {
            return Ok(());
        };
        let symbols = self.names.source_units()[symbol.source_unit().index()]
            .resolution()
            .symbols();
        // SPEC-1522：形参、`for` 与解构绑定和局部 `val` 是同类稳定 place（Guide 06）。
        if matches!(
            symbols[symbol.symbol().index()].kind(),
            SymbolKind::Variable
                | SymbolKind::ValueParameter
                | SymbolKind::LambdaParameter
                | SymbolKind::ForBinding
                | SymbolKind::DestructuringBinding
        ) && !self.flow_versions.tracks_mutable(key)
            && self.flow_facts.get(&key).is_none()
            && let Some(&target) = positive.get(&key)
            && let Some(&UnitTypeKind::EnumCase { root, case }) =
                self.signatures.types().get(target)
            && self
                .parts
                .expression_types
                .get(&super::UnitExpressionId::new(source, operand))
                == Some(&root)
            && let Some(mut domain) = self.closed_domain(root)
            && domain.len() == 2
        {
            domain.retain(|atom| *atom != CoverageAtom::Case(case));
            let facts = self.facts_for_single_case(Some(root), Some(key), &domain)?;
            if let Some(&ty) = facts.get(&key) {
                self.flow_facts.set(key, Some(FlowFact::GuardPayload(ty)));
            }
        }
        Ok(())
    }

    pub(super) fn stable_flow_key(
        &self,
        source: SourceUnitId,
        id: ExpressionId,
    ) -> Option<FlowKey> {
        self.flow_root(source, id)
            .filter(|&key| self.is_stable_flow_root(key))
    }

    pub(super) fn pending_flow_key(
        &self,
        source: SourceUnitId,
        id: ExpressionId,
    ) -> Option<FlowKey> {
        self.flow_root(source, id)
            .filter(|&key| self.flow_versions.tracks_mutable(key))
    }

    pub(super) fn is_stable_flow_root(&self, key: FlowKey) -> bool {
        match key {
            FlowKey::Symbol(symbol) => self.indexes.stable_flow_symbols.contains(&symbol),
            FlowKey::This => self.current_receiver.is_some(),
        }
    }

    pub(super) fn flow_root(&self, source: SourceUnitId, id: ExpressionId) -> Option<FlowKey> {
        let node = self.file(source).ast().expressions().get(id).ok()?;
        match node.payload() {
            Expression::Group { expression } => self.flow_root(source, *expression),
            Expression::This => Some(FlowKey::This),
            Expression::Name => {
                let UnitReferenceTarget::Symbol(symbol) =
                    self.reference(source, node.span(), Namespace::Value)?
                else {
                    return None;
                };
                Some(FlowKey::Symbol(*symbol))
            }
            _ => None,
        }
    }

    pub(super) fn valid_type_test_relation(&self, actual: UnitTypeId, target: UnitTypeId) -> bool {
        match self.signatures.types().get(target) {
            Some(UnitTypeKind::EnumCase { root, .. }) => {
                match self.signatures.types().get(actual) {
                    Some(UnitTypeKind::EnumCase {
                        root: actual_root, ..
                    }) => actual_root == root,
                    Some(UnitTypeKind::Nominal { .. }) => actual == *root,
                    Some(UnitTypeKind::Nullable(inner)) => *inner == *root,
                    _ => false,
                }
            }
            Some(UnitTypeKind::Nominal { declaration, .. }) => {
                let is_interface = self
                    .signatures
                    .declaration(*declaration)
                    .and_then(|signature| signature.nominal())
                    .is_some_and(|nominal| nominal.kind() == NominalKind::Interface);
                !is_interface
                    && (actual == target
                        || matches!(
                            self.signatures.types().get(actual),
                            Some(UnitTypeKind::Nullable(inner)) if *inner == target
                        ))
            }
            _ => false,
        }
    }
}

fn merge_narrowing(
    types: &UnitTypeTable,
    existing: UnitTypeId,
    addition: UnitTypeId,
) -> Option<UnitTypeId> {
    if existing == addition {
        return Some(addition);
    }
    if matches!(
        types.get(addition),
        Some(UnitTypeKind::EnumCase { root, .. }) if *root == existing
    ) {
        return Some(addition);
    }
    if matches!(
        types.get(existing),
        Some(UnitTypeKind::EnumCase { root, .. }) if *root == addition
    ) {
        return Some(existing);
    }
    None
}

fn extend_facts(
    types: &UnitTypeTable,
    baseline: &BTreeMap<FlowKey, UnitTypeId>,
    additions: &BTreeMap<FlowKey, UnitTypeId>,
) -> BTreeMap<FlowKey, UnitTypeId> {
    let mut result = baseline.clone();
    for (&key, &ty) in additions {
        match result.get(&key).copied() {
            None => {
                result.insert(key, ty);
            }
            Some(existing) => match merge_narrowing(types, existing, ty) {
                Some(merged) => {
                    result.insert(key, merged);
                }
                None => {
                    result.remove(&key);
                }
            },
        }
    }
    result
}

fn intersect_facts(
    left: &BTreeMap<FlowKey, UnitTypeId>,
    right: &BTreeMap<FlowKey, UnitTypeId>,
) -> BTreeMap<FlowKey, UnitTypeId> {
    left.iter()
        .filter_map(|(key, ty)| (right.get(key) == Some(ty)).then_some((*key, *ty)))
        .collect()
}
