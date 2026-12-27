//! compilation-unit 普通替换及数值根变量 statement compound 的 typed facts。

use crate::{
    ast::ExpressionId,
    diagnostic::codes,
    name_resolution::{Namespace, SourceUnitId, SymbolKind, UnitReferenceTarget, UnitSymbolId},
    parser::{AssignmentOperator, Expression},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypeError, DeferredReason, ExpressionCategory, ExpressionUse,
        TypeCheckingError, UnitAggregateProjectionKind, UnitAssignmentDescriptor, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
    },
};

use super::{BodyChecker, ExpressionCheck, flow::FlowKey, while_flow::PendingControlSite};

pub(super) struct AssignmentExpression {
    pub(super) expression: ExpressionId,
    pub(super) target: ExpressionId,
    pub(super) operator: AssignmentOperator,
    pub(super) operator_span: Span,
    pub(super) value: ExpressionId,
}

impl BodyChecker<'_> {
    fn check_container_assignment(
        &mut self,
        source: SourceUnitId,
        assignment: &AssignmentExpression,
        return_type: UnitTypeId,
    ) -> Result<Option<ExpressionCheck>, CompilationUnitTypeError> {
        let &AssignmentExpression {
            target,
            operator,
            operator_span,
            ..
        } = assignment;
        let target_result = self.check_expression(source, target, None, None, return_type)?;
        if let Some((container, element)) = self.sequential_element_contract(source, target) {
            let mut valid = container.elements_are_mutable();
            if !valid {
                self.emit(
                    codes::IMMUTABLE_CONTAINER_PLACE,
                    "List element place is read-only",
                    operator_span,
                )?;
            }
            let value_result = self.check_container_assignment_value(
                source,
                assignment,
                target_result,
                Some(element),
                return_type,
            )?;
            valid &= !self.is_error(value_result.ty) && !self.is_deferred(value_result.ty);
            if operator != AssignmentOperator::Assign && !self.is_numeric(element) {
                self.emit(
                    codes::INVALID_OPERAND_TYPES,
                    "compound element assignment requires a numeric element type",
                    operator_span,
                )?;
                valid = false;
            }
            return Ok(Some(ExpressionCheck {
                ty: if valid {
                    self.builtin(BuiltinType::Unit)
                } else {
                    self.error_type()
                },
                falls_through: value_result.falls_through,
            }));
        }
        if self.is_read_only_container_size(source, target)? {
            let value_result = self.check_container_assignment_value(
                source,
                assignment,
                target_result,
                None,
                return_type,
            )?;
            self.emit(
                codes::IMMUTABLE_CONTAINER_PLACE,
                "container size is read-only",
                operator_span,
            )?;
            return Ok(Some(ExpressionCheck {
                ty: self.error_type(),
                falls_through: value_result.falls_through,
            }));
        }
        Ok(None)
    }

    pub(super) fn check_container_assignment_value(
        &mut self,
        source: SourceUnitId,
        assignment: &AssignmentExpression,
        target_result: ExpressionCheck,
        expected: Option<UnitTypeId>,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let target_completes =
            self.has_pending_expression_exit(source, assignment.target, target_result)?;
        let narrowed = self.narrowed_target_root(source, assignment.target);
        let mut value =
            self.check_loop_paths(target_result.falls_through, target_completes, |checker| {
                checker.check_expression(source, assignment.value, expected, None, return_type)
            })?;
        self.require_unchanged_target_root(source, narrowed, value.falls_through)?;
        let completes = target_completes
            && self.has_pending_expression_exit(source, assignment.value, value)?;
        self.note_pending_exit(
            PendingControlSite::Expression(UnitExpressionId::new(source, assignment.expression)),
            completes,
        );
        value.falls_through &= target_result.falls_through;
        Ok(value)
    }

    pub(super) fn check_assignment(
        &mut self,
        source: SourceUnitId,
        assignment: AssignmentExpression,
        return_type: UnitTypeId,
    ) -> Result<ExpressionCheck, CompilationUnitTypeError> {
        let AssignmentExpression {
            expression,
            target,
            operator,
            value,
            ..
        } = assignment;
        if let Some(result) = self.check_map_assignment(source, &assignment, return_type)? {
            if !self.is_error(result.ty)
                && self
                    .parts
                    .storage_recovery
                    .unpublished_map_writes
                    .contains_key(&UnitExpressionId::new(source, target))
            {
                self.note_pending_storage_value(
                    UnitExpressionId::new(source, expression),
                    result.ty,
                );
            }
            return Ok(result);
        }
        if let Some(result) = self.check_container_assignment(source, &assignment, return_type)? {
            return Ok(result);
        }
        let target_result = self.check_expression(source, target, None, None, return_type)?;
        let target_exits = self.has_pending_expression_exit(source, target, target_result)?;
        let target_contract = self.assignment_target_contract(source, target)?;
        let target_type = target_contract.map(|(ty, _)| ty);
        // Context comes from the AST owner, not expected type or source spelling.
        let compound_statement = operator != AssignmentOperator::Assign
            && self.expression_use(source, expression) == ExpressionUse::Statement
            && ((self.root_assignment_binding(source, target)?.is_some()
                && target_type.is_some_and(|ty| ty == target_result.ty && self.is_numeric(ty)))
                || self.field_compound_target(source, target, target_type, target_result.ty));
        let checks_storage = operator == AssignmentOperator::Assign || compound_statement;
        let deferred = self.deferred_facts.len();
        let narrowed = self.narrowed_target_root(source, target);
        let value_result =
            self.check_loop_paths(target_result.falls_through, target_exits, |checker| {
                checker.check_expression(
                    source,
                    value,
                    checks_storage.then_some(target_type).flatten(),
                    checks_storage
                        .then(|| target_contract.map(|(_, span)| span))
                        .flatten(),
                    return_type,
                )
            })?;
        self.require_unchanged_target_root(source, narrowed, value_result.falls_through)?;
        let falls_through = target_result.falls_through && value_result.falls_through;
        let flow_key = self.stable_flow_key(source, target);
        if falls_through && let Some(key) = flow_key {
            self.invalidate_flow_key(key);
        }
        let pending_exit =
            target_exits && self.has_pending_expression_exit(source, value, value_result)?;
        self.note_pending_exit(
            PendingControlSite::Expression(UnitExpressionId::new(source, expression)),
            pending_exit,
        );
        if self.is_error(target_result.ty) || self.is_error(value_result.ty) {
            return Ok(ExpressionCheck {
                ty: self.error_type(),
                falls_through,
            });
        }
        let Some(target_type) = target_type else {
            return Ok(ExpressionCheck {
                ty: self.deferred_type(DeferredReason::Assignment),
                falls_through,
            });
        };
        // 只有可换绑的词法借用是游标。字段写入与 &cur 的可写性仍由所有权阶段检查。
        if let Some(FlowKey::Symbol(symbol)) = self.pending_flow_key(source, target)
            && self.lexical_borrow_bindings.contains(&symbol)
        {
            if operator != AssignmentOperator::Assign {
                self.emit_maybe_label(
                    codes::IMMUTABLE_INOUT_PLACE,
                    "borrow cursor does not support compound assignment",
                    self.expression_span(source, target)?,
                    Some(self.unit_symbol_span(symbol)?),
                    "borrow cursor declared here",
                )?;
                return Ok(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                });
            }
            // 发散的右侧不交付新值；窄化只改变读取类型，原有可空槽仍然可借用。
            if value_result.falls_through
                && matches!(
                    self.signatures.types().get(target_type),
                    Some(UnitTypeKind::Nullable(_))
                )
                && !self.is_deferred(value_result.ty)
                && !matches!(
                    self.signatures.types().get(value_result.ty),
                    Some(UnitTypeKind::Nullable(_))
                )
                && self
                    .assignment_target_contract(source, value)?
                    .is_none_or(|(ty, _)| ty != target_type)
            {
                self.emit(
                    codes::INVALID_BORROW_CONTRACT,
                    "borrow binding requires existing nullable storage",
                    self.expression_span(source, value)?,
                )?;
                return Ok(ExpressionCheck {
                    ty: self.error_type(),
                    falls_through,
                });
            }
        }
        let target_id = UnitExpressionId::new(source, target);
        let mut target_pending = self.storage_value_is_pending(target_id);
        if target_pending
            && operator == AssignmentOperator::Assign
            && !self.contains_unresolved_call_type(target_type)
            && self.root_assignment_binding(source, target)?.is_some()
            && self
                .pending_flow_key(source, target)
                .is_some_and(|key| self.flow_versions.tracks_mutable(key))
        {
            // A plain replacement checks the storage location, not its old value.
            self.parts
                .storage_recovery
                .pending_values
                .remove(&target_id);
            target_pending = false;
        }
        let value_id = UnitExpressionId::new(source, value);
        let replacement_pending =
            self.replacement_value_pending(value_id, value_result.ty, deferred);
        let value_pending = replacement_pending
            || self.storage_value_is_pending(value_id)
            || self.has_pending_storage_value_since(deferred);
        if pending_exit
            && checks_storage
            && let Some(key) = self.pending_flow_key(source, target)
        {
            let unresolved_target = self.contains_unresolved_call_type(target_type);
            let pending = replacement_pending
                || unresolved_target
                || operator != AssignmentOperator::Assign && target_pending;
            self.flow_versions.replace_pending(key, pending);
            if pending {
                let origin = (operator == AssignmentOperator::Assign && !unresolved_target)
                    .then_some(value_id);
                self.note_pending_mutable_origin(key, origin);
            }
        }
        if (operator != AssignmentOperator::Assign && !compound_statement)
            || self.is_deferred(target_result.ty)
            || self.is_deferred(value_result.ty)
        {
            return Ok(ExpressionCheck {
                ty: self.deferred_type(DeferredReason::Assignment),
                falls_through,
            });
        }
        if target_pending || value_pending {
            let unit = self.builtin(BuiltinType::Unit);
            self.note_pending_storage_value(UnitExpressionId::new(source, expression), unit);
            return Ok(ExpressionCheck {
                ty: unit,
                falls_through,
            });
        }
        self.parts.assignments.push(UnitAssignmentDescriptor::new(
            UnitExpressionId::new(source, expression),
            UnitExpressionId::new(source, target),
            UnitExpressionId::new(source, value),
            operator,
            target_type,
            falls_through,
        ));
        Ok(ExpressionCheck {
            ty: self.builtin(BuiltinType::Unit),
            falls_through,
        })
    }

    /// 目标经由已判空的绑定访问时（`p.n`、`xs[i]`），该绑定的名称表达式与当前版本。
    fn narrowed_target_root(
        &self,
        source: SourceUnitId,
        target: ExpressionId,
    ) -> Option<(ExpressionId, FlowKey, u64)> {
        let ast = self.file(source).ast();
        let mut root = target;
        let mut projected = false;
        loop {
            match ast.expressions().get(root).ok()?.payload() {
                Expression::Group { expression } => root = *expression,
                Expression::Member { receiver, .. } | Expression::Index { receiver, .. } => {
                    projected = true;
                    root = *receiver;
                }
                Expression::Name if projected => break,
                _ => return None,
            }
        }
        let id = UnitExpressionId::new(source, root);
        let uses = &self.parts.nullable.non_null_uses;
        if !uses.iter().any(|usage| usage.expression() == id) {
            return None;
        }
        let key = self.flow_root(source, root)?;
        Some((root, key, self.flow_version(key)))
    }

    /// 右侧给目标的根重新赋值会终止它的非空证明（Guide 09），写入时不能再沿用。
    fn require_unchanged_target_root(
        &mut self,
        source: SourceUnitId,
        narrowed: Option<(ExpressionId, FlowKey, u64)>,
        completes: bool,
    ) -> Result<(), CompilationUnitTypeError> {
        let Some((root, key, version)) = narrowed else {
            return Ok(());
        };
        if completes && self.flow_version(key) != version {
            let node = self.file(source).ast().expressions().get(root);
            let span = node.map_err(TypeCheckingError::from)?.span();
            self.emit(
                codes::FINAL_TYPE_ANALYSIS_INCOMPLETE,
                "assignment target is no longer proven non-null after its value is evaluated",
                span,
            )?;
        }
        Ok(())
    }

    pub(super) fn replacement_value_pending(
        &self,
        expression: UnitExpressionId,
        ty: UnitTypeId,
        deferred: usize,
    ) -> bool {
        if self.contains_unresolved_call_type(ty) {
            return true;
        }
        let source = expression.source_unit();
        let mut value = expression;
        while let Ok(node) = self
            .file(source)
            .ast()
            .expressions()
            .get(value.expression())
            && let Expression::Group { expression } = node.payload()
        {
            value = UnitExpressionId::new(source, *expression);
        }
        if let Some(&pending) = self.replacement_values.get(&value) {
            return pending;
        }
        !self.is_error(ty)
            && (self.storage_value_is_pending(expression)
                || self.has_unresolved_argument_facts_since(deferred))
    }

    fn field_compound_target(
        &self,
        source: SourceUnitId,
        mut target: ExpressionId,
        target_type: Option<UnitTypeId>,
        target_result_ty: UnitTypeId,
    ) -> bool {
        while let Ok(node) = self.file(source).ast().expressions().get(target)
            && let Expression::Group { expression } = node.payload()
        {
            target = *expression;
        }
        let target_id = UnitExpressionId::new(source, target);
        self.parts.aggregate_projections.iter().any(|projection| {
            projection.expression() == target_id
                && projection.kind() == UnitAggregateProjectionKind::Field
        }) && target_type.is_some_and(|ty| {
            ty == target_result_ty
                && (self.is_integer(ty)
                    || matches!(
                        self.builtin_kind(ty),
                        Some(BuiltinType::Float | BuiltinType::Double)
                    ))
        })
    }

    fn root_assignment_binding(
        &self,
        source: SourceUnitId,
        target: ExpressionId,
    ) -> Result<Option<(UnitSymbolId, SymbolKind)>, CompilationUnitTypeError> {
        let node = self
            .file(source)
            .ast()
            .expressions()
            .get(target)
            .map_err(TypeCheckingError::from)?;
        if !matches!(node.payload(), Expression::Name)
            || self
                .parts
                .aggregate_projections
                .iter()
                .any(|projection| projection.expression() == UnitExpressionId::new(source, target))
        {
            return Ok(None);
        }
        let symbol = match self.reference(source, node.span(), Namespace::Value) {
            Some(UnitReferenceTarget::Symbol(symbol)) => *symbol,
            Some(UnitReferenceTarget::Declaration(declaration)) => self
                .signatures
                .declaration(*declaration)
                .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?
                .symbol(),
            _ => return Ok(None),
        };
        let kind = self
            .names
            .source_units()
            .get(symbol.source_unit().index())
            .and_then(|source| source.resolution().symbols().get(symbol.symbol().index()))
            .map(|symbol| symbol.kind())
            .ok_or(CompilationUnitTypeError::MissingDeclarationSymbol)?;
        Ok(matches!(
            kind,
            SymbolKind::Variable
                | SymbolKind::ValueParameter
                | SymbolKind::LambdaParameter
                | SymbolKind::ForBinding
                | SymbolKind::DestructuringBinding
        )
        .then_some((symbol, kind)))
    }

    fn assignment_target_contract(
        &self,
        source: SourceUnitId,
        target: ExpressionId,
    ) -> Result<Option<(UnitTypeId, Span)>, CompilationUnitTypeError> {
        if self.expression_category(source, target) != ExpressionCategory::Place {
            return Ok(None);
        }
        let node = self
            .file(source)
            .ast()
            .expressions()
            .get(target)
            .map_err(TypeCheckingError::from)?;
        match node.payload() {
            Expression::Group { expression } => {
                self.assignment_target_contract(source, *expression)
            }
            Expression::Name => Ok(
                match self.reference(source, node.span(), Namespace::Value) {
                    Some(UnitReferenceTarget::Declaration(declaration)) => {
                        self.signatures.declaration(*declaration).map(|signature| {
                            (
                                self.parts
                                    .symbol_types
                                    .get(&signature.symbol())
                                    .copied()
                                    .unwrap_or(signature.ty()),
                                self.names.index().declarations()[declaration.index()].name_span(),
                            )
                        })
                    }
                    Some(UnitReferenceTarget::Symbol(symbol)) => {
                        let ty = self
                            .parts
                            .symbol_types
                            .get(symbol)
                            .copied()
                            .or_else(|| self.signatures.symbol_type(*symbol));
                        ty.map(|ty| self.unit_symbol_span(*symbol).map(|span| (ty, span)))
                            .transpose()?
                    }
                    _ => None,
                },
            ),
            Expression::Member { .. } => {
                let target = UnitExpressionId::new(source, target);
                if self.parts.box_value_receivers.contains_key(&target)
                    && let Some(&ty) = self.parts.expression_types.get(&target)
                {
                    return Ok(Some((ty, node.span())));
                }
                if self.storage_value_is_pending(target)
                    && let Some(&field) = self.parts.storage_recovery.pending_fields.get(&target)
                    && let Some(&ty) = self.parts.expression_types.get(&target)
                {
                    return self.unit_symbol_span(field).map(|span| Some((ty, span)));
                }
                self.parts
                    .aggregate_projections
                    .iter()
                    .find(|projection| projection.expression() == target)
                    .map(|projection| {
                        self.unit_symbol_span(projection.field())
                            .map(|span| (projection.ty(), span))
                    })
                    .transpose()
            }
            _ => Ok(None),
        }
    }
}
