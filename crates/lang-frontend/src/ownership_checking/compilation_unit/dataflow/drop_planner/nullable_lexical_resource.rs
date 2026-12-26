//! Sealed ordinary traversal evidence for the two-level nullable lexical owner.
use super::*;
use crate::{
    ownership_checking::{
        OwnershipBindingKind, UnitDropPoint, UnitDropTarget, UnitLoanTarget, UnitValueDeliveryKind,
    },
    parser::{ParameterModeMarker, VariableKind},
    source::Span,
    type_checking::{UnitCallTarget, UnitCallableTarget, UnitItemId, UnitTypeId},
};

/// Narrow, source-qualified resource receipt. No ordinary ownership authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedNullableLexicalResource {
    callable: UnitItemId,
    root: UnitSymbolId,
    original: Span,
    original_generation: OwnedValue,
    inner_consumed: usize,
    outer_present: usize,
    nullable_type: UnitTypeId,
    resource: UnitTypeId,
    outer: UnitExpressionId,
    inner: UnitExpressionId,
    null_condition: UnitExpressionId,
    bool_condition: UnitExpressionId,
    call: UnitExpressionId,
    argument: UnitExpressionId,
    callee: UnitCallableTarget,
    output: UnitExpressionId,
    body: UnitStatementId,
    scope: Span,
    marker: UnitOwnershipDeferredFact,
    removed_null_drop: UnitDropFact,
    removed_ordinal: usize,
    ordinary_scope: Box<[UnitDropFact]>,
}

impl PreparedNullableLexicalResource {
    /// Actual owning callable.
    pub fn callable(&self) -> UnitItemId {
        self.callable
    }
    /// The source-qualified original owned nullable parameter symbol.
    pub fn root(&self) -> UnitSymbolId {
        self.root
    }
    /// The exact declaration-name span of that original owner.
    pub fn original(&self) -> Span {
        self.original
    }
    /// The canonical nullable type of the incoming owner.
    pub fn nullable_type(&self) -> UnitTypeId {
        self.nullable_type
    }
    /// The concrete non-null resource payload type.
    pub fn resource(&self) -> UnitTypeId {
        self.resource
    }
    /// The authored outer null-comparison If expression.
    pub fn outer(&self) -> UnitExpressionId {
        self.outer
    }
    /// The authored inner Boolean If expression.
    pub fn inner(&self) -> UnitExpressionId {
        self.inner
    }
    /// The typed comparison that distinguishes present and null edges.
    pub fn null_condition(&self) -> UnitExpressionId {
        self.null_condition
    }
    /// The typed Boolean condition of the consumption split.
    pub fn bool_condition(&self) -> UnitExpressionId {
        self.bool_condition
    }
    /// The exact call that consumes the original resource.
    pub fn call(&self) -> UnitExpressionId {
        self.call
    }
    /// The source-qualified non-null owning argument of the consume call.
    pub fn argument(&self) -> UnitExpressionId {
        self.argument
    }
    /// The resolved declaration target of the consume call.
    pub fn callee(&self) -> UnitCallableTarget {
        self.callee
    }
    /// The exact literal-output call after the inner join.
    pub fn output(&self) -> UnitExpressionId {
        self.output
    }
    /// The authored function body that owns the lexical cleanup.
    pub fn body(&self) -> UnitStatementId {
        self.body
    }
    /// The actual lexical cleanup point after the function body.
    pub fn exit(&self) -> UnitDropPoint {
        UnitDropPoint::AfterStatement(self.body)
    }
    /// The original ResourceLifetime marker accounted for by this receipt.
    pub fn marker(&self) -> UnitOwnershipDeferredFact {
        self.marker
    }
    /// The exact original raw null-edge drop replaced by lexical cleanup.
    pub fn removed_null_drop(&self) -> UnitDropFact {
        self.removed_null_drop
    }
    /// The actual predecessor index for the non-null incoming edge.
    pub fn outer_present_arm(&self) -> usize {
        self.outer_present
    }
    /// The actual predecessor index that consumed the original generation.
    pub fn inner_consumed_arm(&self) -> usize {
        self.inner_consumed
    }
    /// The complementary predecessor index for the null incoming edge.
    pub fn outer_null_arm(&self) -> usize {
        1 - self.outer_present
    }
    /// The complementary predecessor index retaining the original generation.
    pub fn inner_retained_arm(&self) -> usize {
        1 - self.inner_consumed
    }

