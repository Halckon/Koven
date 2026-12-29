//! Subset rules for sequential containers (`Array<T>`, `List<T>`, `MutableList<T>`):
//! construction (`arrayOf`, `listOf`, `mutableListOf`, `MutableList<T>()`), `.size`,
//! Copyable indexing `xs[i]`, borrowed element arguments `f(xs[i])`, element assignment
//! `xs[i] = v`, and `MutableList<T>` mutating operations.
use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    ownership_checking::{LoanKind, UnitLoanTarget, UnitReceiverOwnershipTarget},
    parser::Expression,
    source::Span,
    type_checking::{
        BuiltinType, ContainerConstructionKind, Copyability, ExpressionCategory,
        IntrinsicTypeConstructor, ParameterMode, SequentialContainerKind, UnitTypeId, UnitTypeKind,
    },
};

use super::Checker;
use crate::ssa::refine::RefineBody;

// The production gate is evaluated exactly once in both configurations.
// Only a scoped test observation records that already-computed result.
macro_rules! observed_array_gate {
    ($checker:expr, $source:expr, $stage:literal, $gate:expr) => {{
        let admitted = $gate;
        #[cfg(test)]
        if let Ok(node) = $checker.inputs.parsed.ast().expressions().get($source) {
            crate::ssa::refine::route_gate_trace::factory_gate(
                $checker.inputs.span,
                node.span(),
                $stage,
                admitted,
            );
        }
        admitted
    }};
}

macro_rules! observed_array_option {
    ($checker:expr, $source:expr, $stage:literal, $gate:expr) => {{
        let result = $gate;
        #[cfg(test)]
        if let Ok(node) = $checker.inputs.parsed.ast().expressions().get($source) {
            crate::ssa::refine::route_gate_trace::factory_gate(
                $checker.inputs.span,
                node.span(),
                $stage,
                result.is_some(),
            );
        }
        result
    }};
}

mod borrowed_element;
#[cfg(test)]
mod compound_drop_work;
mod element_assign;
mod element_field;
mod element_operand;
mod get_or_null;
mod iteration_source;
mod runtime_statement;
mod standalone_array_for;
mod swap;

impl Checker<'_, '_> {
    /// A concrete sequential container (`Array<T>`, `List<T>`, `MutableList<T>`) whose
    /// element type is a supported storage type.
    pub(super) fn container_element(&self, ty: UnitTypeId) -> Option<UnitTypeId> {
        self.container_element_seen(ty, &mut BTreeSet::new())
    }

    pub(super) fn container_element_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> Option<UnitTypeId> {
        let Some(UnitTypeKind::Intrinsic {
            constructor:
                IntrinsicTypeConstructor::Array
                | IntrinsicTypeConstructor::List
                | IntrinsicTypeConstructor::MutableList,
            arguments,
        }) = self.kind(ty)
        else {
            return None;
        };
        let [element] = arguments.as_slice() else {
            return None;
        };
        (self.unit(*element) || self.storage_type_seen(*element, active)).then_some(*element)
    }

    /// Whether any sequential-container or map typed fact claims `expression`.
    pub(super) fn has_container_fact(&self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        typed.container_construction(id).is_some()
            || typed.container_size(id).is_some()
            || typed.container_get_or_null(id).is_some()
            || self.inputs.value_element(id).is_some()
            || typed.container_append(id).is_some()
            || typed.container_clear(id).is_some()
            || typed.container_remove_at(id).is_some()
            || typed.container_remove_first(id).is_some()
            || typed.container_remove_last(id).is_some()
            || typed.container_insert_at(id).is_some()
            || typed.container_swap(id).is_some()
            || self.has_map_fact(expression)
    }

