use std::collections::{BTreeMap, BTreeSet};

use lang_frontend::{
    ast::{ExpressionId, TypeRefId},
    ownership_checking::ConstructionRootKind,
    parser::{BinaryOperator, Expression},
    type_checking::{
        Copyability, ExpressionCategory, NominalKind, ParameterMode,
        UnitAggregateProjectionDescriptor, UnitAggregateProjectionKind,
        UnitAggregateProjectionReceiver, UnitConstructionTarget, UnitEnumCaseSignature,
        UnitNominalSignature, UnitTypeId, UnitTypeKind, UnitTypeRefId,
    },
};

use super::Checker;
use crate::ssa::{
    refine::value_equality::ValueEquality, unit_plan::resolve_enum_runtime_payload_types,
};

impl Checker<'_, '_> {
    /// `==`、`!=` 与 `when` 的主体是否按枚举判别值比较；`when` 的候选与主体按同一规则比较。
    pub(super) fn compares_discriminants(&self, node: &Expression) -> bool {
        let (left, right) = match node {
            Expression::Binary {
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                left,
                right,
                ..
            } => (*left, *right),
            Expression::When {
                subject: Some(subject),
                ..
            } => (*subject, *subject),
            _ => return false,
        };
        let (Some(left), Some(right)) = (self.expression_type(left), self.expression_type(right))
        else {
            return false;
        };
        ValueEquality::comparison(self.inputs, left, right)
            .is_some_and(|plan| plan.requires_discriminant())
    }

    /// A concrete Copyable enum whose payloads have supported inline layouts.
    pub(super) fn enum_type(&self, ty: UnitTypeId) -> bool {
        self.copyable_enum_type_seen(ty, &mut BTreeSet::new(), &mut BTreeMap::new())
    }