    pub(in crate::ownership_checking::compilation_unit) fn validates_types(
        &self,
        typed: &crate::type_checking::CompilationUnitTypes,
    ) -> bool {
        let Some(proof) = typed.non_null_use(self.argument) else {
            return false;
        };
        let Some(null) = typed.null_comparison(self.null_condition) else {
            return false;
        };
        let Some(call) = typed.call(self.call) else {
            return false;
        };
        let UnitCallableTarget::Declaration(callee) = self.callee else {
            return false;
        };
        let unit = self.callable.source_unit();
        self.inner_consumed == 0
            && self.outer_present == 0
            && self.root.source_unit() == unit
            && self.body.source_unit() == unit
            && [
                self.outer,
                self.inner,
                self.null_condition,
                self.bool_condition,
                self.call,
                self.argument,
                self.output,
            ]
            .iter()
            .all(|id| id.source_unit() == unit)
            && self.original_generation.symbol == self.root
            && self.original_generation.origin == self.original
            && self.original_generation.declaration == self.original
            && self.original_generation.scope_depth == 0
            && self.original_generation.indexed_generation.is_none()
            && typed.expression_type(self.bool_condition)
                == typed.types().builtin(BuiltinType::Boolean)
            && typed.symbol_type(self.root) == Some(self.nullable_type)
            && matches!(typed.types().get(self.nullable_type), Some(UnitTypeKind::Nullable(inner)) if *inner == self.resource)
            && typed.is_resource_type(self.resource) == Some(true)
            && null.symbol() == self.root
            && null.non_null_when_true()
            && null.nullable_type() == self.nullable_type
            && proof.symbol() == self.root
            && proof.declared_type() == self.nullable_type
            && proof.narrowed_type() == self.resource
            && call.target() == UnitCallTarget::Declaration(callee)
            && self.marker.expression() == self.inner
            && self.marker.reason() == OwnershipDeferredReason::ResourceLifetime
            && self.removed_null_drop
                == UnitDropFact::new(
                    UnitDropPoint::BranchExit {
                        control: self.outer,
                        branch: 1,
                    },
                    UnitDropTarget::Named(self.root),
                    self.original,
                )
    }

    pub(in crate::ownership_checking::compilation_unit) fn validates_drops(
        &self,
        drops: &[UnitDropFact],
    ) -> bool {
        // Literal output is the only remaining cleanup in this exact body. Raw
        // null-edge row has already been consumed by the private seal.
        !drops
            .iter()
            .any(|row| row.target() == UnitDropTarget::Named(self.root))
            && drops
                .iter()
                .filter(|row| {
                    let origin = row.value_origin();
                    origin.source_id() == self.scope.source_id()
                        && self.scope.start() <= origin.start()
                        && origin.end() <= self.scope.end()
                })
                .copied()
                .eq(self.ordinary_scope.iter().copied())
    }
}

#[derive(Default)]
pub(super) struct Observation {
    active: Option<Candidate>,
    completed: Option<Box<PreparedNullableLexicalResource>>,
    conflicting: bool,
}

struct Candidate {
    row: PreparedNullableLexicalResource,
    original: OwnedValue,
    output_arg: UnitExpressionId,
    start: usize,
    phase: u8,
    taken: bool,
    before_finish: Option<usize>,
}

#[derive(Clone, Copy)]
pub(in super::super) enum JoinStage {
    BeforeNullSettle,
    BeforeMerge,
    AfterMerge,
}

fn expr(checker: &Checker<'_>, statement: StatementId) -> Option<ExpressionId> {
    let Statement::Expression { expression } = checker
        .parsed
        .ast()
        .statements()
        .get(statement)
        .ok()?
        .payload()
    else {
        return None;
    };
    Some(*expression)
}
fn elements<'a>(checker: &'a Checker<'_>, statement: StatementId) -> Option<&'a [StatementId]> {
    match checker
        .parsed
        .ast()
        .statements()
        .get(statement)
        .ok()?
        .payload()
    {
        Statement::Block { elements } | Statement::ControlBody { elements } => Some(elements),
        _ => None,
    }
}
fn split(checker: &Checker<'_>, expression: ExpressionId) -> Option<(ExpressionId, StatementId)> {
    let Expression::If {
        condition,
        then_branch,
        else_branch: None,
        ..
    } = checker
        .parsed
        .ast()
        .expressions()
        .get(expression)
        .ok()?
        .payload()
    else {
        return None;
    };
    Some((*condition, *then_branch))
}