    pub(super) fn container_operation(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        if typed.container_construction(id).is_some() {
            return self.container_construction(expression);
        }
        if typed.container_size(id).is_some() {
            return self.container_size(expression);
        }
        if typed.container_get_or_null(id).is_some() {
            return self.container_get_or_null(expression);
        }
        if self.inputs.value_element(id).is_some() {
            return self.container_index(expression);
        }
        if typed.container_append(id).is_some() {
            return self.container_append(expression);
        }
        if typed.container_clear(id).is_some() {
            return self.container_clear(expression);
        }
        if typed.container_remove_at(id).is_some() {
            return self.container_remove_at(expression);
        }
        if typed.container_remove_first(id).is_some() {
            return self.container_remove_first(expression);
        }
        if typed.container_remove_last(id).is_some() {
            return self.container_remove_last(expression);
        }
        if typed.container_insert_at(id).is_some() {
            return self.container_insert_at(expression);
        }
        if typed.container_swap(id).is_some() {
            return self.container_swap(expression);
        }
        self.map_operation(expression)
    }

    fn container_construction(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_construction(id).cloned() else {
            return false;
        };
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let Expression::Call { arguments, .. } = node.payload() else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        let constructor = match descriptor.container() {
            SequentialContainerKind::Array => IntrinsicTypeConstructor::Array,
            SequentialContainerKind::List => IntrinsicTypeConstructor::List,
            SequentialContainerKind::MutableList => IntrinsicTypeConstructor::MutableList,
        };
        if descriptor.expression() != id
            || self.expression_type(expression) != Some(container_ty)
            || self.inputs.typed.expression_category(id) != Some(ExpressionCategory::Temporary)
            || self.container_element(container_ty) != Some(element_ty)
            || !matches!(
                self.kind(container_ty),
                Some(UnitTypeKind::Intrinsic { constructor: actual, arguments: args })
                    if *actual == constructor && args.as_slice() == [element_ty]
            )
            || arguments.len() != descriptor.parameter_modes().len()
            || (descriptor.kind() == ContainerConstructionKind::RuntimeLength
                && self.span_has_non_abort_jump(node.span()))
        {
            return false;
        }
        let ok = match descriptor.kind() {
            ContainerConstructionKind::EmptyMutableList => {
                descriptor.container() == SequentialContainerKind::MutableList
                    && arguments.is_empty()
                    && descriptor.parameter_modes().is_empty()
            }
            ContainerConstructionKind::ListForm => {
                descriptor
                    .parameter_modes()
                    .iter()
                    .all(|mode| *mode == ParameterMode::Value)
                    && arguments.iter().all(|argument| {
                        argument.named_prefix.is_none()
                            && argument.mode_marker.is_none()
                            && self.adaptable_element(argument.value, element_ty)
                            && self.delivered(argument.value)
                    })
            }
            ContainerConstructionKind::RuntimeLength => {
                let [size, initializer] = arguments.as_slice() else {
                    return false;
                };
                let size_diverges = self
                    .expression_type(size.value)
                    .is_some_and(|ty| self.nothing(ty));
                matches!(
                    descriptor.container(),
                    SequentialContainerKind::Array | SequentialContainerKind::List
                ) && descriptor.parameter_modes() == [ParameterMode::Borrow, ParameterMode::Borrow]
                    && size.named_prefix.is_none()
                    && initializer.named_prefix.is_none()
                    && matches!(
                        size.mode_marker,
                        None | Some(lang_frontend::parser::ParameterModeMarker::Borrow(_))
                    )
                    && matches!(
                        initializer.mode_marker,
                        None | Some(lang_frontend::parser::ParameterModeMarker::Borrow(_))
                    )
                    && self.is_int_index(size.value)
                    && self.expression(size.value)
                    && (size_diverges || self.runtime_initializer(initializer.value))
            }
        };
        self.migrated |= ok;
        ok
    }

    pub(super) fn runtime_initializer(&mut self, value: ExpressionId) -> bool {
        let root = self.ungrouped(value);
        let Ok(node) = self.inputs.parsed.ast().expressions().get(root) else {
            return false;
        };
        if self.span_has_non_abort_jump(node.span()) {
            return false;
        }
        if self
            .expression_type(root)
            .is_some_and(|ty| self.nothing(ty))
        {
            return self.expression(value);
        }
        if self.span_has_control_transfer(node.span()) {
            return false;
        }
        match node.payload() {
            Expression::CallableReference { receiver: None, .. } => self.known_function(root),
            Expression::Name => {
                self.reference(root).is_some_and(|symbol| {
                    self.known.contains(&symbol)
                        && (self.view_parameter(symbol) || self.callables.contains(&symbol))
                }) || self.known_function(root)
            }
            Expression::Lambda { .. } => {
                self.inputs.owned.callable_origin(self.id(root)).is_some()
                    && self.lambda_formation(root)
            }
            Expression::Call { .. } => self.callable_value(root) && self.expression(value),
            _ => false,
        }
    }

