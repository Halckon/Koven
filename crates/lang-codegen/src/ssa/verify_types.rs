//! Named SSA type graph validation.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    model::{CallableSignature, ClosureCaptureMode, Module, Ownership, SsaTypeId, SsaTypeKind},
    verify::{VerifyError, VerifyErrorKind, VerifyLocation},
};

mod range_initializer;

pub(super) fn verify_types(module: &Module, errors: &mut Vec<VerifyError>) {
    let mut named_types = BTreeMap::new();
    let scoped_ranges = range_initializer::verified_slots(module);
    for (index, kind) in module.types.iter().enumerate() {
        let id = SsaTypeId {
            module: module.id,
            index,
        };
        if let SsaTypeKind::Integer { bits, .. } = kind
            && !lang_codegen_kernel::ssa_verify_type_rules::is_valid_integer_bits(*bits)
        {
            push_type_error(
                errors,
                id,
                "integer type width must be between 1 and 128 bits",
            );
        }
        if matches!(kind, SsaTypeKind::ScopedOwningCallable)
            && module.scoped_owning_callable_type() != Some(id)
        {
            push_type_error(
                errors,
                id,
                "scoped carrier is not the canonical interned type",
            );
        }
        if module.type_kind(id) != Some(kind) {
            errors.push(VerifyError {
                kind: VerifyErrorKind::UnknownType(id),
                location: VerifyLocation::Module(module.id),
                origin: None,
            });
        }
        verify_named_identity(module, id, kind, &mut named_types, errors);
        verify_type_definition(module, id, kind, &scoped_ranges, errors);
    }
    verify_inline_type_cycles(module, errors);
    verify_container_type_cycles(module, errors);
    for (&range, &endpoint) in &module.integer_ranges {
        if !module.valid_integer_range_type(range, endpoint) {
            push_type_error(
                errors,
                range,
                "integer Range requires matching signed Int/Long endpoints and Boolean emptiness",
            );
        }
    }
    for (&result, &value) in &module.map_results {
        if !module.valid_map_result_type(result, value) {
            push_type_error(
                errors,
                result,
                "Map result requires Boolean presence and matching payload ownership",
            );
        }
    }
    let mut nullable_map_inners = BTreeSet::new();
    for (&nullable, &inner) in &module.nullable_maps {
        let valid_local = module.valid_nullable_map_type(nullable, inner);
        let overlaps_result = module.map_results.contains_key(&nullable);
        let unique_inner = valid_local && !overlaps_result && nullable_map_inners.insert(inner);
        if !lang_codegen_kernel::map_container_admission::is_valid_nullable_map_entry(
            valid_local,
            overlaps_result,
            unique_inner,
        ) {
            push_type_error(
                errors,
                nullable,
                "nullable Map requires unique local MoveOnly Map storage, disjoint from Map results",
            );
        }
    }
}

fn verify_named_identity(
    module: &Module,
    id: SsaTypeId,
    kind: &SsaTypeKind,
    named_types: &mut BTreeMap<String, SsaTypeId>,
    errors: &mut Vec<VerifyError>,
) {
    let name = match kind {
        SsaTypeKind::Aggregate { name, .. }
        | SsaTypeKind::TaggedUnion { name, .. }
        | SsaTypeKind::HeapOwner { name, .. }
        | SsaTypeKind::SharedOwner { name, .. }
        | SsaTypeKind::ConcreteClosure { name, .. } => name,
        _ => return,
    };
    let report = lang_codegen_kernel::named_type_identity::check_named_identity(
        name.len(),
        named_types.insert(name.clone(), id).is_some(),
        module.named_type_ids.get(name) == Some(&id),
    );
    if report.empty_name {
        push_type_error(errors, id, "named type name must not be empty");
    }
    if report.duplicate_name {
        push_type_error(errors, id, "named type name must be unique in its module");
    }
    if report.index_mismatch {
        push_type_error(
            errors,
            id,
            "named type identity must match the module name index",
        );
    }
}

