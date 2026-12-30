//! Compilation-unit typed body construction, identity, queries and admission gates.
use crate::type_checking::{DeferredReason, IntrinsicTypeConstructor, UnitTypeKind};

use super::*;

#[cfg(test)]
std::thread_local! {
    static FACT_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl CompilationUnitTypes {
    #[cfg(test)]
    pub(crate) fn fact_check_count() -> usize {
        FACT_CHECKS.get()
    }

    /// 查询有插值的字符串已解析的执行步骤。纯文本与尚未恢复的插值均无计划。
    #[must_use]
    pub fn interpolation_plan(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&[UnitInterpolationPart]> {
        self.interpolation_plans.get(&expression).map(Vec::as_slice)
    }

    /// 返回 source/statement 顺序稳定的完整 borrowed provider 计划。
    #[must_use]
    pub fn sequential_iterations(&self) -> &[super::super::UnitSequentialIterationDescriptor] {
        &self.iterations
    }

    /// 按 source-qualified statement identity 查询，不接受裸局部 ID。
    #[must_use]
    pub fn sequential_iteration(
        &self,
        statement: UnitStatementId,
    ) -> Option<&super::super::UnitSequentialIterationDescriptor> {
        self.iterations
            .binary_search_by_key(&statement, |plan| plan.statement())
            .ok()
            .map(|index| &self.iterations[index])
    }

    pub(crate) fn new(
        signatures: CompilationUnitSignatures,
        parts: CompilationUnitTypeParts,
        body_diagnostics: Vec<Diagnostic>,
        diagnostics: Vec<Diagnostic>,
    ) -> Self {
        let provenance = BodyTypeProvenance {
            analysis_owner: Arc::new(()),
        };
        // Build after trial rollback; keep the existing iteration order and first match.
        let mut assignment_positions = BTreeMap::new();
        for (position, assignment) in parts.assignments.iter().enumerate() {
            assignment_positions
                .entry(assignment.expression())
                .or_insert(position);
        }
        let mut call_positions = BTreeMap::new();
        for (position, call) in parts.calls.iter().enumerate() {
            call_positions.entry(call.expression()).or_insert(position);
        }
        Self {
            assignment_positions,
            call_positions,
            recovery_ownership: parts.recovery_ownership,
            resource_classifications: crate::type_checking::resource::ResourceCache::new(),
            iterations: parts.iterations,
            provenance,
            constant_declaration_count: parts.constant_declaration_count,
            constants: parts.constants,
            constant_selections: parts.constant_selections,
            signatures,
            expression_types: parts.expression_types,
            expression_categories: parts.expression_categories,
            expression_falls_through: parts.expression_falls_through,
            loop_falls_through: parts.loop_falls_through,
            constructor_return_whiles: parts.constructor_return_whiles,
            constructor_return_operands: parts.constructor_return_operands,
            when_closed_after: parts.when_closed_after,
            ordinary_boolean_flow: parts.ordinary_boolean_flow,
            storage_recovery: parts.storage_recovery,
            type_ref_types: parts.type_ref_types,
            symbol_types: parts.symbol_types,
            parameter_modes: parts.parameter_modes,
            assignments: parts.assignments,
            calls: parts.calls,
            aggregate_projections: parts.aggregate_projections,
            constructions: parts.constructions,
            destructurings: parts.destructurings,
            runtime_field_layouts: parts.runtime_field_layouts,
            ownership_primitives: parts.ownership_primitives,
            box_value_receivers: parts.box_value_receivers,
            box_unbox_receivers: parts.box_unbox_receivers,
            thread_join_receivers: parts.thread_join_receivers,
            rc_operations: parts.rc_operations,
            deferred_box_payload_reads: parts.deferred_box_payload_reads,
            deferred_box_shared_calls: parts.deferred_box_shared_calls,
            string_operations: parts.string_operations,
            interpolation_plans: parts.interpolation_plans,
            completed_root_displays: parts.completed_root_displays,
            integer_operations: parts.integer_operations,
            integer_range_operations: parts.integer_range_operations,
            container_constructions: parts.container_constructions,
            container_sizes: parts.container_sizes,
            range_sizes: parts.range_sizes,
            container_get_or_nulls: parts.container_get_or_nulls,
            container_appends: parts.container_appends,
            container_clears: parts.container_clears,
            container_remove_ats: parts.container_remove_ats,
            container_remove_lasts: parts.container_remove_lasts,
            container_remove_firsts: parts.container_remove_firsts,
            container_insert_ats: parts.container_insert_ats,
            container_swaps: parts.container_swaps,
            element_places: parts.element_places,
            range_element_places: parts.range_element_places,
            map_descriptors: parts.map_descriptors,
            sequential_when_memberships: parts.sequential_when_memberships,
            nullable: parts.nullable,
            result_propagations: parts.result_propagations,
            body_diagnostics,
            diagnostics,
        }
    }

    /// 检查该产物是否来自给定 inputs、names 与 type environment 身份链。
    #[must_use]
    pub fn is_compatible_with(
        &self,
        sources: &SourceMap,
        inputs: &[SourceUnitInput<'_>],
        names: &ValidatedCompilationUnitNames,
        environment: &TypeEnvironment,
    ) -> bool {
        self.signatures
            .is_compatible_with(sources, inputs, names, environment)
    }

    pub(crate) fn is_compatible_with_raw(
        &self,
        sources: &SourceMap,
        inputs: &[SourceUnitInput<'_>],
        names: &CompilationUnitNames,
        environment: &TypeEnvironment,
    ) -> bool {
        self.signatures
            .is_compatible_with_raw(sources, inputs, names, environment)
    }

    /// 判断两个 body typed product 是否来自同一次分析；克隆保留身份。
    #[must_use]
    pub fn is_same_analysis(&self, other: &Self) -> bool {
        Arc::ptr_eq(
            &self.provenance.analysis_owner,
            &other.provenance.analysis_owner,
        )
    }

    /// Exact non-contextual formatter roots elaborated on this typed product.
    pub(crate) fn completed_root_display(
        &self,
        operand: UnitExpressionId,
    ) -> Option<UnitCallableTarget> {
        self.completed_root_displays.get(&operand).copied()
    }

    pub(crate) const fn analysis_owner(&self) -> &Arc<()> {
        &self.provenance.analysis_owner
    }

    /// 返回 body 阶段沿用的 unit-wide signatures。
    #[must_use]
    pub const fn signatures(&self) -> &CompilationUnitSignatures {
        &self.signatures
    }

    /// 返回 signature 与 body 共享的唯一 unit-global type table。
    #[must_use]
    pub const fn types(&self) -> &UnitTypeTable {
        self.signatures.types()
    }

    /// 返回 unit-global 类型的条件 `Copyable` 判定；与 body 类型检查共用同一算法。
    #[must_use]
    pub fn copyability(&self, ty: UnitTypeId) -> Copyability {
        checker::copyability::unit_copyability(&self.signatures, ty)
    }

    /// 类型（含可空层与类型实参）是否由类型参数构成：代入后它可能变成 `Copyable`。
    pub(crate) fn mentions_type_parameter(&self, ty: UnitTypeId) -> bool {
        match self.types().get(ty) {
            Some(UnitTypeKind::TypeParameter(_)) => true,
            Some(UnitTypeKind::Nullable(inner) | UnitTypeKind::StaticSelf(inner)) => {
                self.mentions_type_parameter(*inner)
            }
            Some(
                UnitTypeKind::Nominal { arguments, .. } | UnitTypeKind::Intrinsic { arguments, .. },
            ) => arguments.iter().any(|ty| self.mentions_type_parameter(*ty)),
            _ => false,
        }
    }

    pub(crate) fn transferability(&self, ty: UnitTypeId) -> UnitTransferability {
        checker::copyability::unit_transferability(&self.signatures, ty)
    }

    /// 查询 source-qualified expression 的规范类型。
    #[must_use]
    pub fn expression_type(&self, expression: UnitExpressionId) -> Option<UnitTypeId> {
        self.expression_types.get(&expression).copied()
    }

    /// 返回 source-qualified expression typed facts。
    #[must_use]
    pub const fn expression_types(&self) -> &BTreeMap<UnitExpressionId, UnitTypeId> {
        &self.expression_types
    }

    /// 查询 source-qualified expression 的类型层面类别。
    #[must_use]
    pub fn expression_category(&self, expression: UnitExpressionId) -> Option<ExpressionCategory> {
        self.expression_categories.get(&expression).copied()
    }

    /// 返回源码稳定顺序的成功普通替换赋值事实。
    #[must_use]
    pub fn assignments(&self) -> &[UnitAssignmentDescriptor] {
        &self.assignments
    }

    /// 查询一个成功普通替换赋值 expression 的 descriptor。
    #[must_use]
    pub fn assignment(&self, expression: UnitExpressionId) -> Option<UnitAssignmentDescriptor> {
        self.assignment_positions
            .get(&expression)
            .and_then(|&position| self.assignments.get(position))
            .copied()
    }

    /// 返回源码稳定顺序的成功 call facts。
    #[must_use]
    pub fn calls(&self) -> &[UnitCallDescriptor] {
        &self.calls
    }

    /// 查询一个成功 call expression 的 descriptor。
    #[must_use]
    pub fn call(&self, expression: UnitExpressionId) -> Option<&UnitCallDescriptor> {
        self.call_positions
            .get(&expression)
            .and_then(|&position| self.calls.get(position))
            .filter(|descriptor| descriptor.expression() == expression)
    }

    /// 返回源码稳定顺序的聚合分量投影事实。
    #[must_use]
    pub fn aggregate_projections(&self) -> &[UnitAggregateProjectionDescriptor] {
        &self.aggregate_projections
    }

    /// 查询一个字段访问或结构分量 call 的投影事实。
    #[must_use]
    pub fn aggregate_projection(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitAggregateProjectionDescriptor> {
        self.aggregate_projections
            .iter()
            .copied()
            .find(|projection| projection.expression() == expression)
    }

    /// Resolve the ordered typed path only; this does not grant a borrow or cleanup.
    /// The narrow checked reader permits one List address, optionally one owned
    /// class field hop, then a Copy Int field. No projection is flattened.
    #[doc(hidden)]
    pub fn bounded_indexed_copy_field_path(
        &self,
        member: UnitExpressionId,
    ) -> Option<(
        UnitElementPlaceDescriptor,
        Option<UnitAggregateProjectionDescriptor>,
        UnitAggregateProjectionDescriptor,
    )> {
        let int = self
            .types()
            .builtin(crate::type_checking::BuiltinType::Int)?;
        self.bounded_indexed_field_path(member, int)
    }

    // Type identity only. This must never stand in for a checked loan.
    pub(crate) fn bounded_indexed_field_path(
        &self,
        member: UnitExpressionId,
        result: UnitTypeId,
    ) -> Option<(
        UnitElementPlaceDescriptor,
        Option<UnitAggregateProjectionDescriptor>,
        UnitAggregateProjectionDescriptor,
    )> {
        use crate::type_checking::{
            BuiltinType, NominalKind, SequentialContainerKind,
            UnitAggregateProjectionReceiver::Expression, UnitTypeKind,
        };
        let leaf = self.aggregate_projection(member)?;
        let Expression(receiver) = leaf.receiver() else {
            return None;
        };
        let class = |ty| {
            let Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) = self.types().get(ty)
            else {
                return false;
            };
            arguments.is_empty()
                && self
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|row| row.nominal())
                    .is_some_and(|row| row.kind() == NominalKind::Class)
        };
        let (address, intermediate) = if let Some(address) = self.element_place(receiver) {
            (address, None)
        } else {
            let field = self.aggregate_projection(receiver)?;
            let Expression(element) = field.receiver() else {
                return None;
            };
            if !class(field.ty()) || self.expression_type(receiver) != Some(field.ty()) {
                return None;
            }
            (self.element_place(element)?, Some(field))
        };
        let element = address.expression();
        let int = self.types().builtin(BuiltinType::Int)?;
        ([receiver, element, address.receiver(), address.index()]
            .into_iter()
            .all(|id| id.source_unit() == member.source_unit())
            && address.container() == SequentialContainerKind::List
            && self.expression_type(element) == Some(address.element_type())
            && class(address.element_type())
            && leaf.ty() == result
            && self.expression_type(member) == Some(result)
            && self.expression_type(address.index()) == Some(int))
        .then_some((address, intermediate, leaf))
    }

    /// 返回源码稳定顺序的 String intrinsic 操作。
    #[must_use]
    pub fn string_operations(&self) -> &[UnitStringOperationDescriptor] {
        &self.string_operations
    }

    /// 查询已绑定 receiver 的显式 String 操作。
    #[must_use]
    pub fn string_operation(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitStringOperationDescriptor> {
        self.string_operations
            .iter()
            .copied()
            .find(|operation| operation.expression() == expression)
    }

    /// 返回源码稳定顺序的 Integer intrinsic 操作。
    #[must_use]
    pub fn integer_operations(&self) -> &[UnitIntegerOperationDescriptor] {
        &self.integer_operations
    }

    /// Numeric Range facts in stable source-qualified order.
    pub fn integer_range_operations(&self) -> &[UnitIntegerRangeOperationDescriptor] {
        &self.integer_range_operations
    }
    /// Query one numeric Range operation by source identity.
    pub fn integer_range_operation(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitIntegerRangeOperationDescriptor> {
        self.integer_range_operations
            .iter()
            .find(|fact| fact.expression() == expression)
    }

    /// 查询已绑定 receiver 的显式 Integer 操作。
    #[must_use]
    pub fn integer_operation(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitIntegerOperationDescriptor> {
        self.integer_operations
            .iter()
            .copied()
            .find(|operation| operation.expression() == expression)
    }

    /// 返回源码稳定顺序的原子所有权原语静态事实；错误产物不发布此表。
    #[must_use]
    pub fn ownership_primitives(&self) -> &[UnitOwnershipPrimitiveDescriptor] {
        &self.ownership_primitives
    }

    /// 查询 compiler-bound 原语；普通同名源码调用返回 None。
    #[must_use]
    pub fn ownership_primitive(
        &self,
        expression: UnitExpressionId,
    ) -> Option<UnitOwnershipPrimitiveDescriptor> {
        self.ownership_primitives
            .iter()
            .copied()
            .find(|fact| fact.expression() == expression)
    }

    /// 返回内建 Box.value 只读投影的源限定 Box receiver。
    #[must_use]
    pub fn box_value_receiver(&self, expression: UnitExpressionId) -> Option<UnitExpressionId> {
        let receiver = *self.box_value_receivers.get(&expression)?;
        self.has_box_payload_type(expression, receiver)
            .then_some(receiver)
    }

    /// Returns the intrinsic call and its consumed Box receiver in source order.
    pub fn box_unboxes(&self) -> impl Iterator<Item = (UnitExpressionId, UnitExpressionId)> + '_ {
        self.box_unbox_receivers.keys().filter_map(|&call| {
            self.box_unbox_receiver(call)
                .map(|receiver| (call, receiver))
        })
    }

    /// SPEC-0915：按源码顺序返回 `Thread.join()` 调用及其按值消费的接收者。
    pub fn thread_joins(&self) -> impl Iterator<Item = (UnitExpressionId, UnitExpressionId)> + '_ {
        self.thread_join_receivers
            .iter()
            .map(|(&call, &receiver)| (call, receiver))
    }

    /// SPEC-0915：`Thread.join()` 调用按值消费的接收者。
    #[must_use]
    pub fn thread_join_receiver(&self, call: UnitExpressionId) -> Option<UnitExpressionId> {
        self.thread_join_receivers.get(&call).copied()
    }

    /// Returns the receiver of a proven intrinsic Box.unbox call.
    pub fn box_unbox_receiver(&self, call: UnitExpressionId) -> Option<UnitExpressionId> {
        let receiver = *self.box_unbox_receivers.get(&call)?;
        self.has_box_payload_type(call, receiver)
            .then_some(receiver)
    }

    fn has_box_payload_type(&self, result: UnitExpressionId, receiver: UnitExpressionId) -> bool {
        let Some(ty) = self.expression_type(receiver) else {
            return false;
        };
        let Some(super::super::UnitTypeKind::Intrinsic {
            constructor: crate::type_checking::IntrinsicTypeConstructor::Box,
            arguments,
        }) = self.types().get(ty)
        else {
            return false;
        };
        matches!(arguments.as_slice(), [payload] if Some(*payload) == self.expression_type(result))
    }

    /// Recognizes a deferred intrinsic `Box<T>.value` and its exact receiver.
    ///
    /// This is a recovery fact, not a completed expression or permission to
    /// read, move, or borrow a payload. Final admission continues to refuse it.
    #[must_use]
    pub fn deferred_box_payload_read(
        &self,
        expression: UnitExpressionId,
    ) -> Option<(UnitExpressionId, UnitTypeId)> {
        if !matches!(
            self.expression_type(expression)
                .and_then(|ty| self.types().get(ty)),
            Some(UnitTypeKind::Deferred(DeferredReason::MemberAccess))
        ) {
            return None;
        }
        self.box_payload_projection(expression)
    }

    pub(crate) fn box_payload_projection(
        &self,
        expression: UnitExpressionId,
    ) -> Option<(UnitExpressionId, UnitTypeId)> {
        let (receiver, payload) = *self.deferred_box_payload_reads.get(&expression)?;
        matches!(
            self.expression_type(receiver).and_then(|ty| self.types().get(ty)),
            Some(UnitTypeKind::Intrinsic { constructor: IntrinsicTypeConstructor::Box, arguments })
                if arguments.as_slice() == [payload]
        )
        .then_some((receiver, payload))
    }

    /// A recovery-only direct call candidate, not a published Unit call.
    pub(crate) fn deferred_box_shared_call(
        &self,
        expression: UnitExpressionId,
    ) -> Option<(DeclarationId, UnitExpressionId)> {
        if self.call(expression).is_some()
            || !matches!(
                self.expression_type(expression)
                    .and_then(|ty| self.types().get(ty)),
                Some(UnitTypeKind::Deferred(DeferredReason::Call))
            )
        {
            return None;
        }
        let (declaration, argument) = *self.deferred_box_shared_calls.get(&expression)?;
        let (_, payload) = self.deferred_box_payload_read(argument)?;
        let callable = self.signatures().declaration(declaration)?.callable()?;
        let [parameter] = callable.parameters() else {
            return None;
        };
        (callable.receiver().is_none()
            && callable.type_parameters().is_empty()
            && callable.result_source() == crate::type_checking::CallableResultSource::Owned
            && parameter.mode() == ParameterMode::Borrow
            && parameter.ty() == payload
            && expression.source_unit() == argument.source_unit())
        .then_some((declaration, argument))
    }

    pub(crate) fn typed_box_shared_call(
        &self,
        expression: UnitExpressionId,
    ) -> Option<(DeclarationId, UnitExpressionId)> {
        let (declaration, argument) = *self.deferred_box_shared_calls.get(&expression)?;
        let (_, payload) = self.box_payload_projection(argument)?;
        let call = self.call(expression)?;
        let [formal] = call.arguments() else {
            return None;
        };
        (self.expression_type(argument) == Some(payload)
            && call.instance().target() == UnitCallTarget::Declaration(declaration)
            && call.instance().type_arguments().is_empty()
            && call.receiver().is_none()
            && call.result_source() == crate::type_checking::CallableResultSource::Owned
            && !call.aborts()
            && !formal.crosses_thread()
            && formal.argument_index() == 0
            && formal.parameter_index() == 0
            && formal.mode() == ParameterMode::Borrow
            && formal.parameter_type() == payload
            && expression.source_unit() == argument.source_unit())
        .then_some((declaration, argument))
    }

    /// 返回源码稳定顺序的 intrinsic `Rc<T>` operation facts。
    #[must_use]
    pub fn rc_operations(&self) -> &[UnitRcOperationDescriptor] {
        &self.rc_operations
    }

    /// 查询指定 source-qualified expression 的 intrinsic `Rc<T>` operation。
    #[must_use]
    pub fn rc_operation(&self, expression: UnitExpressionId) -> Option<UnitRcOperationDescriptor> {
        self.rc_operations
            .iter()
            .copied()
            .find(|operation| operation.expression() == expression)
    }

    /// 返回源码稳定顺序的成功 construction facts。
    #[must_use]
    pub fn constructions(&self) -> &[UnitConstructionDescriptor] {
        &self.constructions
    }

    /// 查询一个成功 construction expression 的 descriptor。
    #[must_use]
    pub fn construction(
        &self,
        expression: UnitExpressionId,
    ) -> Option<&UnitConstructionDescriptor> {
        self.constructions
            .iter()
            .find(|descriptor| descriptor.expression() == expression)
    }

    /// 返回源码稳定顺序的有效 value-class 解构事实。
    #[must_use]
    pub fn destructurings(&self) -> &[UnitDestructuringDescriptor] {
        &self.destructurings
    }

    /// 查询一条 source-qualified statement 的有效解构事实。
    #[must_use]
    pub fn destructuring(
        &self,
        statement: UnitStatementId,
    ) -> Option<&UnitDestructuringDescriptor> {
        self.destructurings
            .iter()
            .find(|descriptor| descriptor.statement() == statement)
    }

    /// 返回按 owner `UnitTypeId` 稳定排序的 ordinary-class runtime field layouts。
    #[must_use]
    pub fn runtime_field_layouts(&self) -> &[UnitRuntimeFieldLayoutDescriptor] {
        &self.runtime_field_layouts
    }

    /// 查询一个 concrete ordinary-class owner 的 runtime field layout。
    #[must_use]
    pub fn runtime_field_layout(
        &self,
        owner_type: UnitTypeId,
    ) -> Option<&UnitRuntimeFieldLayoutDescriptor> {
        self.runtime_field_layouts
            .binary_search_by_key(&owner_type.index(), |layout| layout.owner_type().index())
            .ok()
            .map(|index| &self.runtime_field_layouts[index])
    }

    /// 查询 source-qualified type reference 的规范类型。
    #[must_use]
    pub fn type_ref_type(&self, type_ref: UnitTypeRefId) -> Option<UnitTypeId> {
        self.type_ref_types
            .get(&type_ref)
            .copied()
            .or_else(|| self.signatures.type_ref_type(type_ref))
    }

    /// 返回 source-qualified type-reference typed facts。
    #[must_use]
    pub const fn type_ref_types(&self) -> &BTreeMap<UnitTypeRefId, UnitTypeId> {
        &self.type_ref_types
    }

    /// 查询 source-qualified symbol 的 body 类型，再回退到 signature 类型。
    #[must_use]
    pub fn symbol_type(&self, symbol: UnitSymbolId) -> Option<UnitTypeId> {
        self.symbol_types
            .get(&symbol)
            .copied()
            .or_else(|| self.signatures.symbol_type(symbol))
    }

    /// 返回 body 阶段新增的 source-qualified symbol typed facts。
    #[must_use]
    pub const fn body_symbol_types(&self) -> &BTreeMap<UnitSymbolId, UnitTypeId> {
        &self.symbol_types
    }

    /// 查询已采用 expected callable contract 的 lambda 参数模式。
    #[must_use]
    pub fn body_parameter_mode(&self, symbol: UnitSymbolId) -> Option<ParameterMode> {
        self.parameter_modes.get(&symbol).copied()
    }

    /// 返回按 source-qualified symbol 排序的 lambda 参数模式事实。
    #[must_use]
    pub const fn body_parameter_modes(&self) -> &BTreeMap<UnitSymbolId, ParameterMode> {
        &self.parameter_modes
    }

    /// 返回已经按 stable source key、byte span 与 code 排序的 body 类型诊断。
    ///
    /// signature 诊断仍由 [`Self::signatures`] 暴露；完整 driver 接线后再统一发布聚合集合。
    #[must_use]
    pub fn body_diagnostics(&self) -> &[Diagnostic] {
        &self.body_diagnostics
    }

    /// 返回 signature 与 body 类型阶段统一排序后的诊断。
    #[must_use]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// 返回原子发布的常量事实；错误或未完成求值时为 None。
    pub const fn constants(&self) -> Option<&UnitConstantFacts> {
        self.constants.as_ref()
    }

    /// 同一完整判据供能力验证与后续 producer 继承；原 required-fact 校验不缩减。
    pub(crate) fn has_valid_type_facts(&self) -> bool {
        #[cfg(test)]
        FACT_CHECKS.set(FACT_CHECKS.get() + 1);
        self.signatures.is_valid()
            && self.storage_recovery.pending_iterations.is_empty()
            && !self
                .diagnostics
                .iter()
                .any(|d| d.severity() == Severity::Error)
            && self.ownership_primitives_are_valid()
            && self.integer_operations_are_valid()
            && self.integer_range_operations_are_valid()
            && self.numeric_range_iterations_are_valid()
            && self.map_iterations_are_valid()
    }

    pub(crate) fn has_valid_basic_types(&self) -> bool {
        self.has_valid_type_facts()
            && self.constant_declaration_count == 0
            && self.constant_selections.is_empty()
    }

    pub(crate) fn has_valid_constant_types(&self) -> bool {
        self.has_valid_type_facts() && self.constants.is_some()
    }

    /// 发布独立常量能力；不转换成基础 ownership/native 输入。
    pub fn validate_constants(self) -> Result<ConstEnabledTypedUnit, Box<Self>> {
        if self.has_valid_constant_types() {
            Ok(ConstEnabledTypedUnit(self))
        } else {
            Err(Box::new(self))
        }
    }

    /// 上游 names、signature/body 无 error 且不含常量声明或读取时发布基础 ownership view。
    /// 常量读取仍需独立 const-enabled capability，不能借此绕过其验证。
    pub fn validate(self) -> Result<ValidatedCompilationUnitTypes, Box<Self>> {
        if self.has_valid_basic_types() {
            Ok(ValidatedCompilationUnitTypes(self))
        } else {
            Err(Box::new(self))
        }
    }
}

#[cfg(test)]
mod assignment_index_tests {
    use super::*;
    use crate::{
        lexer::lex,
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        parser::parse_file,
        source::SourceMap,
        type_checking::{check_compilation_unit_types, standard_environments},
    };

    #[test]
    fn assignment_lookup_uses_source_qualified_first_row_index() {
        let mut sources = SourceMap::new();
        let x = sources
            .add_source("x.ko", "package x\nfun main(): Unit { var n = 0; n = 1 }")
            .unwrap();
        let y = sources
            .add_source("y.ko", "package y\nfun main(): Unit { var n = 0; n = 1 }")
            .unwrap();
        let x_file = parse_file(&sources, &lex(&sources, x).unwrap()).unwrap();
        let y_file = parse_file(&sources, &lex(&sources, y).unwrap()).unwrap();
        let inputs = [
            SourceUnitInput::new("app", "x/x.ko", x, &x_file),
            SourceUnitInput::new("app", "y/y.ko", y, &y_file),
        ];
        let (names_environment, types_environment) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names_environment)
            .unwrap()
            .validate()
            .unwrap();
        let base =
            check_compilation_unit_types(&sources, &inputs, &names, &types_environment).unwrap();
        let [first, second] = base.assignments() else {
            panic!("one real assignment per source");
        };
        assert_eq!(
            first.expression().expression(),
            second.expression().expression()
        );
        assert_ne!(
            first.expression().source_unit(),
            second.expression().source_unit()
        );

        // Model duplicate publication with a different payload; preserve iteration
        // order and first-wins lookup, without relying on how trial facts arise.
        let duplicate = UnitAssignmentDescriptor::new(
            first.expression(),
            first.target(),
            first.value(),
            first.operator(),
            first.target_type(),
            !first.falls_through(),
        );
        let rows = vec![*first, *second, duplicate];
        let mut indexed = CompilationUnitTypes::new(
            base.signatures().clone(),
            CompilationUnitTypeParts {
                assignments: rows.clone(),
                ..Default::default()
            },
            Vec::new(),
            Vec::new(),
        );
        assert_eq!(indexed.assignments(), rows);
        assert_eq!(indexed.assignment(first.expression()), Some(*first));
        assert_eq!(indexed.assignment(second.expression()), Some(*second));

        // Deliberately break only the private index in this test: the Vec rows
        // remain. A linear lookup or a fallback scan would still return first.
        assert_eq!(
            indexed.assignment_positions.remove(&first.expression()),
            Some(0)
        );
        assert_eq!(indexed.assignment(first.expression()), None);
        assert_eq!(indexed.assignment(second.expression()), Some(*second));
        assert_eq!(indexed.assignments(), rows);
    }
}