    fn container_size(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_size(id) else {
            return false;
        };
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        let result_ty = self.c(descriptor.result_type());
        let constructor = match descriptor.container() {
            SequentialContainerKind::Array => IntrinsicTypeConstructor::Array,
            SequentialContainerKind::List => IntrinsicTypeConstructor::List,
            SequentialContainerKind::MutableList => IntrinsicTypeConstructor::MutableList,
        };
        if descriptor.expression() != id
            || descriptor.receiver().source_unit() != self.inputs.source_unit
            || descriptor.span() != node.span()
            || self.expression_type(expression) != Some(result_ty)
            || !matches!(
                self.kind(result_ty),
                Some(UnitTypeKind::Builtin(BuiltinType::Int))
            )
            || self.container_element(container_ty) != Some(element_ty)
            || self.expression_type_of(descriptor.receiver()) != Some(container_ty)
            || !matches!(
                self.kind(container_ty),
                Some(UnitTypeKind::Intrinsic { constructor: actual, arguments: args })
                    if *actual == constructor && args.as_slice() == [element_ty]
            )
        {
            return false;
        }
        let receiver = descriptor.receiver().expression();
        if self
            .inputs
            .has_shared_field_operand_loan(expression, receiver)
        {
            let ok = self.shared_container_size_field(receiver, container_ty);
            self.migrated |= ok;
            return ok;
        }
        let ok = (self
            .named_container_binding(receiver, container_ty)
            .is_some()
            || self.narrowed_container(receiver, container_ty)
            || self.nested_element_container(receiver)
            || self.nested_container(receiver)
            || self.expression(receiver))
            && self
                .inputs
                .owned
                .loans()
                .iter()
                .any(|loan| loan.call() == id && loan.kind() == LoanKind::Shared);
        self.migrated |= ok;
        ok
    }

    pub(super) fn swap_projected(
        &mut self,
        operands: &[crate::ssa::refine::element_swap::SwapOperand],
        value_type: UnitTypeId,
    ) -> bool {
        use crate::ssa::refine::element_swap::SwapOperand;

        let accepted = operands.iter().all(|operand| match operand {
            SwapOperand::Root {
                symbol, expression, ..
            } => {
                self.known.contains(symbol)
                    && !self.callables.contains(symbol)
                    && matches!(
                        self.parameter_mode(*symbol),
                        None | Some(ParameterMode::Inout)
                    )
                    && self.symbol_type(*symbol) == Some(value_type)
                    && self.expression_type(*expression) == Some(value_type)
            }
            SwapOperand::Field(field) => {
                self.known.contains(&field.owner)
                    && !self.callables.contains(&field.owner)
                    && matches!(
                        self.parameter_mode(field.owner),
                        None | Some(ParameterMode::Value | ParameterMode::Inout)
                    )
                    && self.symbol_type(field.owner) == Some(field.owner_ty)
                    && self.class_field(field.owner_ty, field.field)
            }
            SwapOperand::ReceiverField(field) => self.class_field(field.owner_type, field.field),
            SwapOperand::Element(element) => {
                self.named_container_binding(element.receiver, element.container)
                    == Some(element.owner)
                    && self.parameter_mode(element.owner) != Some(ParameterMode::Borrow)
                    && self.container_element(element.container) == Some(value_type)
                    && self.is_int_index(element.index)
                    && self.expression(element.index)
            }
        });
        self.migrated |= accepted;
        accepted
    }