/// SPEC-0891：逐节点由 F6 内核分类；结构组合节点再检查其成员。
fn is_supported_map_key(module: &Module, key: SsaTypeId) -> bool {
    use lang_codegen_kernel::ssa_verify_type_rules::{
        MapKeyKind, is_supported_map_key_kind, map_key_requires_member_check,
    };
    let mut members = vec![key];
    let mut seen = BTreeSet::new();
    while let Some(ty) = members.pop() {
        if !seen.insert(ty) {
            continue;
        }
        let kind = match module.type_kind(ty) {
            _ if module.nullable_map_key_payload(ty).is_some() => MapKeyKind::Nullable,
            Some(SsaTypeKind::Unit) => MapKeyKind::Unit,
            Some(SsaTypeKind::StringOwner) => MapKeyKind::StringOwner,
            Some(SsaTypeKind::Boolean) => MapKeyKind::Boolean,
            Some(SsaTypeKind::Char) => MapKeyKind::Char,
            Some(SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            }) => MapKeyKind::SignedInt32,
            Some(SsaTypeKind::Integer {
                bits: 8 | 16 | 32 | 64,
                ..
            }) => MapKeyKind::OtherMachineInteger,
            Some(SsaTypeKind::Aggregate { .. }) if !module.map_results.contains_key(&ty) => {
                MapKeyKind::StructuralComposite
            }
            Some(SsaTypeKind::TaggedUnion { .. }) => MapKeyKind::StructuralComposite,
            _ => MapKeyKind::Other,
        };
        if !is_supported_map_key_kind(kind) {
            return false;
        }
        if map_key_requires_member_check(kind) {
            if let Some((inner, _)) = module.nullable_map_key_payload(ty) {
                members.push(inner);
                continue;
            }
            match module.type_kind(ty) {
                Some(SsaTypeKind::Aggregate { fields, .. }) => members.extend(fields),
                Some(SsaTypeKind::TaggedUnion { variants, .. }) => members.extend(variants),
                _ => return false,
            }
        }
    }
    true
}

