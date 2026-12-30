//! SPEC-0197 compilation-unit null comparison 与非空 flow facts。

use std::collections::BTreeMap;

use crate::{
    ast::ExpressionId,
    name_resolution::{SourceUnitId, SymbolKind, UnitSymbolId},
    parser::{BinaryOperator, Expression, LiteralKind, PrefixOperator},
    type_checking::{
        BuiltinType, CompilationUnitTypeError, TypeCheckingError, UnitMapIterationDescriptor,
        UnitNonNullUseDescriptor, UnitNullComparisonDescriptor, UnitStatementId, UnitTypeId,
        UnitTypeKind,
    },
};

use super::{BodyChecker, UnitExpressionId, flow::ConditionFacts, flow::FlowFacts, flow::FlowKey};

impl BodyChecker<'_> {
    /// Read-only literal classification for comparisons and When selectors.
    pub(super) fn is_null_comparison_literal(
        &self,
        source: SourceUnitId,
        mut expression: ExpressionId,
    ) -> Result<bool, CompilationUnitTypeError> {
        loop {
            let node = self
                .file(source)
                .ast()
                .expressions()
                .get(expression)
                .map_err(TypeCheckingError::from)?;
            match node.payload() {
                Expression::Group { expression: inner } => expression = *inner,
                Expression::Literal(LiteralKind::Null) => return Ok(true),
                _ => return Ok(false),
            }
        }
    }

    // Keep the read narrowed; only the literal null receives storage's expected type.
    pub(super) fn null_comparison_expected(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
        read_type: UnitTypeId,
    ) -> Option<UnitTypeId> {
        if matches!(
            self.signatures.types().get(read_type),
            Some(UnitTypeKind::Nullable(_))
        ) {
            return Some(read_type);
        }
        if matches!(
            self.signatures.types().get(read_type),
            Some(UnitTypeKind::Error | UnitTypeKind::Deferred(_))
        ) {
            return None;
        }
        let FlowKey::Symbol(symbol) = self.stable_flow_key(source, expression)? else {
            return None;
        };
        let declared = self
            .parts
            .symbol_types
            .get(&symbol)
            .copied()
            .or_else(|| self.signatures.symbol_type(symbol))?;
        let UnitTypeKind::Nullable(inner) = self.signatures.types().get(declared)? else {
            return None;
        };
        let matches_inner = *inner == read_type
            || matches!(
                self.signatures.types().get(read_type),
                Some(UnitTypeKind::EnumCase { root, .. }) if *root == *inner
            );
        (matches_inner && self.flow_facts.get(&FlowKey::Symbol(symbol)) == Some(&read_type))
            .then_some(declared)
    }

    pub(super) fn record_nullable_facts(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        narrowed_type: UnitTypeId,
    ) {
        self.record_non_null_use(source, expression, narrowed_type);
        self.record_null_comparison(source, expression);
    }

    fn record_non_null_use(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        narrowed_type: UnitTypeId,
    ) {
        let Some(FlowKey::Symbol(symbol)) = self.stable_flow_key(source, expression) else {
            return;
        };
        let Some(active_type) = self.flow_facts.get(&FlowKey::Symbol(symbol)).copied() else {
            return;
        };
        let Some(declared_type) = self
            .parts
            .symbol_types
            .get(&symbol)
            .copied()
            .or_else(|| self.signatures.symbol_type(symbol))
        else {
            return;
        };
        let Some(UnitTypeKind::Nullable(inner)) = self.signatures.types().get(declared_type) else {
            return;
        };
        if *inner != narrowed_type || active_type != narrowed_type {
            return;
        }
        let string_when_subject =
            self.record_nullable_when_use(source, expression, symbol, declared_type, narrowed_type);
        self.parts
            .nullable
            .non_null_uses
            .push(UnitNonNullUseDescriptor::new(
                UnitExpressionId::new(source, expression),
                symbol,
                declared_type,
                narrowed_type,
                string_when_subject,
            ));
    }

    /// 区分“形成时已非空”与“body 内判空”：只有前者能在 lambda 入口取出内值。
    /// 重复检查同一 body 时以最后一次为准，循环头失效的收窄不会残留。
    pub(super) fn record_lambda_entry_non_null(
        &mut self,
        body: UnitStatementId,
        first_use: usize,
        entry: &FlowFacts,
    ) {
        let nullable = &mut self.parts.nullable;
        let symbols = nullable
            .non_null_uses
            .get(first_use..)
            .unwrap_or_default()
            .iter()
            .filter(|usage| {
                entry.get(&FlowKey::Symbol(usage.symbol())) == Some(&usage.narrowed_type())
            })
            .map(|usage| usage.symbol())
            .collect();
        nullable.lambda_entry_non_null.insert(body, symbols);
    }

    fn record_null_comparison(&mut self, source: SourceUnitId, expression: ExpressionId) {
        let Ok(node) = self.file(source).ast().expressions().get(expression) else {
            return;
        };
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = node.payload()
        else {
            return;
        };
        if !matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) {
            return;
        }
        let candidate = match (
            self.is_null_comparison_literal(source, *left),
            self.is_null_comparison_literal(source, *right),
        ) {
            (Ok(true), Ok(false)) => *right,
            (Ok(false), Ok(true)) => *left,
            _ => return,
        };
        let Some(FlowKey::Symbol(symbol)) = self.stable_flow_key(source, candidate) else {
            return;
        };
        let Some(nullable_type) = self
            .parts
            .symbol_types
            .get(&symbol)
            .copied()
            .or_else(|| self.signatures.symbol_type(symbol))
        else {
            return;
        };
        if !matches!(
            self.signatures.types().get(nullable_type),
            Some(UnitTypeKind::Nullable(_))
        ) {
            return;
        }
        self.parts
            .nullable
            .null_comparisons
            .push(UnitNullComparisonDescriptor::new(
                UnitExpressionId::new(source, expression),
                symbol,
                nullable_type,
                *operator == BinaryOperator::NotEqual,
            ));
    }

    /// Record observations only on Boolean branch leaves of If or subjectless When.
    pub(super) fn record_map_value_presence(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) {
        let Some((iteration, callable_depth, loop_depth)) = self.active_map_presence.last() else {
            return;
        };
        if *callable_depth != self.callable_loop_bases.len()
            || *loop_depth != self.loop_depth
            || iteration.statement().source_unit() != source
        {
            return;
        }
        let iteration = *iteration;
        let mut pending = vec![expression];
        while let Some(expression) = pending.pop() {
            let Ok(node) = self.file(source).ast().expressions().get(expression) else {
                continue;
            };
            match node.payload() {
                Expression::Group { expression: inner }
                | Expression::Prefix {
                    operator: PrefixOperator::Not,
                    operand: inner,
                    ..
                } => pending.push(*inner),
                Expression::Binary {
                    left,
                    operator: operator @ (BinaryOperator::LogicalAnd | BinaryOperator::LogicalOr),
                    right,
                    ..
                } => {
                    if self
                        .parts
                        .expression_falls_through
                        .get(&UnitExpressionId::new(source, *left))
                        != Some(&false)
                        && !self.indexes.syntactic_boolean_outcomes[source.index()]
                            .rhs_is_bypassed(*left, *operator)
                    {
                        pending.push(*right);
                    }
                    pending.push(*left);
                }
                _ => self.record_map_value_presence_leaf(source, expression, iteration),
            }
        }
    }

    fn record_map_value_presence_leaf(
        &mut self,
        source: SourceUnitId,
        expression: ExpressionId,
        iteration: UnitMapIterationDescriptor,
    ) {
        let file = self.file(source);
        let Ok(node) = file.ast().expressions().get(expression) else {
            return;
        };
        let Expression::Binary {
            left,
            operator,
            right,
            ..
        } = node.payload()
        else {
            return;
        };
        if !matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual) {
            return;
        }
        let operand = match (
            file.ast()
                .expressions()
                .get(*left)
                .ok()
                .map(|node| node.payload()),
            file.ast()
                .expressions()
                .get(*right)
                .ok()
                .map(|node| node.payload()),
        ) {
            (Some(Expression::Literal(LiteralKind::Null)), Some(Expression::Name)) => *right,
            (Some(Expression::Name), Some(Expression::Literal(LiteralKind::Null))) => *left,
            _ => return,
        };
        let Ok(operand_node) = file.ast().expressions().get(operand) else {
            return;
        };
        if !matches!(operand_node.payload(), Expression::Name)
            || self.flow_root(source, operand) != Some(FlowKey::Symbol(iteration.value_binding()))
            || self
                .parts
                .expression_types
                .get(&UnitExpressionId::new(source, operand))
                != Some(&iteration.value_type())
            || !matches!(self.signatures.types().get(iteration.value_type()), Some(UnitTypeKind::Nullable(inner))
                if matches!(self.signatures.types().get(*inner), Some(UnitTypeKind::Builtin(BuiltinType::String))))
        {
            return;
        }
        self.parts.nullable.map_value_presence.insert(
            UnitExpressionId::new(source, expression),
            (
                UnitNullComparisonDescriptor::new(
                    UnitExpressionId::new(source, expression),
                    iteration.value_binding(),
                    iteration.value_type(),
                    *operator == BinaryOperator::NotEqual,
                ),
                iteration.statement(),
            ),
        );
    }

    pub(super) fn null_comparison_facts(
        &self,
        source: SourceUnitId,
        left: ExpressionId,
        operator: BinaryOperator,
        right: ExpressionId,
    ) -> Result<ConditionFacts, CompilationUnitTypeError> {
        let candidate = match (
            self.is_null_comparison_literal(source, left)?,
            self.is_null_comparison_literal(source, right)?,
        ) {
            (true, false) => right,
            (false, true) => left,
            _ => return Ok((BTreeMap::new(), BTreeMap::new())),
        };
        let Some(key) = self.stable_flow_key(source, candidate) else {
            return Ok((BTreeMap::new(), BTreeMap::new()));
        };
        let Some(ty) = self
            .parts
            .expression_types
            .get(&UnitExpressionId::new(source, candidate))
            .copied()
        else {
            return Ok((BTreeMap::new(), BTreeMap::new()));
        };
        let Some(UnitTypeKind::Nullable(inner)) = self.signatures.types().get(ty) else {
            return Ok((BTreeMap::new(), BTreeMap::new()));
        };
        let positive = BTreeMap::from([(key, *inner)]);
        if operator == BinaryOperator::NotEqual {
            Ok((positive, BTreeMap::new()))
        } else {
            Ok((BTreeMap::new(), positive))
        }
    }
}