    fn container_index(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some((descriptor, range)) = self.inputs.value_element(id) else {
            return false;
        };
        let Some(container_ty) = self.expression_type_of(descriptor.receiver()) else {
            return false;
        };
        let element_ty = self.c(descriptor.element_type());
        let supported = match self.copyability_of(element_ty) {
            Copyability::Copyable => true,
            Copyability::MoveOnly => self.inputs.index_diverges(descriptor),
            Copyability::Unknown | Copyability::Error => false,
        };
        let container_element = if range {
            self.range_view_element(container_ty)
        } else {
            self.container_element(container_ty)
        };
        if descriptor.expression() != id
            || descriptor.receiver().source_unit() != self.inputs.source_unit
            || descriptor.index().source_unit() != self.inputs.source_unit
            || container_element != Some(element_ty)
            || self.expression_type(expression) != Some(element_ty)
            || !supported
        {
            return false;
        }
        let receiver = descriptor.receiver().expression();
        let known_receiver = if self.inputs.is_field_projection(receiver) {
            self.stable_index_field_type(receiver) == Some(container_ty)
        } else {
            self.named_container_owner(receiver, container_ty, true)
                .is_some()
                || self.narrowed_container(receiver, container_ty)
                || self
                    .named_container_binding(receiver, container_ty)
                    .is_some_and(|symbol| self.parameter_mode(symbol) == Some(ParameterMode::Inout))
                || self.nested_element_container(receiver)
                || (self.copyability_of(element_ty) == Copyability::Copyable
                    && (self.nested_container(receiver)
                        || (self.inputs.typed.expression_category(descriptor.receiver())
                            == Some(ExpressionCategory::Temporary)
                            && self.expression(receiver))))
        };
        if !known_receiver {
            return false;
        }
        let index = descriptor.index().expression();
        let ok = self.is_int_index(index) && self.expression(index);
        self.migrated |= ok;
        ok
    }

    fn container_append(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_append(id) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        if descriptor.expression() != id
            || descriptor.element().source_unit() != self.inputs.source_unit
            || !self.mutable_list_type(descriptor.receiver(), container_ty, element_ty)
        {
            return false;
        }
        let receiver = descriptor.receiver().expression();
        if !self.mutable_container_binding(receiver, container_ty)
            && self.inputs.container_append_field(id).is_none()
            && !self.mutable_field_projection(receiver, container_ty)
        {
            return false;
        }
        let element = descriptor.element().expression();
        let ok = self.adaptable_element(element, element_ty) && self.delivered(element);
        self.migrated |= ok;
        ok
    }

    fn container_clear(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_clear(id) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        let ok = descriptor.expression() == id
            && self.mutable_list_owner(descriptor.receiver(), container_ty, element_ty);
        self.migrated |= ok;
        ok
    }

    fn container_remove_at(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_remove_at(id) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        if descriptor.expression() != id
            || descriptor.index().source_unit() != self.inputs.source_unit
            || self.expression_type(expression) != Some(element_ty)
            || !self.mutable_list_owner(descriptor.receiver(), container_ty, element_ty)
        {
            return false;
        }
        let index = descriptor.index().expression();
        let ok = self.is_int_index(index) && self.expression(index);
        self.migrated |= ok;
        ok
    }

    fn container_remove_first(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_remove_first(id) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        let ok = descriptor.expression() == id
            && self.expression_type(expression) == Some(element_ty)
            && self.mutable_list_owner(descriptor.receiver(), container_ty, element_ty);
        self.migrated |= ok;
        ok
    }

    fn container_remove_last(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_remove_last(id) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        let ok = descriptor.expression() == id
            && self.expression_type(expression) == Some(element_ty)
            && self.mutable_list_owner(descriptor.receiver(), container_ty, element_ty);
        self.migrated |= ok;
        ok
    }

    fn container_insert_at(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let Some(descriptor) = self.inputs.typed.container_insert_at(id) else {
            return false;
        };
        let container_ty = self.c(descriptor.container_type());
        let element_ty = self.c(descriptor.element_type());
        if descriptor.expression() != id
            || descriptor.index().source_unit() != self.inputs.source_unit
            || descriptor.element().source_unit() != self.inputs.source_unit
            || !self.mutable_list_owner(descriptor.receiver(), container_ty, element_ty)
        {
            return false;
        }
        let index = descriptor.index().expression();
        let element = descriptor.element().expression();
        let ok = self.is_int_index(index)
            && self.expression(index)
            && self.adaptable_element(element, element_ty)
            && self.delivered(element);
        self.migrated |= ok;
        ok
    }