fn verify_type_definition(
    module: &Module,
    id: SsaTypeId,
    kind: &SsaTypeKind,
    scoped_ranges: &BTreeSet<SsaTypeId>,
    errors: &mut Vec<VerifyError>,
) {
    let is_view = |ty| matches!(module.type_kind(ty), Some(SsaTypeKind::CallableView { .. }));
    let disallowed_view_slot =
        |slot| !lang_codegen_kernel::callable_view_admission::is_callable_view_slot_allowed(slot);
    let embeds_view = match kind {
        SsaTypeKind::Aggregate { fields, .. } => {
            disallowed_view_slot(lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::AggregateField)
                && fields.iter().copied().any(is_view)
        }
        SsaTypeKind::TaggedUnion { variants, .. } => {
            disallowed_view_slot(lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::TaggedUnionVariant)
                && variants.iter().copied().any(is_view)
        }
        SsaTypeKind::SequentialContainer { element, .. } => {
            disallowed_view_slot(lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::SequentialElement)
                && is_view(*element)
        }
        SsaTypeKind::MapContainer { key, value, .. } => {
            disallowed_view_slot(lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::MapKeyOrValue)
                && (is_view(*key) || is_view(*value))
        }
        SsaTypeKind::NullableHandle { inner } | SsaTypeKind::InlineNullable { inner, .. } => {
            disallowed_view_slot(lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::NullableInner)
                && is_view(*inner)
        }
        SsaTypeKind::HeapOwner {
            payload: Some(target),
            ..
        } => {
            disallowed_view_slot(lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::HeapOwnerPayload)
                && is_view(*target)
        }
        SsaTypeKind::SharedOwner {
            payload: Some(target),
            ..
        } => {
            disallowed_view_slot(lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::SharedOwnerPayload)
                && is_view(*target)
        }
        // A borrowed closure may share-capture a view (its environment holds a reference to the
        // descriptor); only owned captures would store the view itself.
        SsaTypeKind::ConcreteClosure { captures, .. } => captures.iter().any(|capture| {
            let slot = match capture.mode {
                ClosureCaptureMode::Owned => lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::OwnedClosureCapture,
                ClosureCaptureMode::Shared => lang_codegen_kernel::callable_view_admission::CallableViewSlotKind::SharedClosureCapture,
            };
            disallowed_view_slot(slot) && is_view(capture.ty)
        }),
        _ => false,
    };
    if embeds_view {
        push_type_error(
            errors,
            id,
            "a callable view cannot be stored in a field, payload, container or capture",
        );
    }
    let is_range = |ty| matches!(module.type_kind(ty), Some(SsaTypeKind::RangeView { .. }));
    let forbidden_range_slot =
        lang_codegen_kernel::range_view_admission::is_range_view_slot_forbidden;
    let embeds_range =
        match kind {
            SsaTypeKind::Aggregate { fields, .. } => {
                forbidden_range_slot(
                    lang_codegen_kernel::range_view_admission::RangeViewSlotKind::AggregateField,
                ) && fields.iter().copied().any(is_range)
            }
            SsaTypeKind::SequentialContainer { element, .. } => {
                forbidden_range_slot(
                    lang_codegen_kernel::range_view_admission::RangeViewSlotKind::SequentialElement,
                ) && is_range(*element)
            }
            SsaTypeKind::MapContainer { key, value, .. } => {
                forbidden_range_slot(
                    lang_codegen_kernel::range_view_admission::RangeViewSlotKind::MapKeyOrValue,
                ) && (is_range(*key) || is_range(*value))
            }
            SsaTypeKind::SharedReference { target } => forbidden_range_slot(
                lang_codegen_kernel::range_view_admission::RangeViewSlotKind::SharedReferenceTarget,
            ) && is_range(*target),
            SsaTypeKind::SharedOwner {
                payload: Some(target),
                ..
            } => forbidden_range_slot(
                lang_codegen_kernel::range_view_admission::RangeViewSlotKind::SharedOwnerPayload,
            ) && is_range(*target),
            SsaTypeKind::ConcreteClosure { captures, .. } => {
                forbidden_range_slot(
                    lang_codegen_kernel::range_view_admission::RangeViewSlotKind::ClosureCapture,
                ) && captures.iter().any(|capture| is_range(capture.ty))
            }
            _ => false,
        };
    // A checked initializer reborrows the caller's descriptor for one synchronous List
    // generation. No other shared reference or capture may contain range metadata.
    if embeds_range && !scoped_ranges.contains(&id) {
        push_type_error(
            errors,
            id,
            "range metadata cannot be stored in an owning field, container or capture",
        );
    }
    match kind {
        SsaTypeKind::ScopedOwningCallable | SsaTypeKind::NetHandle => {}
        SsaTypeKind::Thread { result: payload }
        | SsaTypeKind::ChannelEndpoint {
            element: payload, ..
        } => {
            // SPEC-0918/0919：结果槽与队列元素类型必须是本模块已定义的类型，且不是借用视图。
            let result = payload;
            if result.module() != module.id
                || module.type_kind(*result).is_none()
                || !module.type_is_defined(*result)
                || matches!(
                    module.type_kind(*result),
                    Some(
                        SsaTypeKind::RangeView { .. }
                            | SsaTypeKind::SharedReference { .. }
                            | SsaTypeKind::CallableView { .. }
                    )
                )
            {
                push_type_error(
                    errors,
                    id,
                    "thread result or channel element must be a defined local value type",
                );
            }
        }
        SsaTypeKind::Aggregate {
            fields, ownership, ..
        } => {
            let declared = match ownership {
                Ownership::Copyable => {
                    lang_codegen_kernel::ssa_aggregate_union_gate::CompositeOwnership::Copyable
                }
                Ownership::MoveOnly => {
                    lang_codegen_kernel::ssa_aggregate_union_gate::CompositeOwnership::MoveOnly
                }
            };
            let any_move_only = fields
                .iter()
                .any(|field| module.type_ownership(*field) == Some(Ownership::MoveOnly));
            if !lang_codegen_kernel::ssa_aggregate_union_gate::is_valid_aggregate_ownership(
                declared,
                any_move_only,
            ) {
                push_type_error(
                    errors,
                    id,
                    "aggregate ownership must be derived from all fields",
                );
            }
            for field in fields {
                if field.module() != module.id || module.type_kind(*field).is_none() {
                    push_type_error(errors, id, "field type must exist in the same module");
                }
            }
        }
        SsaTypeKind::TaggedUnion {
            variants,
            ownership,
            ..
        } => {
            let declared = match ownership {
                Ownership::Copyable => {
                    lang_codegen_kernel::ssa_aggregate_union_gate::CompositeOwnership::Copyable
                }
                Ownership::MoveOnly => {
                    lang_codegen_kernel::ssa_aggregate_union_gate::CompositeOwnership::MoveOnly
                }
            };
            let any_move_only = variants
                .iter()
                .any(|variant| module.type_ownership(*variant) == Some(Ownership::MoveOnly));
            if !lang_codegen_kernel::ssa_aggregate_union_gate::is_valid_tagged_union_header(
                variants.len(),
                declared,
                any_move_only,
            ) {
                push_type_error(
                    errors,
                    id,
                    "tagged union must have variants and derive ownership from payloads",
                );
            }
            for variant in variants {
                if variant.module() != module.id
                    || !matches!(
                        module.type_kind(*variant),
                        Some(SsaTypeKind::Aggregate { .. })
                    )
                {
                    push_type_error(errors, id, "tagged union payloads must be local aggregates");
                }
            }
        }
        SsaTypeKind::HeapOwner {
            payload: Some(payload),
            ..
        } => {
            if payload.module() != module.id
                || !matches!(
                    module.type_kind(*payload),
                    Some(SsaTypeKind::Aggregate { .. } | SsaTypeKind::TaggedUnion { .. })
                )
            {
                push_type_error(
                    errors,
                    id,
                    "heap owner payload must be a local aggregate or tagged union type",
                );
            }
        }
        SsaTypeKind::HeapOwner { payload: None, .. } => {
            push_type_error(errors, id, "heap owner declaration must be defined");
        }
        SsaTypeKind::SharedOwner {
            payload: Some(payload),
            ..
        } => {
            if payload.module() != module.id
                || module.type_kind(*payload).is_none()
                || !module.type_is_defined(*payload)
            {
                push_type_error(
                    errors,
                    id,
                    "shared owner payload must be a defined local type",
                );
            }
        }
        SsaTypeKind::SharedOwner { payload: None, .. } => {
            push_type_error(errors, id, "shared owner declaration must be defined");
        }
        SsaTypeKind::NullableHandle { inner } => {
            let inner_kind = match module.type_kind(*inner) {
                Some(SsaTypeKind::HeapOwner { .. }) => {
                    lang_codegen_kernel::map_container_admission::NullableHandleInnerKind::HeapOwner
                }
                Some(SsaTypeKind::SharedOwner { .. }) => {
                    lang_codegen_kernel::map_container_admission::NullableHandleInnerKind::SharedOwner
                }
                _ => lang_codegen_kernel::map_container_admission::NullableHandleInnerKind::Other,
            };
            if !lang_codegen_kernel::map_container_admission::is_valid_nullable_handle_inner(
                inner.module() == module.id,
                module.type_is_defined(*inner),
                inner_kind,
            ) {
                push_type_error(
                    errors,
                    id,
                    "nullable handle inner type must be a defined local pointer-like owner",
                );
            }
        }
        SsaTypeKind::InlineNullable { inner, niche } => {
            if inner.module() != module.id
                || super::types::inline_nullable_niche(module, *inner) != Some(*niche)
            {
                push_type_error(
                    errors,
                    id,
                    "inline nullable inner type must be a defined local inline type with matching niche",
                );
            }
        }
        SsaTypeKind::RangeView { source } => {
            let is_local_list = matches!(
                module.type_kind(*source),
                Some(SsaTypeKind::SequentialContainer {
                    kind: super::model::SequentialContainerKind::List,
                    ..
                })
            );
            if !lang_codegen_kernel::range_view_admission::is_valid_range_source(is_local_list) {
                push_type_error(errors, id, "range source must be a defined local List");
            }
        }
        SsaTypeKind::SequentialContainer { element, .. } => {
            if element.module() != module.id
                || module.type_kind(*element).is_none()
                || !module.type_is_defined(*element)
            {
                push_type_error(
                    errors,
                    id,
                    "sequential container element type must be defined in the same module",
                );
            }
        }
        SsaTypeKind::MapContainer { key, value, .. } => {
            if key.module() != module.id
                || module.type_kind(*key).is_none()
                || !module.type_is_defined(*key)
            {
                push_type_error(
                    errors,
                    id,
                    "map container key type must be defined in the same module",
                );
            }
            if !is_supported_map_key(module, *key) {
                push_type_error(
                    errors,
                    id,
                    "map key must have a supported Hashable representation",
                );
            }
            if value.module() != module.id
                || module.type_kind(*value).is_none()
                || !module.type_is_defined(*value)
            {
                push_type_error(
                    errors,
                    id,
                    "map container value type must be defined in the same module",
                );
            }
            let value_kind = match module.type_kind(*value) {
                Some(SsaTypeKind::SharedReference { .. }) => {
                    lang_codegen_kernel::map_container_admission::MapValueKind::SharedReference
                }
                _ => lang_codegen_kernel::map_container_admission::MapValueKind::StorableOwner,
            };
            if !lang_codegen_kernel::map_container_admission::is_valid_map_value_kind(value_kind) {
                push_type_error(errors, id, "map value must own storable data");
            }
        }
        SsaTypeKind::SharedReference { target } => {
            if target.module() != module.id
                || module.type_kind(*target).is_none()
                || !module.type_is_defined(*target)
            {
                push_type_error(
                    errors,
                    id,
                    "shared reference target must be defined in the same module",
                );
            }
        }
        SsaTypeKind::FunctionPointer { signature } | SsaTypeKind::CallableView { signature } => {
            verify_callable_signature(module, id, signature, errors);
        }
        SsaTypeKind::ConcreteClosure {
            signature,
            environment,
            captures,
            ..
        } => {
            verify_callable_signature(module, id, signature, errors);
            let env_fields = module.aggregate_fields(*environment);
            let header = lang_codegen_kernel::closure_capture_slots::check_closure_capture_header(
                captures.len(),
                env_fields.map(|fields| fields.len()),
            );
            if header.empty_captures {
                push_type_error(
                    errors,
                    id,
                    "concrete closure must have at least one capture",
                );
            }
            match header.env_status {
                lang_codegen_kernel::closure_capture_slots::ClosureEnvStatus::MissingEnvironment => {
                    push_type_error(errors, id, "closure environment must be a local aggregate");
                }
                lang_codegen_kernel::closure_capture_slots::ClosureEnvStatus::SlotCountMismatch => {
                    push_type_error(errors, id, "closure environment must match capture slots");
                }
                lang_codegen_kernel::closure_capture_slots::ClosureEnvStatus::Valid => {
                    let fields = env_fields.expect("valid header guarantees local aggregate");
                    for (field, capture) in fields.iter().zip(captures) {
                        let expected = match capture.mode {
                            ClosureCaptureMode::Owned => Some(capture.ty),
                            ClosureCaptureMode::Shared => {
                                module.types.iter().enumerate().find_map(|(index, kind)| {
                                    (*kind == SsaTypeKind::SharedReference { target: capture.ty })
                                        .then_some(SsaTypeId {
                                            module: module.id,
                                            index,
                                        })
                                })
                            }
                        };
                        if !lang_codegen_kernel::closure_capture_slots::is_closure_slot_aligned(
                            expected == Some(*field),
                        ) {
                            push_type_error(
                                errors,
                                id,
                                "closure environment must match capture slots",
                            );
                            break;
                        }
                    }
                }
            }
        }
        SsaTypeKind::Unit
        | SsaTypeKind::Uninhabited
        | SsaTypeKind::Boolean
        | SsaTypeKind::Char
        | SsaTypeKind::Float32
        | SsaTypeKind::Float64
        | SsaTypeKind::Integer { .. }
        | SsaTypeKind::Opaque { .. }
        | SsaTypeKind::ZeroSized { .. }
        | SsaTypeKind::StringOwner => {}
    }
}