fn same_root(state: &ValueState, root: &OwnedValue) -> bool {
    partial_resource::settled(state)
        && state.values.as_slice() == std::slice::from_ref(root)
        && state.values[0].indexed_generation.is_none()
}
fn empty(state: &ValueState) -> bool {
    partial_resource::settled(state) && state.values.is_empty()
}

impl Candidate {
    fn recognize(
        checker: &Checker<'_>,
        item: ItemId,
        body: StatementId,
        state: &ValueState,
        start: usize,
    ) -> Option<Self> {
        if checker.constant_control || !checker.diagnostics.is_empty() {
            return None;
        }
        let ast = checker.parsed.ast();
        let Item::Function {
            name,
            extension_receiver: None,
            type_parameters,
            parameters,
            form:
                FunctionForm::Explicit {
                    body: FunctionBody::Block(actual),
                    ..
                },
            ..
        } = ast.items().get(item).ok()?.payload()
        else {
            return None;
        };
        if *actual != body
            || !type_parameters.is_empty()
            || checker.receiver_context(*name).is_some()
        {
            return None;
        }
        let [parameter, condition_parameter] = parameters.as_slice() else {
            return None;
        };
        if !matches!(parameter.mode_marker, Some(ParameterModeMarker::Own(_)))
            || condition_parameter.mode_marker.is_some()
        {
            return None;
        }
        let root = *checker.marker_symbol(parameter.name)?;
        let condition_symbol = *checker.marker_symbol(condition_parameter.name)?;
        let [original] = state.values.as_slice() else {
            return None;
        };
        if original.symbol != root
            || original.origin != marker_span(parameter.name)
            || original.declaration != original.origin
            || original.scope_depth != 0
            || original.indexed_generation.is_some()
            || !same_root(state, original)
            || checker.bindings.get(&root)?.kind() != OwnershipBindingKind::Owned
            || checker.variable_kinds.get(&root) == Some(&VariableKind::Var)
        {
            return None;
        }
        let typed = checker.typed;
        let nullable_type = typed.symbol_type(root)?;
        let UnitTypeKind::Nullable(resource) = typed.types().get(nullable_type)? else {
            return None;
        };
        let resource = *resource;
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(resource)?
        else {
            return None;
        };
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        if !arguments.is_empty()
            || nominal.kind() != NominalKind::Class
            || typed.is_resource_type(resource) != Some(true)
            || checker
                .names
                .index()
                .declarations()
                .get(declaration.index())?
                .source_unit()
                != checker.source_unit
            || typed.symbol_type(condition_symbol) != typed.types().builtin(BuiltinType::Boolean)
        {
            return None;
        }
        let [only] = elements(checker, body)? else {
            return None;
        };
        let outer = expr(checker, *only)?;
        let (null_condition, outer_yes) = split(checker, outer)?;
        let [inner_statement, output_statement] = elements(checker, outer_yes)? else {
            return None;
        };
        let inner = expr(checker, *inner_statement)?;
        let (bool_condition, consumed) = split(checker, inner)?;
        let call = expr(checker, consumed)?;
        let output = expr(checker, *output_statement)?;
        let unit = |expr| checker.unit_expression(expr);
        let null = typed.null_comparison(unit(null_condition))?;
        if null.symbol() != root
            || !null.non_null_when_true()
            || null.nullable_type() != nullable_type
        {
            return None;
        }
        let bool_node = ast.expressions().get(bool_condition).ok()?;
        if !matches!(bool_node.payload(), Expression::Name)
            || checker.reference_symbol(bool_node.span()) != Some(condition_symbol)
            || typed.expression_type(unit(bool_condition))
                != typed.types().builtin(BuiltinType::Boolean)
        {
            return None;
        }
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = ast.expressions().get(call).ok()?.payload()
        else {
            return None;
        };
        let [arg] = arguments.as_slice() else {
            return None;
        };
        if !type_arguments.is_empty() || arg.named_prefix.is_some() || arg.mode_marker.is_some() {
            return None;
        }
        let arg_node = ast.expressions().get(arg.value).ok()?;
        if !matches!(arg_node.payload(), Expression::Name)
            || checker.reference_symbol(arg_node.span()) != Some(root)
        {
            return None;
        }
        let (call, argument, output) = (unit(call), unit(arg.value), unit(output));
        let desc = typed.call(call)?;
        let UnitCallTarget::Declaration(declaration) = desc.target() else {
            return None;
        };
        if checker
            .names
            .index()
            .declarations()
            .get(declaration.index())?
            .source_unit()
            != checker.source_unit
        {
            return None;
        }
        let [formal] = desc.arguments() else {
            return None;
        };
        let [contract] = checker.contracts_by_call.get(&call)?.as_slice() else {
            return None;
        };
        let narrow = typed.non_null_use(argument)?;
        if desc.expression() != call
            || desc.receiver().is_some()
            || desc.aborts()
            || Some(desc.return_type()) != typed.types().builtin(BuiltinType::Unit)
            || formal.argument_index() != 0
            || formal.parameter_index() != 0
            || formal.mode() != ParameterMode::Value
            || formal.category() != ExpressionCategory::Place
            || formal.parameter_type() != resource
            || contract.call() != call
            || contract.argument() != argument
            || contract.parameter_index() != 0
            || contract.parameter_type() != resource
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.category() != ExpressionCategory::Place
            || contract.crosses_thread()
            || narrow.symbol() != root
            || narrow.declared_type() != nullable_type
            || narrow.narrowed_type() != resource
            || !checker.entered_calls.contains(&call)
            || checker.call_dispatch.get(&call) != Some(&true)
            || !checker.completed_arguments.contains(&argument)
            || [
                unit(outer),
                unit(inner),
                unit(null_condition),
                unit(bool_condition),
                call,
                argument,
                output,
            ]
            .iter()
            .any(|&id| typed.expression_falls_through(id) != Some(true))
        {
            return None;
        }
        let mut deliveries = checker
            .value_deliveries
            .iter()
            .filter(|row| row.call() == call && row.argument() == argument);
        let delivery = deliveries.next()?;
        if deliveries.next().is_some()
            || delivery.kind() != UnitValueDeliveryKind::Move
            || !delivery
                .place()
                .is_some_and(|place| place.is_root() && place.root() == root)
        {
            return None;
        }
        if !checker.parsed.roots().contains(&item) {
            return None;
        }
        let mut declarations = checker.names.index().declarations().iter().filter(|row| {
            row.source_unit() == checker.source_unit
                && row.root() == item
                && row.kind() == crate::name_resolution::SymbolKind::Function
        });
        let caller_decl = declarations.next()?;
        if declarations.next().is_some() {
            return None;
        }
        let signature = typed
            .signatures()
            .declaration(caller_decl.id())?
            .callable()?;
        let [owner_formal, bool_formal] = signature.parameters() else {
            return None;
        };
        if !signature.has_body()
            || signature.receiver().is_some()
            || !signature.type_parameters().is_empty()
            || Some(signature.return_type()) != typed.types().builtin(BuiltinType::Unit)
            || owner_formal.symbol() != Some(root)
            || owner_formal.mode() != ParameterMode::Value
            || owner_formal.ty() != nullable_type
            || bool_formal.symbol() != Some(condition_symbol)
            || bool_formal.mode() != ParameterMode::Borrow
            || Some(bool_formal.ty()) != typed.types().builtin(BuiltinType::Boolean)
        {
            return None;
        }
        let sink = typed.signatures().declaration(declaration)?.callable()?;
        if !sink.has_body() || sink.receiver().is_some() || !sink.type_parameters().is_empty() {
            return None;
        }
        let output_arg = unit(partial_resource::static_output(
            checker,
            output.expression(),
        )?);
        let print = typed.call(output)?;
        let [print_arg] = print.arguments() else {
            return None;
        };
        if !matches!(print.target(), UnitCallTarget::External(_))
            || print_arg.argument_index() != 0
            || print_arg.parameter_index() != 0
            || print_arg.mode() != ParameterMode::Borrow
            || print_arg.crosses_thread()
            || !checker.entered_calls.contains(&output)
        {
            return None;
        }
        let mut print_loans = checker.loans.iter().filter(|loan| loan.call() == output);
        if let Some(loan) = print_loans.next()
            && (loan.argument() != output_arg
                || loan.kind() != crate::ownership_checking::LoanKind::Shared
                || loan.target() != &UnitLoanTarget::Temporary(output_arg)
                || print_loans.next().is_some())
        {
            return None;
        }
        if checker.loans.iter().any(
            |loan| matches!(loan.target(), UnitLoanTarget::Place(place) if place.root() == root),
        ) {
            return None;
        }
        let outer = unit(outer);
        let inner = unit(inner);
        Some(Self {
            row: PreparedNullableLexicalResource {
                callable: UnitItemId::new(checker.source_unit, item),
                root,
                original: original.origin,
                original_generation: original.clone(),
                inner_consumed: usize::MAX,
                outer_present: usize::MAX,
                nullable_type,
                resource,
                outer,
                inner,
                null_condition: unit(null_condition),
                bool_condition: unit(bool_condition),
                call,
                argument,
                callee: UnitCallableTarget::Declaration(declaration),
                output,
                body: UnitStatementId::new(checker.source_unit, body),
                scope: ast.statements().get(body).ok()?.span(),
                marker: UnitOwnershipDeferredFact::new(
                    inner,
                    OwnershipDeferredReason::ResourceLifetime,
                ),
                removed_null_drop: UnitDropFact::new(
                    UnitDropPoint::BranchExit {
                        control: outer,
                        branch: 1,
                    },
                    UnitDropTarget::Named(root),
                    original.origin,
                ),
                removed_ordinal: usize::MAX,
                ordinary_scope: Box::new([]),
            },
            original: original.clone(),
            output_arg,
            start,
            phase: 0,
            taken: false,
            before_finish: None,
        })
    }
}