    fn mutable_list_owner(
        &self,
        receiver: lang_frontend::type_checking::UnitExpressionId,
        container_ty: UnitTypeId,
        element_ty: UnitTypeId,
    ) -> bool {
        self.mutable_list_type(receiver, container_ty, element_ty)
            && (self.mutable_container_binding(receiver.expression(), container_ty)
                || self.mutable_field_projection(receiver.expression(), container_ty))
    }

    /// 可以原地改写的具名容器：自有绑定、`inout` 形参，或判空后的自有可空绑定。
    pub(super) fn mutable_container_binding(
        &self,
        receiver: ExpressionId,
        container_ty: UnitTypeId,
    ) -> bool {
        self.named_container_binding(receiver, container_ty)
            .is_some_and(|symbol| self.parameter_mode(symbol) != Some(ParameterMode::Borrow))
            || self.narrowed_owned_container(receiver, container_ty)
    }

    /// 判空后的自有绑定，且证明来自 `if`/早退而不是 `when` 分支。
    pub(super) fn narrowed_owned_container(
        &self,
        receiver: ExpressionId,
        container_ty: UnitTypeId,
    ) -> bool {
        let id = self.id(self.ungrouped(receiver));
        self.inputs.scoped_when_use(id).is_none()
            && self.inputs.typed.non_null_use(id).is_some_and(|proof| {
                self.view_symbols.contains(&proof.symbol())
                    && self.owned_proof(proof.symbol())
                    && self.c(proof.narrowed_type()) == container_ty
            })
    }

    fn mutable_list_type(
        &self,
        receiver: lang_frontend::type_checking::UnitExpressionId,
        container_ty: UnitTypeId,
        element_ty: UnitTypeId,
    ) -> bool {
        receiver.source_unit() == self.inputs.source_unit
            && self.container_element(container_ty) == Some(element_ty)
            && matches!(
                self.kind(container_ty),
                Some(UnitTypeKind::Intrinsic {
                    constructor: IntrinsicTypeConstructor::MutableList,
                    arguments,
                }) if arguments.as_slice() == [element_ty]
            )
    }

    pub(super) fn named_container_owner(
        &self,
        expression: ExpressionId,
        container_ty: UnitTypeId,
        allow_borrow: bool,
    ) -> Option<UnitSymbolId> {
        let symbol = self.named_container_binding(expression, container_ty)?;
        let mode_ok = match self.parameter_mode(symbol) {
            None | Some(ParameterMode::Value) => true,
            Some(ParameterMode::Borrow) => allow_borrow,
            Some(ParameterMode::Inout) => false,
        };
        mode_ok.then_some(symbol)
    }

    pub(super) fn named_container_binding(
        &self,
        expression: ExpressionId,
        container_ty: UnitTypeId,
    ) -> Option<UnitSymbolId> {
        let root = self.ungrouped(expression);
        let node = self.inputs.parsed.ast().expressions().get(root).ok()?;
        // An extension receiver `this` names its Borrow parameter.
        let (Expression::Name | Expression::This) = node.payload() else {
            return None;
        };
        let id = self.id(root);
        if self.inputs.typed.non_null_use(id).is_some()
            || self
                .inputs
                .constant_owned
                .is_some_and(|owned| owned.materialization_at(id).is_some())
        {
            return None;
        }
        let symbol = self.reference(root)?;
        if !self.known.contains(&symbol)
            || self.callables.contains(&symbol)
            || self.symbol_type(symbol) != Some(container_ty)
            || self.expression_type_of(id) != Some(container_ty)
        {
            return None;
        }
        Some(symbol)
    }