fn verify_callable_signature(
    module: &Module,
    id: SsaTypeId,
    signature: &CallableSignature,
    errors: &mut Vec<VerifyError>,
) {
    if lang_codegen_kernel::range_view_admission::is_range_view_slot_forbidden(
        lang_codegen_kernel::range_view_admission::RangeViewSlotKind::CallableSignatureValueOrReturn,
    ) && (signature
        .returns
        .iter()
        .any(|ty| matches!(module.type_kind(*ty), Some(SsaTypeKind::RangeView { .. })))
        || signature.parameters.iter().any(|p| {
            matches!(
                p,
                super::model::EntityType::Value(ty)
                    if matches!(module.type_kind(*ty), Some(SsaTypeKind::RangeView { .. }))
            )
        }))
    {
        push_type_error(
            errors,
            id,
            "range ABI cannot be erased into an owned callable signature",
        );
    }
    let has_disallowed_return_view =
        !lang_codegen_kernel::callable_view_admission::is_callable_view_return_allowed()
            && signature
                .returns
                .iter()
                .any(|ty| module.callable_view_signature(*ty).is_some());
    let has_disallowed_param_view = signature.parameters.iter().any(|parameter| {
        let param_kind = match parameter {
            super::model::EntityType::Loan {
                kind: super::model::LoanKind::Shared,
                ..
            } => lang_codegen_kernel::callable_view_admission::CallableViewParamKind::SharedLoan,
            super::model::EntityType::Loan {
                kind: super::model::LoanKind::Exclusive,
                ..
            } => lang_codegen_kernel::callable_view_admission::CallableViewParamKind::ExclusiveLoan,
            super::model::EntityType::Value(_) => {
                lang_codegen_kernel::callable_view_admission::CallableViewParamKind::Value
            }
            super::model::EntityType::Place(_) => {
                lang_codegen_kernel::callable_view_admission::CallableViewParamKind::Place
            }
        };
        !lang_codegen_kernel::callable_view_admission::is_callable_view_param_allowed(param_kind)
            && module
                .callable_view_signature(parameter.semantic_type())
                .is_some()
    });
    if has_disallowed_return_view || has_disallowed_param_view {
        push_type_error(
            errors,
            id,
            "a callable view crosses a signature only as a shared loan parameter",
        );
    }
    let shape_flags =
        lang_codegen_kernel::ssa_verify_type_rules::check_callable_signature_shape_flags(
            signature.returns.len(),
            signature.never_returns,
        );
    if shape_flags.too_many_returns {
        push_type_error(
            errors,
            id,
            "callable signature supports at most one return type",
        );
    }
    if shape_flags.never_returns_with_result {
        push_type_error(
            errors,
            id,
            "a non-returning callable cannot declare a result",
        );
    }
    if signature
        .parameters
        .iter()
        .any(|parameter| matches!(parameter, super::model::EntityType::Place(_)))
    {
        push_type_error(errors, id, "callable signature parameters cannot be places");
    }
    for ty in signature
        .parameters
        .iter()
        .map(|parameter| parameter.semantic_type())
        .chain(signature.returns.iter().copied())
    {
        if ty.module() != module.id || module.type_kind(ty).is_none() || !module.type_is_defined(ty)
        {
            push_type_error(
                errors,
                id,
                "callable signature types must be defined in the same module",
            );
        }
    }
}