impl BodyChecker<'_> {
    /// 来源能力只描述 typed 候选，合法整体移动仍由 ownership 判断。
    pub(super) fn non_null_assertion_source_category(
        &self,
        source: SourceUnitId,
        expression: ExpressionId,
    ) -> Result<crate::type_checking::NullableWhenSubjectCategory, CompilationUnitTypeError> {
        use crate::{
            name_resolution::{Namespace, UnitReferenceTarget},
            type_checking::{
                NullableWhenSubjectCategory as Category, ParameterMode, UnitAggregateProjectionKind,
            },
        };
        let node = self
            .file(source)
            .ast()
            .expressions()
            .get(expression)
            .map_err(crate::type_checking::TypeCheckingError::from)?;
        if let Expression::Group { expression } = node.payload() {
            return self.non_null_assertion_source_category(source, *expression);
        }
        let key = UnitExpressionId::new(source, expression);
        if self
            .parts
            .element_places
            .iter()
            .any(|place| place.expression() == key)
            || self
                .parts
                .range_element_places
                .iter()
                .any(|place| place.expression() == key)
        {
            return Ok(Category::ContainerElement);
        }
        if self.parts.aggregate_projections.iter().any(|place| {
            place.expression() == key && place.kind() == UnitAggregateProjectionKind::Field
        }) {
            return Ok(Category::OrdinaryField);
        }
        let mode = match node.payload() {
            Expression::Name => match self.reference(source, node.span(), Namespace::Value) {
                Some(UnitReferenceTarget::Symbol(symbol))
                    if self.lexical_borrow_bindings.contains(symbol)
                        // 循环元素与分量以共享借用交付。
                        || self.is_for_binding(*symbol) =>
                {
                    return Ok(Category::BorrowRoot);
                }
                Some(UnitReferenceTarget::Symbol(symbol)) => {
                    self.parts.parameter_modes.get(symbol).copied().or_else(|| {
                        self.signatures
                            .declarations()
                            .iter()
                            .flat_map(|declaration| {
                                declaration.callable().into_iter().chain(
                                    declaration.nominal().into_iter().flat_map(|nominal| {
                                        nominal.members().iter().chain(nominal.companion_members())
                                    }),
                                )
                            })
                            .flat_map(|callable| callable.parameters())
                            .find(|parameter| parameter.symbol() == Some(*symbol))
                            .map(|parameter| parameter.mode())
                    })
                }
                _ => return Ok(Category::Temporary),
            },
            Expression::This => self.current_receiver_mode,
            _ => return Ok(Category::Temporary),
        };
        Ok(match mode {
            Some(ParameterMode::Borrow) => Category::BorrowRoot,
            Some(ParameterMode::Inout) => Category::InoutRoot,
            _ => Category::OwnedRoot,
        })
    }

    fn is_for_binding(&self, symbol: UnitSymbolId) -> bool {
        self.names
            .source_units()
            .get(symbol.source_unit().index())
            .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
            .is_some_and(|symbol| symbol.kind() == SymbolKind::ForBinding)
    }
}