    fn copyable_enum_type_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
        completed: &mut BTreeMap<UnitTypeId, bool>,
    ) -> bool {
        if let Some(&supported) = completed.get(&ty) {
            return supported;
        }
        let Some((signature, _)) = self
            .enum_signature(ty)
            .filter(|_| self.copyability_of(ty) == Copyability::Copyable)
        else {
            return false;
        };
        let Some(cases) = self.enum_payload_types(ty) else {
            return false;
        };
        // A repeated type would require infinite inline storage.
        if !active.insert(ty) {
            return false;
        }
        let (
            nullable_result_success,
            nullable_result_error,
            result_value_success,
            result_value_error,
        ) = match self.kind(ty) {
            Some(UnitTypeKind::Nominal {
                declaration,
                arguments,
            }) if Some(*declaration) == self.inputs.names.builtin_result_declaration()
                && let [success, error] = arguments.as_slice() =>
            {
                let non_generic_value = |ty| {
                    self.value_signature(ty)
                        .is_some_and(|(_, args)| args.is_empty())
                };
                let nullable_error = matches!(
                    self.kind(*error),
                    Some(UnitTypeKind::Nullable(inner))
                        if self.nullable_scalar_inner(*inner) || self.unit(*inner)
                )
                .then_some(*error);
                let nullable_success = matches!(
                    self.kind(*success),
                    Some(UnitTypeKind::Nullable(inner))
                        if self.nullable_scalar_inner(*inner)
                            || self.unit(*inner)
                            || (non_generic_value(*inner) && self.value_class_seen(*inner, active))
                            || self.copyable_enum_type_seen(*inner, active, completed)
                )
                .then_some(*success);
                let value_success = non_generic_value(*success).then_some(*success);
                let value_error = ((self.nullable_scalar_inner(*success)
                    || self.unit(*success)
                    || value_success.is_some())
                    && non_generic_value(*error))
                .then_some(*error);
                (nullable_success, nullable_error, value_success, value_error)
            }
            _ => (None, None, None, None),
        };
        let supported = cases
            .into_iter()
            .zip(signature.enum_cases())
            .all(|(payloads, case)| {
                payloads.into_iter().all(|payload| {
                    self.unit(payload)
                        || self.nullable_scalar_inner(payload)
                        || self.range_type(payload)
                        || matches!(
                            self.kind(payload),
                            Some(UnitTypeKind::Nullable(inner))
                                if self.nullable_scalar_inner(*inner)
                                    || self.range_type(*inner)
                                    || self.copyable_enum_type_seen(*inner, active, completed)
                                    || self.copyable_enum_value_payload(*inner, active, completed)
                        )
                        || (case.name() == "Ok" && nullable_result_success == Some(payload))
                        || (case.name() == "Err" && nullable_result_error == Some(payload))
                        || (case.name() == "Ok"
                            && result_value_success == Some(payload)
                            && self.value_class_seen(payload, active))
                        || (case.name() == "Err"
                            && result_value_error == Some(payload)
                            && self.value_class_seen(payload, active))
                        || self.copyable_enum_type_seen(payload, active, completed)
                        || self.copyable_enum_value_payload(payload, active, completed)
                })
            });
        active.remove(&ty);
        completed.insert(ty, supported);
        supported
    }

    /// A concrete Copyable value-class payload with Copyable leaf, value-class or enum storage.
    fn copyable_enum_value_payload(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
        completed: &mut BTreeMap<UnitTypeId, bool>,
    ) -> bool {
        let Some((nominal, arguments)) = self.value_signature(ty) else {
            return false;
        };
        if arguments.len() != nominal.type_parameters().len()
            || self.copyability_of(ty) != Copyability::Copyable
            || !active.insert(ty)
        {
            return false;
        }
        let ok = self.value_fields(ty).is_some_and(|fields| {
            fields.into_iter().all(|field| {
                self.unit(field)
                    || self.nullable_scalar_inner(field)
                    || matches!(
                        self.kind(field),
                        Some(UnitTypeKind::Nullable(inner))
                            if self.nullable_scalar_inner(*inner)
                                || self.range_type(*inner)
                                || self.copyable_enum_type_seen(*inner, active, completed)
                                || self.copyable_enum_value_payload(*inner, active, completed)
                    )
                    || self.range_type(field)
                    || self.copyable_enum_type_seen(field, active, completed)
                    || self.copyable_enum_value_payload(field, active, completed)
            })
        });
        active.remove(&ty);
        ok
    }

    /// A concrete MoveOnly `enum class` whose payloads are supported storage types.
    pub(super) fn box_enum_type(&self, ty: UnitTypeId) -> bool {
        self.box_enum_type_seen(ty, &mut BTreeSet::new())
    }

    pub(super) fn box_enum_type_seen(
        &self,
        ty: UnitTypeId,
        active: &mut BTreeSet<UnitTypeId>,
    ) -> bool {
        let Some(cases) = self
            .enum_signature(ty)
            .filter(|_| self.copyability_of(ty) == Copyability::MoveOnly)
            .and_then(|_| self.enum_payload_types(ty))
        else {
            return false;
        };
        if !active.insert(ty) {
            return true;
        }
        let ok = cases.iter().flatten().all(|&payload| {
            self.unit(payload)
                || self.storage_type_seen(payload, active)
                || self.stored_function_payload(ty, payload)
        });
        active.remove(&ty);
        ok
    }

    pub(super) fn enum_signature(
        &self,
        ty: UnitTypeId,
    ) -> Option<(&UnitNominalSignature, Vec<UnitTypeId>)> {
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = self.kind(ty)
        else {
            return None;
        };
        let nominal = self
            .inputs
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?;
        (nominal.kind() == NominalKind::EnumClass
            && arguments.len() == nominal.type_parameters().len())
        .then(|| (nominal, arguments.clone()))
    }

    pub(super) fn enum_payload_types(&self, ty: UnitTypeId) -> Option<Vec<Vec<UnitTypeId>>> {
        let span = self.inputs.span;
        resolve_enum_runtime_payload_types(self.inputs.typed, ty, span).ok()
    }

    /// The case of `root` whose type-test symbol is the case type `case_type`.
    fn case_of_type(
        &self,
        root: UnitTypeId,
        case_type: UnitTypeId,
    ) -> Option<&UnitEnumCaseSignature> {
        let Some(UnitTypeKind::EnumCase { case, root: own }) = self.kind(case_type) else {
            return None;
        };
        let (nominal, _) = (self.c(*own) == root)
            .then(|| self.enum_signature(root))
            .flatten()?;
        nominal
            .enum_cases()
            .iter()
            .find(|candidate| candidate.type_symbol() == *case)
    }

    /// `this` of a method whose receiver is in the subset and used by value or copy.
    pub(super) fn this_expression(&mut self, expression: ExpressionId) -> bool {
        let Some(receiver) = self.inputs.receiver else {
            // SPEC-0974：可信扩展没有 nominal receiver，`this` 是合成的 Borrow 形参，
            // 与具名 Borrow 形参同样只在 Copyable 时按值读取。
            return self.name(expression);
        };
        let ok = self
            .expression_type(expression)
            .map(|ty| ValueEquality::storage(self.inputs, ty))
            == Some(receiver.ty)
            && self.storage_type(receiver.ty)
            && (receiver.mode == lang_frontend::type_checking::ParameterMode::Value
                || self.copyability_of(receiver.ty) == Copyability::Copyable);
        if ok {
            self.migrated = true;
        }
        ok
    }

    /// `E.C(...)` / `C`: fields delivered in source order, no root obligation (Copyable)
    /// or `Inline` root obligation (MoveOnly boxed enum).
    pub(super) fn enum_construction(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        let Some(descriptor) = typed
            .construction(id)
            .filter(|descriptor| descriptor.expression() == id)
            .cloned()
        else {
            return false;
        };
        let result = self.c(descriptor.result_type());
        let UnitConstructionTarget::EnumCase(target) = descriptor.target() else {
            return false;
        };
        let Some((nominal, type_arguments)) = self.enum_signature(result) else {
            return false;
        };
        let Some((index, case)) = nominal
            .enum_cases()
            .iter()
            .enumerate()
            .find(|(_, case)| case.value_symbol() == target)
        else {
            return false;
        };
        let payload_symbols: Vec<_> = case.payloads().iter().map(|field| field.symbol()).collect();
        let is_box_enum = self.box_enum_type(result);
        self.migrated = true;
        let Some(payloads) = self
            .enum_payload_types(result)
            .and_then(|cases| cases.get(index).cloned())
        else {
            return false;
        };
        let mut plans = self
            .inputs
            .owned
            .construction_plans()
            .iter()
            .filter(|plan| plan.construction() == id);
        let (Some(plan), None) = (plans.next(), plans.next()) else {
            return false;
        };
        let instance_arguments: Vec<_> = descriptor
            .instance()
            .type_arguments()
            .iter()
            .map(|ty| self.c(*ty))
            .collect();
        let inline_root = plan.root_obligation().is_some_and(|root| {
            root.construction() == id
                && self.c(root.result_type()) == result
                && root.kind() == ConstructionRootKind::Inline
        });
        let root_ok = if self.enum_type(result) {
            // 泛型体按 MoveOnly 的 `T` 规划根义务；代入后整体可复制时它是空操作。
            plan.root_obligation().is_none()
                || inline_root
                    && self.inputs.concrete(descriptor.result_type())
                        != Some(descriptor.result_type())
        } else {
            is_box_enum && inline_root
        };
        let identity = root_ok
            && self.expression_type(expression) == Some(result)
            && instance_arguments == type_arguments
            && descriptor.arguments().len() == payloads.len()
            && plan.target() == descriptor.target()
            && plan.terminating_operand().is_none()
            && plan.deliveries().len() == payloads.len();
        if !identity {
            return false;
        }
        let mut arguments = descriptor.arguments().iter().collect::<Vec<_>>();
        arguments.sort_by_key(|argument| argument.evaluation_index());
        arguments
            .into_iter()
            .zip(plan.deliveries().to_vec())
            .enumerate()
            .all(|(index, (argument, delivery))| {
                let value = argument.argument();
                let parameter = self.c(argument.parameter_type());
                argument.evaluation_index() == index
                    && value.source_unit() == self.inputs.source_unit
                    && payloads.get(argument.parameter_index()) == Some(&parameter)
                    && payload_symbols.get(argument.parameter_index()).copied()
                        == argument.parameter_symbol()
                    && delivery.construction() == id
                    && delivery.argument() == value
                    && delivery.parameter_index() == argument.parameter_index()
                    && delivery.evaluation_index() == index
                    && if self.stored_function_payload(result, parameter) {
                        self.stored_function_argument(value.expression(), parameter)
                    } else {
                        self.adaptable(value.expression(), parameter)
                            && self.delivered(value.expression())
                    }
            })
    }

    /// A payloadless case value compared with an enum subject: identity only, never built.
    pub(super) fn case_value_condition(
        &self,
        expression: ExpressionId,
        subject: UnitTypeId,
    ) -> bool {
        self.inputs
            .payloadless_case(self.id(self.ungrouped(expression)), subject)
            && self.expression_type(expression) == Some(subject)
    }

    /// 枚举主体的普通条件：无载荷 case 只比较判别值；其他候选求值后按 `subject == candidate`
    /// 比较，候选可以是可空的同一枚举。
    pub(super) fn enum_candidate(&mut self, candidate: ExpressionId, inner: UnitTypeId) -> bool {
        self.case_value_condition(candidate, inner)
            || self.compared_candidate(candidate, inner)
                && ValueEquality::nominal(self.inputs, inner, inner).is_some()
    }

    /// MoveOnly 枚举主体按借用比较整个值，两侧都不移动。候选不得再提到主体：求值它时主体
    /// 只被 `when` 借用。`inout` 主体进入时只读出判别值，没有可比较的借用。
    pub(super) fn owner_candidate(
        &mut self,
        subject: ExpressionId,
        candidate: ExpressionId,
        root: UnitTypeId,
    ) -> bool {
        let symbol = self.reference(self.ungrouped(subject));
        let Ok(node) = self.inputs.parsed.ast().expressions().get(candidate) else {
            return false;
        };
        let span = node.span();
        let mentions_subject = symbol.is_some_and(|symbol| {
            self.inputs
                .references
                .range((span.start(), span.start())..=(span.end(), span.end()))
                .any(|(_, reference)| *reference == symbol)
        });
        !mentions_subject
            && symbol.is_none_or(|symbol| self.parameter_mode(symbol) != Some(ParameterMode::Inout))
            && self
                .expression_type(candidate)
                .is_some_and(|ty| ValueEquality::storage(self.inputs, ty) == root)
            && ValueEquality::comparison(self.inputs, root, root).is_some()
            && self.nominal_equality_operand(candidate, candidate, true)
    }

    /// 可复制主体的候选与主体的非空类型相同，或是它的可空形式。
    pub(super) fn compared_candidate(
        &mut self,
        candidate: ExpressionId,
        inner: UnitTypeId,
    ) -> bool {
        self.expression_type(candidate).is_some_and(|ty| {
            ValueEquality::storage(self.inputs, ty) == inner
                || self.inputs.copyable_nullable_inner(ty) == Some(inner)
        }) && self.expression(candidate)
    }

    /// `is C` / `!is C` against a case of the subject's own enum root.
    pub(super) fn type_test_target(&self, type_ref: TypeRefId, subject: UnitTypeId) -> bool {
        self.inputs
            .typed
            .type_ref_type(UnitTypeRefId::new(self.inputs.source_unit, type_ref))
            .is_some_and(|target| self.case_of_type(subject, target).is_some())
    }

    /// Let the ordinary expression checker validate the producer. The consumer
    /// reads the tag before applying the planned temporary cleanup.
    pub(super) fn temporary_enum_operand(&mut self, operand: ExpressionId) -> bool {
        self.inputs.typed.expression_category(self.id(operand))
            == Some(ExpressionCategory::Temporary)
            && self.expression(operand)
    }

    /// `operand is C` reads the tag of a stable place or temporary enum.
    pub(super) fn type_test_expression(
        &mut self,
        operand: ExpressionId,
        type_ref: TypeRefId,
    ) -> bool {
        self.migrated = true;
        if let Some(field) = self.inputs.tested_case_operand(operand) {
            return field
                .root
                .is_some_and(|root| self.type_test_target(type_ref, root))
                && self.tested_field_read(operand, field.ty);
        }
        let Some(operand_type) = self.expression_type(operand) else {
            return false;
        };
        if let Some(inner) = self.kind(operand_type).and_then(|kind| match kind {
            UnitTypeKind::Nullable(inner) => Some(self.c(*inner)),
            _ => None,
        }) && (self.enum_type(inner) || self.box_enum_type(inner))
            && self.type_test_target(type_ref, inner)
        {
            let root = self.ungrouped(operand);
            let known_name = self
                .inputs
                .parsed
                .ast()
                .expressions()
                .get(root)
                .is_ok_and(|node| matches!(node.payload(), Expression::Name))
                && self.reference(root).is_some_and(|symbol| {
                    self.known.contains(&symbol) && self.symbol_type(symbol) == Some(operand_type)
                });
            return known_name || self.enum_operand(operand);
        }
        (self.enum_type(operand_type) || self.box_enum_type(operand_type))
            && self.type_test_target(type_ref, operand_type)
            && (self
                .borrowed_enum_subject_active(operand, operand_type)
                .is_some()
                || self.enum_operand(operand))
    }

    pub(in crate::ssa::refine::subset) fn borrowed_enum_subject_active(
        &self,
        subject: ExpressionId,
        root: UnitTypeId,
    ) -> Option<lang_frontend::name_resolution::UnitSymbolId> {
        let symbol = self.inputs.borrowed_enum_subject(subject, root)?;
        if self
            .inputs
            .lent_enum_this(root)
            .is_some_and(|(_, receiver)| receiver == symbol)
        {
            return Some(symbol);
        }
        if !self.known.contains(&symbol) {
            return None;
        }
        if self.symbol_type(symbol) == Some(root) || self.view_symbols.contains(&symbol) {
            Some(symbol)
        } else {
            None
        }
    }
    fn enum_operand(&mut self, expression: ExpressionId) -> bool {
        let Ok(node) = self.inputs.parsed.ast().expressions().get(expression) else {
            return false;
        };
        match node.payload() {
            Expression::This => self.this_expression(expression),
            Expression::Name => self.expression(expression),
            Expression::Group { expression: inner } => self.enum_operand(*inner),
            // Copyable 枚举字段按值复制后判定。
            Expression::Member { .. } if self.inputs.is_field_projection(expression) => {
                self.expression(expression)
            }
            _ => self.temporary_enum_operand(expression),
        }
    }

    /// A scalar payload read from a receiver the flow facts narrowed to one case:
    /// `x.f` on a narrowed name or `this`, or bare `f` (implicit `this`).
    pub(super) fn enum_projection(&mut self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        let Some(projection) = typed.aggregate_projection(id) else {
            return false;
        };
        let field_ty = self.c(projection.ty());
        // SPEC-0935：MoveOnly payload 只能从 owned subject 整体取出（前端已把 subject 记为已移动）。
        let take = self.copyability_of(field_ty) == Copyability::MoveOnly;
        if projection.kind() != UnitAggregateProjectionKind::Field
            || self.expression_type_of(id) != Some(field_ty)
            || !(self.unit(field_ty)
                || self.storage_type(field_ty)
                || self.stored_function_read(expression).is_some())
            || !(take || self.copyability_of(field_ty) == Copyability::Copyable)
        {
            return false;
        }
        if let Some(field) = self.inputs.borrowed_case_field(id) {
            if !take {
                self.migrated = true;
                return true;
            }
            let owned_nullable = self.known.contains(&field.case.symbol)
                && self.box_enum_type(field.case.root)
                && matches!(
                    self.parameter_mode(field.case.symbol),
                    None | Some(ParameterMode::Value)
                )
                && self.symbol_type(field.case.symbol).is_some_and(|declared| {
                    matches!(
                        self.kind(declared),
                        Some(UnitTypeKind::Nullable(inner)) if self.c(*inner) == field.case.root
                    )
                });
            self.migrated |= owned_nullable;
            return owned_nullable;
        }
        let root = match projection.receiver() {
            UnitAggregateProjectionReceiver::This(owner) => {
                let Some(receiver) = self.inputs.receiver else {
                    return false;
                };
                if take || receiver.owner != owner || !self.enum_type(receiver.ty) {
                    return false;
                }
                receiver.ty
            }
            UnitAggregateProjectionReceiver::Expression(receiver) => {
                if receiver.source_unit() != self.inputs.source_unit {
                    return false;
                }
                let Some(UnitTypeKind::EnumCase { root, .. }) = self
                    .inputs
                    .typed
                    .expression_type(receiver)
                    .and_then(|ty| self.kind(ty))
                else {
                    return false;
                };
                let root = self.c(*root);
                if !(self.enum_type(root) || self.box_enum_type(root))
                    || !self.plain(receiver.expression())
                {
                    return false;
                }
                let Ok(node) = self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(receiver.expression())
                else {
                    return false;
                };
                let place = match node.payload() {
                    Expression::This => {
                        !take
                            && self
                                .inputs
                                .receiver
                                .is_some_and(|this| this.ty == root && self.enum_type(root))
                    }
                    Expression::Group { .. } => {
                        !take
                            && self.enum_type(root)
                            && self.inputs.grouped_copy_enum_name(projection).is_some_and(
                                |(chain, symbol)| {
                                    let narrowed_copy_enum =
                                        self.symbol_type(symbol).is_some_and(|declared| {
                                            matches!(
                                                self.kind(declared),
                                                Some(UnitTypeKind::Nullable(inner))
                                                    if self.c(*inner) == root
                                            )
                                        });
                                    self.known.contains(&symbol)
                                        && (self.symbol_type(symbol) == Some(root)
                                            || narrowed_copy_enum)
                                        && chain
                                            .into_iter()
                                            .all(|expression| self.plain(expression))
                                },
                            )
                    }
                    Expression::Name => {
                        self.reference(receiver.expression()).is_some_and(|symbol| {
                            let narrowed_copy_enum = !take
                                && self.enum_type(root)
                                && self.symbol_type(symbol).is_some_and(|declared| {
                                    matches!(
                                        self.kind(declared),
                                        Some(UnitTypeKind::Nullable(inner))
                                            if self.c(*inner) == root
                                    )
                                });
                            self.known.contains(&symbol)
                                && (self.symbol_type(symbol) == Some(root) || narrowed_copy_enum)
                                && (!take
                                    || (self.box_enum_type(root)
                                        && matches!(
                                            self.parameter_mode(symbol),
                                            None | Some(ParameterMode::Value)
                                        )))
                        })
                    }
                    _ => false,
                };
                if !place {
                    return false;
                }
                root
            }
        };
        self.migrated = true;
        self.payload_case(root, projection.field()).is_some()
    }

    /// A size operation's shared loan reads the existing field of its narrowed
    /// variant, not an independently owned temporary container.
    pub(super) fn shared_container_size_field(
        &mut self,
        receiver: ExpressionId,
        container_type: UnitTypeId,
    ) -> bool {
        let root = self.id(self.ungrouped(receiver));
        // 借用 subject 的载荷沿匹配分支已证明的 case 读取，不要求拥有 subject。
        if self.inputs.borrowed_case_field(root).is_none()
            && let Some(ok) = self
                .inputs
                .typed
                .aggregate_projection(root)
                .and_then(|projection| self.borrowed_enum_payload(projection))
        {
            return ok;
        }
        self.shared_field_read_type(receiver, None) == Some(container_type)
    }

    /// A named boxed-enum owner narrowed to the case declaring this borrowed payload.
    pub(super) fn borrowed_enum_payload(
        &self,
        projection: UnitAggregateProjectionDescriptor,
    ) -> Option<bool> {
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        let typed = self.inputs.typed;
        let UnitTypeKind::EnumCase { root, case } = typed
            .expression_type(receiver)
            .and_then(|ty| self.kind(ty))?
        else {
            return None;
        };
        let root = self.c(*root);
        let expression = self.ungrouped(receiver.expression());
        Some(
            receiver.source_unit() == self.inputs.source_unit
                && self.plain(receiver.expression())
                && self.plain(expression)
                && self
                    .inputs
                    .parsed
                    .ast()
                    .expressions()
                    .get(expression)
                    .is_ok_and(|node| matches!(node.payload(), Expression::Name))
                && self.box_enum_type(root)
                && self.enum_signature(root).is_some_and(|(nominal, _)| {
                    nominal.enum_cases().iter().any(|variant| {
                        variant.type_symbol() == *case
                            && variant
                                .payloads()
                                .iter()
                                .any(|field| field.symbol() == projection.field())
                    })
                })
                && self.reference(expression).is_some_and(|symbol| {
                    self.known.contains(&symbol)
                        && matches!(
                            self.parameter_mode(symbol),
                            None | Some(ParameterMode::Value)
                        )
                        && self.symbol_type(symbol) == Some(root)
                }),
        )
    }

    /// The unique case of `root` declaring payload `field`, with the field's index.
    pub(super) fn payload_case(
        &self,
        root: UnitTypeId,
        field: lang_frontend::name_resolution::UnitSymbolId,
    ) -> Option<(usize, usize)> {
        let (nominal, _) = self.enum_signature(root)?;
        let mut found = nominal
            .enum_cases()
            .iter()
            .enumerate()
            .filter_map(|(case, signature)| {
                signature
                    .payloads()
                    .iter()
                    .position(|payload| payload.symbol() == field)
                    .map(|index| (case, index))
            });
        match (found.next(), found.next()) {
            (Some(found), None) => Some(found),
            _ => None,
        }
    }
}

pub(in crate::ssa::refine::subset) mod receiver;
mod tested_field;
