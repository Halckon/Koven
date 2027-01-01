//! Deterministic precheck for the migrated subset (SPEC-0350 §3). It reads typed and
//! ownership facts plus AST construct kinds; it never runs lowering. Anything outside
//! the subset keeps the existing per-family path.
#[cfg(test)]
mod admission_observation;
mod callable;
mod callback_prefix;
mod companion_factory;
mod compound;
mod conditional_alias;
mod container;
#[cfg(test)]
mod drop_scan_scope_probe;
mod expression;
mod field;
mod heap;
mod imported_receiver_route;
mod imported_resource_receiver;
mod map;
mod named_owned_forward;
pub(super) mod named_route;
#[cfg(test)]
mod net_guard_gate_probe;
mod nullable_when;
mod ordinary_class_return;
mod ordinary_driver;
mod ordinary_identity;
mod owned_receiver_sequence_route;
mod pending_callback_exit;
mod range_borrow;
#[cfg(test)]
mod reference_scaling_probe;
mod result_temporary_borrow;
mod safe_call;
mod safe_member;
mod scalar_text;
mod scoped_transfer;
#[cfg(test)]
pub(in crate::ssa) use scoped_transfer::assert_lines_action_mutations;
mod selected_string_output;
mod shared_string_scalar_forward;
mod source_function_identity;
mod vpl01;
mod when_control;
mod while_route;
mod whole_nominal_exit;
use control::LoopRoute;
pub(super) use control::accepts;
use scalar_text::control;
mod channel;
mod tagged;
mod thread;
mod tm_x01_conditional;
#[cfg(test)]
pub(super) mod trim_gate_probe;
use super::{RefineBody, RefineInputs};
use crate::ssa::{
    lowering_support::string_literal, unit_plan::resolve_nominal_runtime_field_types,
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::UnitSymbolId,
    parser::{
        AssignmentOperator, BinaryOperator, Expression, Item, LiteralKind, PrefixOperator,
        Statement,
    },
    type_checking::{
        BuiltinType, Copyability, NominalKind, ParameterMode, UnitCallTarget, UnitExpressionId,
        UnitNominalSignature, UnitTypeId, UnitTypeKind,
    },
};
use std::collections::{BTreeMap, BTreeSet};
use tagged::receiver;
struct Checker<'i, 'a> {
    inputs: &'i RefineInputs<'a>,
    flattened_remove_roots: std::cell::OnceCell<map::FlattenedRemoveRoots>,
    vpl_call: Option<UnitExpressionId>,
    /// Parameters and locals declared so far, with whether they are `var`.
    indexed_member_list_owners: BTreeSet<UnitSymbolId>,
    known: BTreeSet<UnitSymbolId>,
    /// Ordinary local `val Int?` declarations with a supported, continuing initializer.
    initialized_int_vals: BTreeSet<UnitSymbolId>,
    storage_free_nulls: BTreeSet<UnitSymbolId>,
    /// Local bindings holding a concrete callable owner (function pointer or closure).
    callables: BTreeSet<UnitSymbolId>,
    shared_capture_bindings: BTreeMap<UnitSymbolId, UnitExpressionId>,
    /// Exact (exit, owner) pairs for callback and iteration temporaries.
    scoped_transfer_drops: BTreeMap<
        (UnitExpressionId, UnitExpressionId),
        lang_frontend::ownership_checking::UnitDropFact,
    >,
    named_callable_backings: BTreeMap<UnitExpressionId, [UnitSymbolId; 2]>,
    /// Concrete SSA type of each local callable binding.
    callable_ssa_types: BTreeMap<UnitSymbolId, crate::ssa::model::SsaTypeId>,
    /// Expressions lowered in branch form, whose own drop points are never emitted.
    branch_form: BTreeSet<UnitExpressionId>,
    /// Temporary field parents and element containers whose pending loan and cleanup lower together.
    temporary_field_parents: BTreeSet<UnitExpressionId>,
    /// Source operands whose interpolation borrow ends before a later part can exit.
    interpolation_operands: BTreeSet<UnitExpressionId>,
    whole_nominal_exit: Option<whole_nominal_exit::WholeNominalExit>,
    /// Owned field receivers whose evaluated call prefix cannot dispatch.
    non_dispatching_field_calls: BTreeSet<UnitExpressionId>,
    /// Pilot routing gate: the function touches a nullable value.
    nullable: bool,
    /// Enclosing `while`/`loop` statements; `break`/`continue` need one.
    loops: usize,
    /// Whether the current statement is inside an if with two reachable outcomes.
    in_runtime_if_arm: bool,
    /// Tails of a value `if` that deliver a MoveOnly result; a narrowed owner may move there.
    owner_tails: BTreeSet<UnitExpressionId>,
    /// Routing gate: the function uses a construct whose family moved to this layer.
    migrated: bool,
    /// A validated local destructuring in this callable requires refinement.
    has_local_destructuring: bool,
    /// A temporary sequential source can refine only in an already migrated scope.
    has_temporary_for_requiring_anchor: bool,
    /// 就地构造可空元素容器的 `for` 只能走本路线，同函数的其他临时来源随之迁移。
    has_nullable_element_for: bool,
    /// A reached When that cannot be lowered on the ordinary route.
    has_refine_only_when: bool,
    /// A validated function-value call needs the refinement callable ABI.
    has_function_value_call: bool,
    loop_route: LoopRoute,
    loop_route_retry: bool,
    /// Field replacements in the subset; their `BeforeReplacement` drops are consumed by
    /// the replacement itself.
    replacements: BTreeSet<UnitExpressionId>,
    /// Container element replacements (`xs[i] = v`) whose `AfterReplacement` drops are
    /// consumed by `ContainerReplace`.
    element_replacements: BTreeSet<UnitExpressionId>,
    /// Element or component bindings introduced by a sequential `for` loop (`Borrow` loans).
    for_borrowed: BTreeSet<UnitSymbolId>,
    borrowed_bindings: BTreeSet<UnitSymbolId>,
    /// Active named element bindings of ordinary sequential providers.
    sequential_elements: BTreeSet<UnitSymbolId>,
    /// Local `borrow val` bindings holding a `RangeView` descriptor (`NewRangeDescriptor`).
    range_view_bindings: BTreeSet<UnitSymbolId>,
    /// MoveOnly nullable bindings whose non-null proof view is active in the current branch.
    view_symbols: BTreeSet<UnitSymbolId>,
    /// Name references already checked as non-consuming reads of a When view.
    when_view_reads: BTreeSet<UnitExpressionId>,
}
fn accepts_with_loop_route(inputs: &RefineInputs<'_>, loop_route: LoopRoute) -> (bool, bool) {
    let mut known: BTreeSet<_> = inputs.parameters.iter().copied().collect();
    if let RefineBody::Lambda(thunk) = &inputs.body {
        known.extend(thunk.captures.iter().map(|capture| capture.symbol));
    }
    let mut checker = Checker::new(inputs, known, loop_route);
    checker.vpl_call = super::inline_projection_authority::source_gate::select(inputs)
        .map(|proof| proof.site().call);
    if let RefineBody::Lambda(thunk) = &inputs.body {
        // 外层已判空的捕获在闭包体内按需重新取得视图；能否按非空读取仍由前端事实决定。
        checker.view_symbols = thunk
            .captures
            .iter()
            .filter(|capture| {
                checker.symbol_type(capture.symbol).is_some_and(|ty| {
                    matches!(checker.kind(ty), Some(UnitTypeKind::Nullable(inner))
                        if checker.copyability_of(*inner) == Copyability::MoveOnly)
                })
            })
            .map(|capture| capture.symbol)
            .collect();
    }
    if let RefineBody::Lambda(parent) = &inputs.body
        && parent.environment.is_some()
        && let [field] = parent.captures.as_slice()
        && field.mode == lang_frontend::ownership_checking::ClosureCaptureMode::Owned
        && field.storage == field.target
        && field.callable_view.is_some()
        && inputs.callables.len() == 1
        && let Some(child) = inputs.callables.values().next()
        && let [borrow] = child.captures.as_slice()
        && borrow.mode == lang_frontend::ownership_checking::ClosureCaptureMode::Shared
        && borrow.effect == lang_frontend::ownership_checking::ClosureCaptureEffect::Borrow
        && borrow.checked_callable_layout
        && borrow.captured_view.is_none()
        && borrow.symbol == field.symbol
        && borrow.ty == field.target
    {
        checker
            .callable_ssa_types
            .insert(field.symbol, field.target);
    }
    if let RefineBody::Lambda(parent) = &inputs.body
        && parent.environment.is_some()
        && let [first, second] = parent.captures.as_slice()
        && first.symbol != second.symbol
        && inputs.callables.len() == 1
        && let Some(child) = inputs.callables.values().next()
        && child.captures.len() == 2
        && parent.captures.iter().all(|field| {
            field.mode == lang_frontend::ownership_checking::ClosureCaptureMode::Owned
                && field.storage == field.target
                && field.callable_view.is_some()
                && child
                    .captures
                    .iter()
                    .filter(|borrow| {
                        borrow.symbol == field.symbol
                            && borrow.ty == field.target
                            && borrow.mode
                                == lang_frontend::ownership_checking::ClosureCaptureMode::Shared
                            && borrow.effect
                                == lang_frontend::ownership_checking::ClosureCaptureEffect::Borrow
                            && borrow.checked_callable_layout
                            && borrow.captured_view.is_none()
                    })
                    .count()
                    == 1
        })
    {
        checker.callable_ssa_types.extend(
            parent
                .captures
                .iter()
                .map(|field| (field.symbol, field.target)),
        );
    }
    let mut signature_types: Vec<_> = inputs
        .parameters
        .iter()
        .filter_map(|symbol| checker.symbol_type(*symbol))
        .chain([inputs.return_type])
        .chain(inputs.receiver.map(|receiver| receiver.ty))
        .collect();
    if let RefineBody::Lambda(thunk) = &inputs.body {
        signature_types.extend(thunk.captures.iter().map(|capture| capture.ty));
    }
    for ty in signature_types {
        checker.note_nullable(ty);
        checker.migrated |= checker.container_element(ty).is_some()
            || checker.range_view_element(ty).is_some()
            || checker.range_type(ty)
            || checker.box_payload(ty).is_some()
            || checker.enum_type(ty)
            || checker.box_enum_type(ty)
            || checker.map_kv(ty).is_some()
            || checker.rc_payload(ty).is_some()
            || checker.class_has_deinit(ty)
            || checker.move_value_class(ty);
    }
    if inputs.function_item.is_some_and(|item| {
        matches!(
            inputs
                .parsed
                .ast()
                .items()
                .get(item)
                .map(|node| node.payload()),
            Ok(Item::Deinit { .. })
        )
    }) {
        checker.migrated = true;
    }
    let pending_owned_parameter = inputs
        .source_plan
        .source(inputs.source_token)
        .filter(|key| inputs.source_plan.is_pending_owned_instance(key))
        .and_then(
            |_| match (inputs.parameters.as_slice(), inputs.modes.as_slice()) {
                ([owner, _], [ParameterMode::Value, ParameterMode::Borrow])
                    if inputs.receiver.is_none() =>
                {
                    Some(*owner)
                }
                _ => None,
            },
        );
    let owned_callable_parameter = pending_owned_parameter
        .or_else(|| {
            inputs
                .thin_owned_worker()
                .map(|worker| worker.delivery.destination().1)
        })
        .or_else(|| checker.staged_identity_worker_parameter());
    if let Some(owner) = owned_callable_parameter {
        checker.callables.insert(owner);
    }
    // Copyable Borrow parameters are read by copy, except String when subjects read the
    // loan. An Inout parameter's storage is accessed through the caller's exclusive loan.
    let signature = inputs.parameters.len() == inputs.modes.len()
        && inputs
            .parameters
            .iter()
            .zip(&inputs.modes)
            .all(|(symbol, mode)| {
                checker.symbol_type(*symbol).is_some_and(|ty| {
                    // ADR-0034: a Borrow function parameter is a callable view.
                    (checker.unit(ty) && *mode != ParameterMode::Inout)
                        || (owned_callable_parameter == Some(*symbol)
                            && *mode == ParameterMode::Value
                            && matches!(
                                checker.kind(ty),
                                Some(UnitTypeKind::Function {
                                    move_only: true,
                                    ..
                                })
                            ))
                        || (*mode == ParameterMode::Borrow && checker.view_function(ty))
                        || checker.storage_type(ty)
                            && match mode {
                                ParameterMode::Value => true,
                                // A MoveOnly Borrow parameter is only lent on (a plain class,
                                // container, or boxed owner through its loan), never read by copy.
                                ParameterMode::Borrow => {
                                    checker.copyability_of(ty) == Copyability::Copyable
                                        || checker.class(ty)
                                        || checker.value_class(ty)
                                        || checker.move_value_class(ty)
                                        || checker.string(ty)
                                        || checker.container_element(ty).is_some()
                                        || checker.range_view_element(ty).is_some()
                                        || checker.box_payload(ty).is_some()
                                        || checker.box_enum_type(ty)
                                        || checker.map_kv(ty).is_some()
                                        || checker.rc_payload(ty).is_some()
                                        || checker.nullable_storage(ty)
                                        // SPEC-0919：端点方法只借用接收者。
                                        || checker.channel_endpoint(ty)
                                        // SPEC-0927 C8：`NetHandle` 只能在授权的 net 源中命名；其借用
                                        // 形参只转借给受信任原语，前端已拒绝消费、返回或存入它。
                                        || matches!(
                                            checker.kind(ty),
                                            Some(UnitTypeKind::Intrinsic {
                                                constructor: lang_frontend::type_checking::IntrinsicTypeConstructor::NetHandle
                                                    | lang_frontend::type_checking::IntrinsicTypeConstructor::FileHandle,
                                                ..
                                            })
                                        )
                                }
                                ParameterMode::Inout => true,
                            }
                })
            })
        && (checker.unit(inputs.return_type)
            || checker.nothing(inputs.return_type)
            || checker.storage_type(inputs.return_type)
            // A borrow-result function forwards a loan of a nullable owner unchanged.
            || (inputs.borrow_return.is_some() && checker.nullable_storage(inputs.return_type))
            || checker.callable_return())
        && inputs.receiver.is_none_or(|receiver| match receiver.mode {
            ParameterMode::Value | ParameterMode::Borrow => {
                checker.enum_type(receiver.ty)
                    || checker.box_enum_type(receiver.ty)
                    || checker.class(receiver.ty)
                    || checker.value_class(receiver.ty)
                    || checker.move_value_class(receiver.ty)
                    || checker.object_type(receiver.ty)
            }
            ParameterMode::Inout => {
                checker.class(receiver.ty)
                    || checker.value_class(receiver.ty)
                    || checker.move_value_class(receiver.ty)
                    || checker.enum_type(receiver.ty)
                    || checker.box_enum_type(receiver.ty)
            }
        });
    // An Inout parameter or receiver, a MoveOnly Value receiver, or a StaticSelf/object
    // specialization belongs to the migrated subset.
    checker.migrated |= checker.nothing(inputs.return_type)
        || inputs.modes.contains(&ParameterMode::Inout)
        || inputs.static_self.is_some()
        || inputs.receiver.is_some_and(|receiver| {
            receiver.mode == ParameterMode::Inout
                || checker.object_type(receiver.ty)
                || (receiver.mode == ParameterMode::Value
                    && checker.copyability_of(receiver.ty) == Copyability::MoveOnly)
        });
    let body_ok = match &inputs.body {
        RefineBody::Expression(expression) => {
            if inputs.borrow_return.is_some() {
                checker.borrow_return_body(*expression, *expression)
            } else if inputs.carrier_return.is_some() {
                checker.carrier_return_body(*expression, *expression)
            } else {
                checker.expression(*expression)
            }
        }
        RefineBody::Block(statement) => checker.statement(*statement),
        RefineBody::Lambda(thunk) => checker.thunk_body(thunk),
    };
    // Use only visited, admitted When nodes to qualify the temporary-source route.
    // The scope scan would also see When nodes after a terminal statement or in a nested callable.
    // Record the original short-circuit decisions only; never rerun a
    // gate (drops_supported also counts real visits in test builds).
    #[cfg(test)]
    let (mut loop_ok, mut temporary_ok, mut drops_ok, mut family_ok) = (None, None, None, None);
    #[cfg(test)]
    macro_rules! visited_gate {
        ($slot:ident, $gate:expr) => {{
            let result = $gate;
            $slot = Some(result);
            result
        }};
    }
    #[cfg(not(test))]
    macro_rules! visited_gate {
        ($slot:ident, $gate:expr) => {
            $gate
        };
    }
    let accepted = signature
        && body_ok
        && visited_gate!(
            loop_ok,
            loop_route == LoopRoute::Existing
                || checker.loop_route == LoopRoute::Verified
                    && (checker.has_local_destructuring
                        || checker.has_refine_only_when
                        || checker.has_nullable_element_for)
        )
        && visited_gate!(
            temporary_ok,
            !checker.has_temporary_for_requiring_anchor
                || checker.has_nullable_element_for
                || checker.has_local_destructuring
                || checker.has_refine_only_when
                || checker.has_function_value_call
                || inputs.direct_capture_calls.is_some()
                || matches!(inputs.body, RefineBody::Lambda(_))
                || checker.scope_requires_refine_without_when()
        )
        && visited_gate!(drops_ok, checker.drops_supported())
        && visited_gate!(
            family_ok,
            checker.nullable
                || checker.migrated
                || inputs.loop_resource.is_some()
                || checker.bounded_receiver_route()
                || checker.imported_receiver_route().is_some()
                || checker.imported_resource_receiver_route().is_some()
                || checker.owned_receiver_sequence_route().is_some()
                || checker.bounded_named_call().is_some()
                || checker.bounded_named_class_call().is_some()
                || checker.bounded_constructed_local_borrow().is_some()
                || checker.closed_branch_named_string_borrow().is_some()
                || checker.closed_named_class_moves().is_some()
                || checker.bounded_temporary_call().is_some()
                || checker.bounded_result_temporary_borrows().is_some()
                || checker.bounded_constructed_generic_borrow().is_some()
                || checker.linear_scalar_body()
                || checker.closed_named_numeric_callee().is_some()
                || checker.closed_float_scalar_loop()
                || checker.tm_x01_conditional()
                || checker.r08_string_conditional_driver().is_some()
                || checker.literal_or_same_root_string_driver()
                || checker.tm03b_owned_literal_string_driver()
                || checker.r05_owner_driver()
                || checker.borrowed_receiver_field_arithmetic().is_some()
                || checker.constructed_receiver_scalar_condition().is_some()
                || checker.borrowed_value_receiver_call_arithmetic().is_some()
                || checker.borrowed_receiver_static_string()
                || checker.closed_string_local_output().is_some()
                || checker.imported_string_field_output().is_some()
                || checker.imported_string_root_output().is_some()
                || checker.imported_string_print_then_int_return().is_some()
                || checker.shared_string_scalar_forward().is_some()
                || checker.direct_owned_parameter_identity()
                || checker.two_unused_owned_parameter_identity()
                || checker.empty_owned_class_sink()
                || checker.empty_shared_class_body()
                || checker.r05_formal_field_output()
                || checker.guarded_literal_string_return()
                || checker.closed_string_binary_return()
                || checker.unrelated_owned_string_concat()
                || checker.qualified_super_string_concat().is_some()
        );
    // Private diagnostic for the two original forced-native prefix/while
    // fixtures. The ordinary decision is unchanged; no route is admitted here.
    #[cfg(test)]
    if inputs.scope_span().is_some_and(|scope| {
        inputs
            .sources
            .source_text(inputs.parsed.source_id())
            .ok()
            .and_then(|text| text.get(scope.start()..scope.end()))
            .is_some_and(|text| {
                text.contains("fun work(outer: Boolean, flag: Boolean)")
                    && text.contains("while (flag) { return }")
                    && (text.contains("consume((\"outer\" + \" loan\"), if (outer)")
                        || text.contains("consume(\"outer\" + \" loan\", if (outer)"))
            })
    }) {
        eprintln!(
            "grouped-prefix-admission span={:?} signature={signature} body={body_ok} loop={loop_ok:?} temporary={temporary_ok:?} drops={drops_ok:?} family={family_ok:?} nullable={} migrated={} accepted={accepted}",
            inputs.span, checker.nullable, checker.migrated,
        );
    }
    #[cfg(test)]
    if super::map_replacement_probe::original(inputs) {
        eprintln!(
            "map-replacement-subset span={:?} signature={signature} body={body_ok} loop={loop_ok:?} temporary={temporary_ok:?} drops={drops_ok:?} family={family_ok:?} nullable={} migrated={} accepted={accepted} retry={}",
            inputs.span,
            checker.nullable,
            checker.migrated,
            signature && checker.loop_route_retry,
        );
    }
    #[cfg(test)]
    admission_observation::report(
        &checker,
        (signature, body_ok, accepted),
        [loop_ok, temporary_ok, drops_ok, family_ok],
    );
    let accepted = accepted && checker.vpl_call.is_none();
    (accepted, signature && checker.loop_route_retry)
}
/// Reuse the exact existing bounded shape without consulting observation products.
pub(super) fn bounded_receiver_call(inputs: &RefineInputs<'_>) -> Option<UnitExpressionId> {
    if !query_checker(inputs).bounded_receiver_route() {
        return None;
    }
    let RefineBody::Block(body) = inputs.body else {
        return None;
    };
    let Statement::Block { elements } = inputs.parsed.ast().statements().get(body).ok()?.payload()
    else {
        return None;
    };
    let [statement] = elements.as_slice() else {
        return None;
    };
    let Statement::Expression { expression } = inputs
        .parsed
        .ast()
        .statements()
        .get(*statement)
        .ok()?
        .payload()
    else {
        return None;
    };
    Some(UnitExpressionId::new(inputs.source_unit, *expression))
}
#[cfg(test)]
pub(super) fn observe_abandoned_prefix_probe(inputs: &RefineInputs<'_>) {
    use super::route_gate_trace::abandoned_prefix;
    let Some((id, span)) = abandoned_prefix::requested(inputs.span) else {
        return;
    };
    assert_eq!(id.source_unit(), inputs.source_unit);
    let ast = inputs.parsed.ast();
    let node = ast.expressions().get(id.expression()).unwrap();
    assert_eq!(node.span(), span);
    assert!(matches!(node.payload(), Expression::Call { .. }));
    let nominated = query_checker(inputs)
        .linear_scalar_abandoned_call_prefix(id.expression())
        .is_some();
    abandoned_prefix::record(inputs.span, id, span, nominated);
}
fn query_checker<'i, 'a>(inputs: &'i RefineInputs<'a>) -> Checker<'i, 'a> {
    Checker::new(inputs, BTreeSet::new(), LoopRoute::Existing)
}
impl<'i, 'a> Checker<'i, 'a> {
    fn new(
        inputs: &'i RefineInputs<'a>,
        known: BTreeSet<UnitSymbolId>,
        loop_route: LoopRoute,
    ) -> Self {
        Self {
            inputs,
            flattened_remove_roots: std::cell::OnceCell::new(),
            vpl_call: None,
            indexed_member_list_owners: BTreeSet::new(),
            known,
            initialized_int_vals: BTreeSet::new(),
            storage_free_nulls: BTreeSet::new(),
            callables: BTreeSet::new(),
            shared_capture_bindings: BTreeMap::new(),
            scoped_transfer_drops: BTreeMap::new(),
            named_callable_backings: BTreeMap::new(),
            callable_ssa_types: BTreeMap::new(),
            branch_form: BTreeSet::new(),
            temporary_field_parents: BTreeSet::new(),
            interpolation_operands: BTreeSet::new(),
            whole_nominal_exit: None,
            non_dispatching_field_calls: BTreeSet::new(),
            nullable: false,
            loops: 0,
            in_runtime_if_arm: false,
            owner_tails: BTreeSet::new(),
            migrated: false,
            has_local_destructuring: false,
            has_temporary_for_requiring_anchor: false,
            has_nullable_element_for: false,
            has_refine_only_when: false,
            has_function_value_call: false,
            loop_route,
            loop_route_retry: false,
            replacements: BTreeSet::new(),
            element_replacements: BTreeSet::new(),
            for_borrowed: BTreeSet::new(),
            borrowed_bindings: BTreeSet::new(),
            sequential_elements: BTreeSet::new(),
            range_view_bindings: BTreeSet::new(),
            view_symbols: BTreeSet::new(),
            when_view_reads: BTreeSet::new(),
        }
    }
}
/// Every storage type an accepted body uses, plus nullable inners and Boolean flags.
pub(super) fn type_demands(inputs: &RefineInputs<'_>) -> Vec<UnitTypeId> {
    let checker = query_checker(inputs);
    let Some(item) = inputs.scope_span() else {
        return Vec::new();
    };
    let typed = inputs.typed;
    let mut demands: Vec<UnitTypeId> = inputs
        .parameters
        .iter()
        .filter_map(|symbol| checker.symbol_type(*symbol))
        .chain([inputs.return_type])
        .chain(inputs.receiver.map(|receiver| receiver.ty))
        .collect();
    if let RefineBody::Lambda(thunk) = &inputs.body {
        demands.extend(thunk.captures.iter().map(|capture| capture.ty));
    }
    let mut compares_discriminants = false;
    for (expression, node) in inputs.parsed.ast().expressions().iter() {
        let span = node.span();
        if item.start() <= span.start() && span.end() <= item.end() {
            compares_discriminants =
                compares_discriminants || checker.compares_discriminants(node.payload());
            let id = UnitExpressionId::new(inputs.source_unit, expression);
            checker.demand_prefix_nullable_arguments(id, node.payload(), &mut demands);
            if let Some(ty) = inputs.typed.expression_type(id) {
                let ty = match checker.kind(ty) {
                    Some(UnitTypeKind::EnumCase { root, .. }) => *root,
                    _ => ty,
                };
                demands.extend(inputs.concrete(ty));
            }
            if let Some(site) = inputs.source_plan.call_site(inputs.source_token, id) {
                for route in site.delegation() {
                    demands.push(route.outer_receiver());
                    demands.push(route.delegate_receiver());
                }
            }
            if let Some(prim) = inputs.typed.ownership_primitive(id) {
                demands.push(checker.c(prim.value_type()));
            }
        }
    }
    demands.extend(checker.local_type_demands(item));
    demands.extend(typed.types().builtin(BuiltinType::Boolean));
    // Case tests and nominal equality compare an `Int` discriminant; numeric range
    // `for` loops and container operations use `Int` lengths/indices.
    if compares_discriminants
        || demands.iter().any(|ty| {
            checker.enum_type(*ty)
                || checker.box_enum_type(*ty)
                || checker.container_element(*ty).is_some()
                || checker.range_view_element(*ty).is_some()
                || checker.map_kv(*ty).is_some()
                || matches!(
                    checker.kind(*ty),
                    Some(UnitTypeKind::Builtin(BuiltinType::IntRange))
                )
        })
    {
        demands.extend(typed.types().builtin(BuiltinType::Int));
    }
    if demands.iter().any(|ty| checker.map_kv(*ty).is_some()) {
        demands.extend(typed.types().builtin(BuiltinType::ULong));
    }
    if demands.iter().any(|ty| {
        matches!(
            checker.kind(*ty),
            Some(UnitTypeKind::Builtin(BuiltinType::LongRange))
        )
    }) {
        demands.extend(typed.types().builtin(BuiltinType::Long));
    }
    let mut seen = BTreeSet::new();
    let mut ordered = Vec::new();
    for ty in demands {
        checker.push_demand(ty, &mut seen, &mut ordered);
    }
    ordered
}
pub(in crate::ssa) use crate::ssa::lowering_support::is_integer_builtin as integer;