fn verify_inline_type_cycles(module: &Module, errors: &mut Vec<VerifyError>) {
    for (index, kind) in module.types.iter().enumerate() {
        if !matches!(
            kind,
            SsaTypeKind::Aggregate { .. }
                | SsaTypeKind::TaggedUnion { .. }
                | SsaTypeKind::ConcreteClosure { .. }
        ) {
            continue;
        }
        let id = SsaTypeId {
            module: module.id,
            index,
        };
        if inline_type_reaches(module, id, id, &mut BTreeSet::new()) {
            let reason = match kind {
                SsaTypeKind::Aggregate { .. } => "aggregate fields must not form an inline cycle",
                SsaTypeKind::TaggedUnion { .. } => {
                    "tagged union payloads must not form an inline cycle"
                }
                _ => "closure environment must not form an inline cycle",
            };
            push_type_error(errors, id, reason);
        }
    }
}

fn verify_container_type_cycles(module: &Module, errors: &mut Vec<VerifyError>) {
    for (index, kind) in module.types.iter().enumerate() {
        if !matches!(kind, SsaTypeKind::SequentialContainer { .. }) {
            continue;
        }
        let id = SsaTypeId {
            module: module.id,
            index,
        };
        let mut current = id;
        let mut visited = BTreeSet::new();
        while visited.insert(current) {
            let Some(SsaTypeKind::SequentialContainer { element, .. }) = module.type_kind(current)
            else {
                break;
            };
            current = *element;
        }
        if current == id {
            push_type_error(
                errors,
                id,
                "sequential container identity must not form a structural cycle",
            );
        }
    }
}