impl DropPlanner<'_, '_> {
    pub(super) fn begin_nullable_lexical(
        &mut self,
        item: ItemId,
        body: StatementId,
        state: &ValueState,
    ) {
        if self.nullable_lexical.completed.is_some() {
            return;
        }
        self.nullable_lexical.active =
            Candidate::recognize(self.checker, item, body, state, self.facts.len());
    }
    pub(super) fn observe_nullable_lexical_take(
        &mut self,
        expression: ExpressionId,
        symbol: UnitSymbolId,
        value: Option<&OwnedValue>,
    ) {
        let Some(candidate) = self.nullable_lexical.active.as_mut() else {
            return;
        };
        if candidate.phase == 0
            && !candidate.taken
            && candidate.row.argument == self.checker.unit_expression(expression)
            && candidate.row.root == symbol
            && value.is_some_and(|value| {
                *value == candidate.original && value.indexed_generation.is_none()
            })
        {
            candidate.taken = true;
        } else {
            self.nullable_lexical.active = None;
        }
    }
    pub(in super::super) fn observe_nullable_lexical_join(
        &mut self,
        id: ExpressionId,
        reaches: (bool, bool),
        states: &[ValueState],
        stage: JoinStage,
    ) {
        let Some(candidate) = self.nullable_lexical.active.as_mut() else {
            return;
        };
        let id = self.checker.unit_expression(id);
        let valid = match (id, stage, candidate.phase) {
            (id, JoinStage::BeforeNullSettle, 0) if id == candidate.row.inner => {
                candidate.taken
                    && matches!(states, [moved, retained] if empty(moved) && same_root(retained, &candidate.original))
                    && self.resource_deferred.is_empty()
            }
            (id, JoinStage::BeforeMerge, 1) if id == candidate.row.inner => {
                matches!(states, [moved, retained] if empty(moved) && same_root(retained, &candidate.original))
                    && self.resource_deferred.is_empty()
            }
            (id, JoinStage::AfterMerge, 2) if id == candidate.row.inner => {
                matches!(states,[merged] if empty(merged))
                    && self.resource_deferred.as_slice() == [candidate.row.marker]
            }
            (id, JoinStage::BeforeNullSettle, 3) if id == candidate.row.outer => {
                matches!(states, [present, null] if empty(present) && same_root(null, &candidate.original))
                    && self.resource_deferred.as_slice() == [candidate.row.marker]
            }
            (id, JoinStage::BeforeMerge, 4) if id == candidate.row.outer => {
                let rows = self
                    .facts
                    .iter()
                    .enumerate()
                    .skip(candidate.start)
                    .filter(|(_, row)| row.target() == PlannerDropTarget::Named(candidate.row.root))
                    .collect::<Vec<_>>();
                if let [(ordinal, row)] = rows.as_slice() {
                    let actual = row.into_unit(self.checker.source_unit);
                    if actual == candidate.row.removed_null_drop {
                        candidate.row.removed_ordinal = *ordinal;
                        candidate.row.removed_null_drop = actual;
                    }
                }
                matches!(states,[present, null] if empty(present) && empty(null))
                    && self.resource_deferred.as_slice() == [candidate.row.marker]
                    && candidate.row.removed_ordinal != usize::MAX
            }
            (id, JoinStage::AfterMerge, 5) if id == candidate.row.outer => {
                matches!(states,[merged] if empty(merged))
                    && self.resource_deferred.as_slice() == [candidate.row.marker]
            }
            _ => false,
        };
        if reaches != (true, true) || !valid {
            self.nullable_lexical.active = None;
        } else {
            if candidate.phase == 1 {
                candidate.row.inner_consumed = states.iter().position(empty).unwrap();
            }
            if candidate.phase == 3 {
                candidate.row.outer_present = states.iter().position(empty).unwrap();
            }
            candidate.phase += 1;
        }
    }
    pub(super) fn before_nullable_lexical_finish(&mut self, body: StatementId, state: &ValueState) {
        let Some(candidate) = self.nullable_lexical.active.as_mut() else {
            return;
        };
        if candidate.phase == 6
            && candidate.row.body == UnitStatementId::new(self.checker.source_unit, body)
            && empty(state)
        {
            candidate.before_finish = Some(self.facts.len());
        } else {
            self.nullable_lexical.active = None;
        }
    }
    pub(super) fn finish_nullable_lexical(
        &mut self,
        body: StatementId,
        state: &ValueState,
        continues: bool,
    ) {
        let Some(mut candidate) = self.nullable_lexical.active.take() else {
            return;
        };
        if !continues
            || candidate.row.body != UnitStatementId::new(self.checker.source_unit, body)
            || candidate.before_finish != Some(self.facts.len())
            || !empty(state)
        {
            return;
        }
        let Some(scope) = self.facts.get(candidate.start..) else {
            return;
        };
        let mut ordinary = Vec::new();
        for (offset, fact) in scope.iter().enumerate() {
            let raw = fact.into_unit(self.checker.source_unit);
            if candidate.start + offset == candidate.row.removed_ordinal
                && raw == candidate.row.removed_null_drop
            {
                continue;
            }
            if raw.target() != UnitDropTarget::Temporary(candidate.output_arg)
                || raw.point() != UnitDropPoint::CallReturn(candidate.row.output)
                || self
                    .checker
                    .parsed
                    .ast()
                    .expressions()
                    .get(candidate.output_arg.expression())
                    .ok()
                    .map(|node| node.span())
                    != Some(raw.value_origin())
                || raw.is_conditional_temporary()
            {
                return;
            }
            if !ordinary.is_empty() {
                return;
            }
            ordinary.push(raw);
        }
        candidate.row.ordinary_scope = ordinary.into_boxed_slice();
        if self.nullable_lexical.completed.is_some() {
            self.nullable_lexical.conflicting = true;
        }
        self.nullable_lexical.completed = Some(Box::new(candidate.row));
    }
    pub(super) fn seal_nullable_lexical(&mut self) -> Option<Box<PreparedNullableLexicalResource>> {
        let row = self.nullable_lexical.completed.take()?;
        if self.nullable_lexical.conflicting
            || !self.checker.diagnostics.is_empty()
            || self.resource_deferred.as_slice() != [row.marker]
            || !row.validates_types(self.checker.typed)
        {
            return None;
        }
        let raw = self
            .facts
            .get(row.removed_ordinal)?
            .into_unit(self.checker.source_unit);
        if raw != row.removed_null_drop
            || self
                .facts
                .iter()
                .filter(|fact| fact.target() == PlannerDropTarget::Named(row.root))
                .count()
                != 1
        {
            return None;
        }
        self.facts.remove(row.removed_ordinal);
        Some(row)
    }
}