    /// 当前闭包体捕获的外层绑定。
    fn captured(&self, symbol: UnitSymbolId) -> bool {
        matches!(&self.inputs.body, RefineBody::Lambda(thunk)
            if thunk.captures.iter().any(|capture| capture.symbol == symbol))
    }

    /// 判空后的借用形参、自有局部或闭包捕获的容器：读取沿用判空边建立的共享视图。
    pub(super) fn narrowed_container(
        &self,
        receiver: ExpressionId,
        container_ty: UnitTypeId,
    ) -> bool {
        self.inputs
            .typed
            .non_null_use(self.id(self.ungrouped(receiver)))
            .is_some_and(|proof| {
                self.view_symbols.contains(&proof.symbol())
                    && (self.owned_proof(proof.symbol())
                        || self.captured(proof.symbol())
                        || self.inputs.borrowed_nullable_inline_inner(proof.symbol())
                            == Some(container_ty))
                    && self.c(proof.narrowed_type()) == container_ty
            })
    }

    pub(super) fn is_int_index(&self, expression: ExpressionId) -> bool {
        self.expression_type(expression).is_some_and(|ty| {
            matches!(self.kind(ty), Some(UnitTypeKind::Builtin(BuiltinType::Int)))
                || matches!(
                    self.kind(ty),
                    Some(UnitTypeKind::Builtin(BuiltinType::Nothing))
                )
        })
    }

    pub(super) fn adaptable_element(&self, value: ExpressionId, expected: UnitTypeId) -> bool {
        self.expression_type(value).is_some_and(|actual| {
            actual == expected
                || matches!(
                    self.kind(expected),
                    Some(UnitTypeKind::Nullable(inner)) if *inner == actual
                )
        })
    }