fn inline_type_reaches(
    module: &Module,
    current: SsaTypeId,
    target: SsaTypeId,
    active: &mut BTreeSet<SsaTypeId>,
) -> bool {
    let fields = match module.type_kind(current) {
        Some(SsaTypeKind::Aggregate { fields, .. }) => fields.as_slice(),
        Some(SsaTypeKind::TaggedUnion { variants, .. }) => variants.as_slice(),
        Some(SsaTypeKind::ConcreteClosure { environment, .. }) => std::slice::from_ref(environment),
        _ => return false,
    };
    if !active.insert(current) {
        return current == target;
    }
    let reaches = fields.iter().copied().any(|field| {
        field == target
            || matches!(
                module.type_kind(field),
                Some(
                    SsaTypeKind::Aggregate { .. }
                        | SsaTypeKind::TaggedUnion { .. }
                        | SsaTypeKind::ConcreteClosure { .. }
                )
            ) && inline_type_reaches(module, field, target, active)
    });
    active.remove(&current);
    reaches
}

fn push_type_error(errors: &mut Vec<VerifyError>, id: SsaTypeId, reason: &'static str) {
    errors.push(VerifyError {
        kind: VerifyErrorKind::InvalidTypeDefinition { reason },
        location: VerifyLocation::Type(id),
        origin: None,
    });
}