impl Checker<'_, '_> {
    fn kind(&self, ty: UnitTypeId) -> Option<&UnitTypeKind> {
        self.inputs.typed.types().get(ty)
    }

    fn unit(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.kind(ty),
            Some(UnitTypeKind::Builtin(BuiltinType::Unit))
        )
    }

    pub(super) fn nothing(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.kind(ty),
            Some(UnitTypeKind::Builtin(BuiltinType::Nothing))
        )
    }

    fn scalar(&self, ty: UnitTypeId) -> bool {
        matches!(self.kind(ty), Some(UnitTypeKind::Builtin(b)) if *b == BuiltinType::Boolean || integer(*b))
    }

    fn nullable_scalar_inner(&self, ty: UnitTypeId) -> bool {
        self.scalar(ty)
            || matches!(self.kind(ty), Some(UnitTypeKind::Builtin(b))
                if *b == BuiltinType::Char || crate::ssa::lowering_support::is_float_builtin(*b))
    }

    fn string(&self, ty: UnitTypeId) -> bool {
        matches!(
            self.kind(ty),
            Some(UnitTypeKind::Builtin(BuiltinType::String))
        )
    }

    pub(super) fn integer_type(&self, ty: UnitTypeId) -> bool {
        matches!(self.kind(ty), Some(UnitTypeKind::Builtin(b)) if integer(*b))
    }

    /// A concrete `class` whose fields have supported storage types.
    fn class(&self, ty: UnitTypeId) -> bool {
        self.class_seen(ty, &mut BTreeSet::new())
    }

    /// Concrete field types of a `class`, in declaration order.
    fn class_fields(&self, ty: UnitTypeId) -> Option<Vec<UnitTypeId>> {
        let (nominal, arguments) = self.class_signature(ty)?;
        resolve_nominal_runtime_field_types(self.inputs.typed, ty, nominal, &arguments).ok()
    }

    fn class_signature(&self, ty: UnitTypeId) -> Option<(&UnitNominalSignature, Vec<UnitTypeId>)> {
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
        (nominal.kind() == NominalKind::Class).then(|| (nominal, arguments.clone()))
    }

    /// MoveOnly nullable inners are read through proof views.
    fn view_inner(&self, ty: UnitTypeId) -> bool {
        self.view_inner_seen(ty, &mut BTreeSet::new())
    }

    /// Types a slot may hold: scalars, String, plain classes and their nullables.
    fn storage_type(&self, ty: UnitTypeId) -> bool {
        self.storage_type_seen(ty, &mut BTreeSet::new())
    }

    /// Records whether the function handles a nullable value at all.
    fn note_nullable(&mut self, ty: UnitTypeId) {
        if matches!(self.kind(ty), Some(UnitTypeKind::Nullable(_))) {
            self.nullable = true;
        }
    }

    fn expression_type(&self, expression: ExpressionId) -> Option<UnitTypeId> {
        self.expression_type_of(self.id(expression))
    }
    /// Typed facts carry template types; a generic instance reads them concretely.
    fn expression_type_of(&self, id: UnitExpressionId) -> Option<UnitTypeId> {
        self.inputs.concrete_expression_type(id)
    }

    fn symbol_type(&self, symbol: UnitSymbolId) -> Option<UnitTypeId> {
        self.inputs
            .typed
            .symbol_type(symbol)
            .and_then(|ty| self.inputs.concrete(ty))
    }
    /// The concrete identity of a type carried by a typed descriptor; unresolvable types
    /// stay as they are and match no concrete rule.
    fn c(&self, ty: UnitTypeId) -> UnitTypeId {
        self.inputs.concrete(ty).unwrap_or(ty)
    }

    fn copyability_of(&self, ty: UnitTypeId) -> Copyability {
        self.inputs.typed.copyability(self.c(ty))
    }

    fn id(&self, expression: ExpressionId) -> UnitExpressionId {
        UnitExpressionId::new(self.inputs.source_unit, expression)
    }

    /// No specialized typed fact may claim the expression.
    fn plain(&self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        typed.construction(id).is_none()
            && typed.aggregate_projection(id).is_none()
            && typed.non_null_assertion(id).is_none()
            && typed.ownership_primitive(id).is_none()
            && self
                .inputs
                .constant_owned
                .is_none_or(|owned| owned.materialization_at(id).is_none())
            && self.unspecialized(expression)
    }

    /// No typed fact outside the class/assertion families claims the expression.
    fn unspecialized(&self, expression: ExpressionId) -> bool {
        let id = self.id(expression);
        let typed = self.inputs.typed;
        typed.integer_operation(id).is_none()
            && typed.box_unbox_receiver(id).is_none()
            && typed.integer_range_operation(id).is_none()
            && typed.string_operation(id).is_none()
            && typed.rc_operation(id).is_none()
            && typed.range_size(id).is_none()
            && self.inputs.nullable_when_descriptor(id).is_none()
            && !self.has_container_fact(expression)
    }

    fn reference(&self, expression: ExpressionId) -> Option<UnitSymbolId> {
        let span = self
            .inputs
            .parsed
            .ast()
            .expressions()
            .get(expression)
            .ok()?
            .span();
        self.inputs
            .references
            .get(&(span.start(), span.end()))
            .copied()
    }

    pub(super) fn references_at(
        &self,
        span: lang_frontend::source::Span,
    ) -> &[lang_frontend::name_resolution::UnitNameReference] {
        let slice = self
            .inputs
            .names
            .names()
            .references_at(self.inputs.source_unit, span);
        #[cfg(test)]
        super::receiver_receipt::work_count::visit(|c| {
            c.subset_reference_probes += 1;
            c.subset_reference_rows += slice.len();
        });
        slice
    }

    fn statement(&mut self, statement: StatementId) -> bool {
        if self.when_proof_crosses_loop(statement) {
            return false;
        }
        let Ok(node) = self.inputs.parsed.ast().statements().get(statement) else {
            return false;
        };
        match node.payload().clone() {
            Statement::Block { elements }
            | Statement::ControlBody { elements }
            | Statement::LambdaBody { elements } => {
                let scope = lang_frontend::type_checking::UnitStatementId::new(
                    self.inputs.source_unit,
                    statement,
                );
                if let Some(receipt) = self
                    .inputs
                    .previous_choices
                    .and_then(|plans| plans.get(&scope))
                    .cloned()
                {
                    return self.previous_choice_scope(scope, &elements, &receipt);
                }
                if let Some(proof) = self.inputs.owned.comma_when_cleanup(scope) {
                    use crate::ssa::refine::conditional_alias::alias_if;
                    let [first, gate] = proof.selectors();
                    let gate_condition = self
                        .inputs
                        .parsed
                        .ast()
                        .expressions()
                        .get(gate.expression())
                        .ok()
                        .and_then(|node| alias_if(node.payload()))
                        .map(|(selected, _)| selected);
                    let ok = scope == proof.scope()
                        && elements.iter().copied().eq(proof
                            .statements()
                            .map(lang_frontend::type_checking::UnitStatementId::statement))
                        && self.expression(first.expression())
                        && gate_condition.is_some_and(|id| self.expression(id))
                        && proof
                            .paths()
                            .iter()
                            .all(|path| self.callable_value_expr(path.formation().expression()));
                    self.migrated |= ok;
                    return ok;
                }
                if self.inputs.owned.previous_pick_cleanup(scope).is_some() {
                    return self.previous_pick_scope(scope, &elements);
                }
                if self.inputs.owned.retained_map_choice(scope).is_some() {
                    return self.retained_map_scope(scope, &elements);
                }
                if self.inputs.owned.retained_alias_cleanup(scope).is_some() {
                    return self.retained_alias_scope(scope, &elements);
                }
                if self.inputs.owned.conditional_alias_cleanup(scope).is_some() {
                    return self.conditional_alias_scope(scope, &elements);
                }
                if self.inputs.owned.nested_callable_cleanup(scope).is_some() {
                    return self.nested_callable_scope(scope, &elements);
                }
                if self
                    .inputs
                    .owned
                    .owned_conditional_alias_cleanup(scope)
                    .is_some()
                {
                    return self.owned_conditional_alias_scope(scope, &elements);
                }
                if self
                    .inputs
                    .owned
                    .replacement_choice_cleanup(scope)
                    .is_some()
                {
                    return self.replacement_choice_scope(scope, &elements);
                }
                if super::common_backing_preflight::outer_scope(self.inputs) == Some(scope)
                    && self.inputs.owned.common_backing_cleanup(scope).is_some()
                {
                    return self.common_backing_replacement_scope(scope, &elements);
                }
                let mut iter = elements.into_iter();
                while let Some(element) = iter.next() {
                    let admitted = self.statement(element);
                    #[cfg(test)]
                    admission_observation::x03_statement(self, element, admitted);
                    if !admitted {
                        return false;
                    }
                    if !self.statement_may_continue(element) {
                        if iter.any(|stmt| self.stmt_has_runtime_container(stmt)) {
                            self.migrated = true;
                        }
                        break;
                    }
                }
                true
            }
            Statement::Expression { expression } => {
                if self.vpl_call == Some(self.id(expression)) {
                    return self.vpl_statement(expression);
                }
                self.expression(expression)
            }
            Statement::LocalVariable { declaration } => self.local_variable(statement, declaration),
            Statement::While {
                condition, body, ..
            } => self.check_while(condition, body, node.span()),
            Statement::Loop { body, .. } => {
                self.strip_reassigned_loop_views(node.span(), false);
                let outer = self.view_symbols.clone();
                let ok = self.loop_body(body);
                self.view_symbols = outer;
                ok
            }
            Statement::For { source, body, .. } => {
                self.strip_reassigned_loop_views(node.span(), false);
                let outer = self.view_symbols.clone();
                let ok = self.numeric_for(statement, source, body)
                    || self.sequential_for(statement, source, body, node.span())
                    || self.range_view_for(statement, source, body)
                    || self.map_for(statement, source, body);
                self.view_symbols = outer;
                ok
            }
            Statement::LocalDestructuring { initializer, .. } => {
                self.local_destructuring(statement, initializer)
            }
            _ => false,
        }
    }

    fn loop_body(&mut self, body: StatementId) -> bool {
        self.loops += 1;
        let supported = self.statement(body);
        self.loops -= 1;
        supported
    }
}