    /// `for (x in xs)`, `for (_ in xs)`, and `for ((a, b) in xs)` over a named sequential container.
    pub(super) fn sequential_for(
        &mut self,
        statement: lang_frontend::ast::StatementId,
        source: ExpressionId,
        body: lang_frontend::ast::StatementId,
        span: Span,
    ) -> bool {
        use lang_frontend::{
            ownership_checking::{UnitIterationCleanupAction as Action, UnitIterationSourceAccess},
            type_checking::{IterationProvider, UnitSequentialIterationBinding, UnitStatementId},
        };
        let statement_id = UnitStatementId::new(self.inputs.source_unit, statement);
        if self.inputs.typed.map_iteration(statement_id).is_some() {
            return false;
        }
        let Some(plan) = self.inputs.ordinary_iteration(statement_id) else {
            return false;
        };
        let descriptor = plan.descriptor();
        let source_id = self.id(source);
        let success_field = self.inputs.result_success_iteration_field(plan, source);
        let (place_root, is_temporary) = match plan.source() {
            Some(UnitLoanTarget::Place(_)) if success_field.is_some() => (None, false),
            Some(UnitLoanTarget::Place(place)) if self.is_projected_source(source) => {
                if !self.projected_source(source, self.c(descriptor.source_type()), place) {
                    return false;
                }
                (None, false)
            }
            Some(UnitLoanTarget::Place(place)) if place.is_root() => (Some(place.root()), false),
            Some(UnitLoanTarget::Temporary(_)) => (None, true),
            _ => return false,
        };
        // 判空后的来源只有 Refine 能降级，不存在可退回的旧循环路线。
        let narrowed_source = self
            .inputs
            .typed
            .non_null_use(self.id(self.ungrouped(source)))
            .is_some();
        let needs_local_destructuring = !narrowed_source
            && self.scope_has_potentially_repeating_while()
            && !self.inert_prefix_projection_array(statement, plan)
            && if is_temporary {
                !self.constructs_nullable_elements(source)
                    && !self.scope_requires_refine_without_when()
            } else {
                !self.scope_requires_refine()
            };
        if needs_local_destructuring && self.loop_route == super::LoopRoute::Existing {
            self.loop_route_retry = true;
            return false;
        }
        if self.inputs.typed.sequential_iteration(statement_id) != Some(descriptor)
            || !matches!(descriptor.provider(), IterationProvider::Sequential(_))
            || descriptor.statement() != statement_id
            || descriptor.source() != source_id
            || !matches!(
                plan.source_access(),
                UnitIterationSourceAccess::Owned
                    | UnitIterationSourceAccess::Shared
                    | UnitIterationSourceAccess::Exclusive
                    | UnitIterationSourceAccess::Temporary
            )
        {
            return false;
        }
        let container_ty = self.c(descriptor.source_type());
        let element_ty = self.c(descriptor.element_type());
        if self.unit(element_ty)
            || self.container_element(container_ty) != Some(element_ty)
            || self.expression_type(source) != Some(container_ty)
        {
            return false;
        }
        if needs_local_destructuring {
            self.strip_reassigned_loop_views(span, true);
        }
        if is_temporary {
            if !observed_array_gate!(self, source, "source-expression", self.expression(source)) {
                return false;
            }
        } else if let Some(field) = success_field {
            if self.borrowed_enum_payload(field) != Some(true) {
                return false;
            }
        } else if let Some(root) = place_root {
            let narrowed = self.reference(self.ungrouped(source)) == Some(root)
                && self.narrowed_container(source, container_ty);
            if !narrowed && self.named_container_binding(source, container_ty) != Some(root) {
                return false;
            }
        }
        if !plan.exits().iter().all(|exit| {
            exit.actions().iter().all(|action| {
                matches!(
                    action,
                    Action::Drop(_)
                        | Action::EndBinding { .. }
                        | Action::EndElement(_)
                        | Action::FinishProvider(_)
                        | Action::EndSource(_)
                        | Action::EndCallLoan(_)
                        | Action::EndReceiverLoan(_)
                        | Action::EndCaptureLoan { .. }
                )
            })
        }) {
            return false;
        }
        match descriptor.binding() {
            UnitSequentialIterationBinding::Discard => {}
            UnitSequentialIterationBinding::Name(symbol) => {
                if self.symbol_type(*symbol) != Some(element_ty) || !self.storage_type(element_ty) {
                    return false;
                }
                self.note_nullable(element_ty);
                self.known.insert(*symbol);
                self.for_borrowed.insert(*symbol);
                self.sequential_elements.insert(*symbol);
            }
            UnitSequentialIterationBinding::Destructure(parts) => {
                if !(self.value_class(element_ty) || self.move_value_class(element_ty)) {
                    return false;
                }
                for part in parts {
                    let part_ty = self.c(part.ty());
                    if !self.storage_type(part_ty) {
                        return false;
                    }
                    self.note_nullable(part_ty);
                    if let Some(symbol) = part.symbol() {
                        if self.symbol_type(symbol) != Some(part_ty) {
                            return false;
                        }
                        self.known.insert(symbol);
                        self.for_borrowed.insert(symbol);
                    }
                }
            }
        }
        let ok = if let Some(guarded) = self
            .inputs
            .guarded_captures
            .and_then(|plans| plans.get(&statement_id))
        {
            let [split, _, _] = guarded.evidence.points();
            self.inputs
                .parsed
                .ast()
                .expressions()
                .get(split.expression())
                .ok()
                .and_then(|node| match node.payload() {
                    Expression::If {
                        condition,
                        else_branch: Some(_),
                        ..
                    } => Some(*condition),
                    _ => None,
                })
                .is_some_and(|condition| self.expression(condition))
        } else {
            self.loop_body(body)
        };
        if let UnitSequentialIterationBinding::Name(symbol) = descriptor.binding() {
            self.sequential_elements.remove(symbol);
        }
        // A reachable `?` needs Refine for this provider's own return cleanup.
        // A propagation in a sibling loop or nested callable cannot qualify it.
        let nullable_elements = is_temporary && self.constructs_nullable_elements(source);
        self.has_nullable_element_for |= ok && nullable_elements;
        // 经 Elvis、`if`、`when` 或 `!!` 选出的来源，以及含插值或 lambda 的函数里的
        // 调用结果，只有 Refine 能降级，不需要其他依据。退出登记有副作用，必须先求值。
        self.has_temporary_for_requiring_anchor |=
            observed_array_gate!(self, source, "loop-body", ok)
                && is_temporary
                && !observed_array_gate!(
                    self,
                    source,
                    "transfer-exits",
                    self.record_temporary_iteration_exits(plan)
                        || observed_array_gate!(
                            self,
                            source,
                            "lines-explicit-return-anchor",
                            self.record_lines_explicit_returns(statement, plan)
                        )
                )
                && !nullable_elements
                && !observed_array_gate!(
                    self,
                    source,
                    "joined-source",
                    self.inputs.is_joined_value(self.ungrouped(source))
                        || self.is_refine_only_call_source(source)
                )
                && !observed_array_gate!(
                    self,
                    source,
                    "standalone-anchor",
                    self.literal_array_for(statement, plan, element_ty)
                        || self.standalone_scalar_array_for(statement, plan, element_ty)
                );
        if ok && needs_local_destructuring {
            self.loop_route = super::LoopRoute::Verified;
        }
        self.migrated |= ok;
        ok
    }