pub(in crate::ssa) mod module {
    //! Module validation and shared proofs for function verification.

    use std::collections::VecDeque;

    use crate::ssa::{
        model::{Block, Edge, EntityData, EntityId, EntityType, Function, LoanKind, Module},
        verify::*,
        verify_ownership::edges,
    };

    pub(in crate::ssa) fn verify_module(
        module: &Module,
        errors: &mut Vec<VerifyError>,
    ) -> scoped_owning_callable::VerifiedCopyRelays {
        let module_before = errors.len();
        crate::ssa::verify_types::verify_types(module, errors);
        verify_deinits(module, errors);
        let relays = scoped_owning_callable::verify_scopes(module, errors);
        let capture_types =
            (errors.len() == module_before).then(|| closure_escape::TypeCaptures::compute(module));

        let trusted_entry_fields = closure_content::trusted_entry_fields(module);
        let projected_returns = crate::ssa::verify_ownership::projection_returns(module);

        for (function_index, function) in module.functions.iter().enumerate() {
            if function.id.module() != module.id || function.id.index() != function_index {
                errors.push(VerifyError {
                    kind: VerifyErrorKind::InvalidFunctionId,
                    location: VerifyLocation::Function(function.id),
                    origin: Some(function.origin.clone()),
                });
                continue;
            }
            let before = errors.len();
            verify_function_structure(module, function, errors);
            if errors.len() == before {
                verify_cfg_types(module, function, errors);
                verify_dominance(function, errors);
                // Ownership content proofs require a validated module type/deinit graph.
                if errors.len() == before
                    && let Some(types) = &capture_types
                {
                    crate::ssa::verify_ownership::verify_ownership(
                        module,
                        function,
                        types,
                        trusted_entry_fields.get(&function.id),
                        &projected_returns,
                        errors,
                    );
                    if errors.len() == before {
                        closure_escape::verify(function, types, errors);
                    }
                }
            }
        }
        relays
    }

    fn verify_deinits(module: &Module, errors: &mut Vec<VerifyError>) {
        for (&owner, &function) in &module.deinits {
            let valid = crate::ssa::types::valid_deinit_signature(module, owner, function)
                && module.function(function).is_some_and(|function| {
                    function.blocks.first().is_some_and(|entry| {
                        entry.parameters.len() == 1
                            && function
                                .entity(entry.parameters[0])
                                .is_some_and(|parameter| Some(parameter.ty) == function.receiver)
                    })
                });
            if !valid {
                errors.push(VerifyError {
                    kind: VerifyErrorKind::InvalidTypeDefinition {
                        reason: "deinit requires one exact shared heap-owner receiver and a Unit result",
                    },
                    location: VerifyLocation::Type(owner),
                    origin: module
                        .function(function)
                        .map(|function| function.origin.clone()),
                });
            }
        }
    }

    pub(in crate::ssa) fn verify_callable_view_entity(
        module: &Module,
        entity: EntityId,
        data: &EntityData,
        errors: &mut Vec<VerifyError>,
    ) {
        let param_kind = match data.ty {
            EntityType::Loan {
                kind: LoanKind::Shared,
                ..
            } => lang_codegen_kernel::callable_view_admission::CallableViewParamKind::SharedLoan,
            EntityType::Loan {
                kind: LoanKind::Exclusive,
                ..
            } => lang_codegen_kernel::callable_view_admission::CallableViewParamKind::ExclusiveLoan,
            EntityType::Value(_) => {
                lang_codegen_kernel::callable_view_admission::CallableViewParamKind::Value
            }
            EntityType::Place(_) => {
                lang_codegen_kernel::callable_view_admission::CallableViewParamKind::Place
            }
        };
        let misplaced =
            !lang_codegen_kernel::callable_view_admission::is_callable_view_param_allowed(
                param_kind,
            ) && module
                .callable_view_signature(data.ty.semantic_type())
                .is_some();
        if misplaced {
            errors.push(entity_error(
                entity,
                data.origin.clone(),
                VerifyErrorKind::InvalidTypeDefinition {
                    reason: "a callable view is only a shared loan target",
                },
            ));
        }
    }

    pub(in crate::ssa) fn verify_callable_view_returns(
        module: &Module,
        function: &Function,
        errors: &mut Vec<VerifyError>,
    ) {
        if !lang_codegen_kernel::callable_view_admission::is_callable_view_return_allowed()
            && function
                .return_types
                .iter()
                .any(|ty| module.callable_view_signature(*ty).is_some())
        {
            errors.push(function_error(
                function,
                VerifyErrorKind::InvalidTypeDefinition {
                    reason: "a callable view cannot be returned",
                },
            ));
        }
    }

    /// The caller supplies domain transfer, simultaneous edge transport, and its monotone join.
    /// Structural verification must have succeeded before walking the CFG.
    pub(in crate::ssa) fn block_entries<State: Clone>(
        function: &Function,
        defaults: &State,
        transfer: impl Fn(&Block, &mut State),
        transport: impl Fn(&Edge, &State) -> State,
        join: impl Fn(&mut State, State) -> bool,
    ) -> Vec<State> {
        let mut reachable = vec![false; function.blocks.len()];
        let mut pending = VecDeque::from([0]);
        reachable[0] = true;
        while let Some(index) = pending.pop_front() {
            for edge in edges(
                &function.blocks[index]
                    .terminator
                    .as_ref()
                    .expect("verified terminator")
                    .kind,
            ) {
                if !reachable[edge.target.index()] {
                    reachable[edge.target.index()] = true;
                    pending.push_back(edge.target.index());
                }
            }
        }
        let mut entries = vec![None; function.blocks.len()];
        let mut queued = vec![false; function.blocks.len()];
        for index in 0..function.blocks.len() {
            // Unreachable components have no caller proof, including closed CFG cycles.
            if index == 0 || !reachable[index] {
                entries[index] = Some(defaults.clone());
                queued[index] = true;
                pending.push_back(index);
            }
        }
        while let Some(index) = pending.pop_front() {
            queued[index] = false;
            let mut state = entries[index]
                .as_ref()
                .expect("queued entry exists")
                .clone();
            let block = &function.blocks[index];
            transfer(block, &mut state);
            for edge in edges(&block.terminator.as_ref().expect("verified terminator").kind) {
                let incoming = transport(edge, &state);
                let changed = match &mut entries[edge.target.index()] {
                    None => {
                        entries[edge.target.index()] = Some(incoming);
                        true
                    }
                    Some(previous) => join(previous, incoming),
                };
                if changed && !queued[edge.target.index()] {
                    queued[edge.target.index()] = true;
                    pending.push_back(edge.target.index());
                }
            }
        }
        entries
            .into_iter()
            .map(|entry| entry.expect("all components were seeded"))
            .collect()
    }
}

#[cfg(test)]
pub(in crate::ssa) mod render_types;