    /// 就地构造的可空元素容器要先把元素转换为可空表示，旧循环路线没有这一步。
    fn constructs_nullable_elements(&self, source: ExpressionId) -> bool {
        self.inputs
            .typed
            .container_construction(self.id(self.ungrouped(source)))
            .is_some_and(|construction| {
                matches!(
                    self.kind(self.c(construction.element_type())),
                    Some(UnitTypeKind::Nullable(_))
                )
            })
    }

    pub(super) fn span_has_control_transfer(&self, span: Span) -> bool {
        self.span_has_control_transfer_except(span, None)
    }

    pub(super) fn span_has_control_transfer_except(
        &self,
        span: Span,
        outer_call: Option<ExpressionId>,
    ) -> bool {
        self.span_has_unhandled_control_transfer(span, outer_call, |_| false)
    }

    pub(super) fn span_has_unhandled_control_transfer(
        &self,
        span: Span,
        outer_call: Option<ExpressionId>,
        handles: impl Fn(ExpressionId) -> bool,
    ) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .filter(|(id, candidate)| {
                span.source_id() == candidate.span().source_id()
                    && span.start() <= candidate.span().start()
                    && candidate.span().end() <= span.end()
                    && (matches!(
                        candidate.payload(),
                        Expression::Return { .. }
                            | Expression::Break { .. }
                            | Expression::Continue { .. }
                    ) || self
                        .inputs
                        .typed
                        .call(self.id(*id))
                        .is_some_and(|desc| desc.aborts() && Some(*id) != outer_call))
            })
            .any(|(id, candidate)| {
                !handles(id) && !self.inside_enclosing_lambda(span, candidate.span())
            })
    }

    pub(super) fn span_has_non_abort_jump(&self, span: Span) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .filter(|(_, candidate)| {
                span.source_id() == candidate.span().source_id()
                    && span.start() <= candidate.span().start()
                    && candidate.span().end() <= span.end()
                    && matches!(
                        candidate.payload(),
                        Expression::Return { .. }
                            | Expression::Break { .. }
                            | Expression::Continue { .. }
                    )
            })
            .any(|(_, candidate)| !self.inside_enclosing_lambda(span, candidate.span()))
    }

    pub(super) fn span_has_result_propagation(&self, span: Span) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(id, candidate)| {
                let target = candidate.span();
                span.source_id() == target.source_id()
                    && span.start() <= target.start()
                    && target.end() <= span.end()
                    && self.inputs.typed.result_propagation(self.id(id)).is_some()
                    && !self.inside_enclosing_lambda(span, target)
            })
    }

    fn inside_enclosing_lambda(&self, span: Span, target: Span) -> bool {
        self.inputs
            .parsed
            .ast()
            .expressions()
            .iter()
            .any(|(_, boundary)| {
                let bspan = boundary.span();
                matches!(boundary.payload(), Expression::Lambda { .. })
                    && bspan != target
                    && span.source_id() == bspan.source_id()
                    && span.start() <= bspan.start()
                    && bspan.end() <= span.end()
                    && bspan.start() <= target.start()
                    && target.end() <= bspan.end()
            })
    }
}
