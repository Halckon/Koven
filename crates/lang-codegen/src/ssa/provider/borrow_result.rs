//! 普通 Borrow/Value 参数 shared 结果的准入，以及非 refine 路径的 Map 借用 root 绑定。
mod branch_child;
mod branch_child_named;
mod closed_range_join;
mod derived_break;
pub(in crate::ssa) use derived_break::DerivedReturns;
mod entry_string;
mod fatal_range_arm;
mod lexical_end;
#[cfg(test)]
mod lexical_end_work;
mod lexical_marker;
mod local_range_binding;
mod loop_observers;
#[cfg(test)]
mod marker_scope_work;
mod named_range_tail;
pub(in crate::ssa) mod nullable_entry_return;
mod nullable_presence;
#[cfg(test)]
mod parsed_source_work;
#[cfg(test)]
mod prefix_scan_work;
mod range_prefix;
mod string_result_observers;
use super::{
    bounded_declaration, branch_declaration, multi_continuation_declaration, nested_declaration,
    single_continuation_declaration,
};
use crate::ssa::borrow_result_support::{CallAccess, local_if, ordinary_local};
use crate::ssa::unit_lower::*;
pub(in crate::ssa) use entry_string::forwards_string_entry;
use entry_string::string_entry_block_return;
use lang_frontend::ownership_checking::UnitPreflightFacts;
use lang_frontend::{
    ownership_checking::{
        BorrowBindingFact, BorrowBindingStorage, BorrowSourceLoan, NamedRangeLoopTransfer,
        OwnershipBindingKind, UnitLoanTarget,
    },
    type_checking::{
        BorrowReturnOrigin, CallableResultSource, IntrinsicTypeConstructor,
        UnitAggregateProjectionReceiver, UnitCallDescriptor, UnitCallTarget, UnitCallableSignature,
    },
};
use local_range_binding::{exact_range_loop_transfer_arm, is_local_range_binding};
use string_result_observers::{admit_string_result_observers, extend_observer_returns};
pub(in crate::ssa) fn validate_declarations(
    parsed: &[&lang_frontend::parser::ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    nullable_entry_returns: Option<&nullable_entry_return::Plans>,
) -> Result<(), LoweringError> {
    for callable in typed
        .signatures()
        .declarations()
        .iter()
        .flat_map(|declaration| {
            declaration.callable().into_iter().chain(
                declaration.nominal().into_iter().flat_map(|nominal| {
                    nominal.members().iter().chain(nominal.companion_members())
                }),
            )
        })
    {
        if let Some(contract) = callable.borrow_return() {
            let file = parsed
                .iter()
                .find(|file| file.source_id() == contract.marker_span().source_id())
                .ok_or_else(|| {
                    lowering_error(LoweringErrorKind::MissingFact, contract.marker_span())
                })?;
            let indexed_entry = matches!(callable.target(), UnitCallableTarget::Declaration(id)
                if nullable_entry_returns.is_some_and(|plans| plans.admits(id)));
            if !indexed_entry
                && string_entry_block_return(file, names, typed, owned, callable).is_none()
                && !branch_declaration::allows(file, names, typed, owned, callable)
                && !nested_declaration::allows(file, names, typed, owned, callable)
                && !bounded_declaration::allows(file, names, typed, owned, callable)
                && !single_continuation_declaration::allows(file, names, typed, owned, callable)
                && !multi_continuation_declaration::allows(file, names, typed, owned, callable)
            {
                crate::ssa::borrow_result_support::declaration(file, contract.marker_span())?;
            }
            if !matches!(contract.origin(), BorrowReturnOrigin::Parameter(index) if callable.parameters().get(index).is_some_and(|parameter| parameter.mode() == ParameterMode::Borrow))
                    || callable.receiver().is_some()
                    || callable.parameters().iter().any(|parameter| parameter.mode() == ParameterMode::Inout)
                    || !indexed_entry && !owned.borrow_return_origins().iter().any(|fact| {
                        fact.declaration_span() == contract.marker_span()
                            && matches!(fact.origin(), UnitLoanTarget::Place(place) if place.element().is_none())
                    })
                {
                    return Err(lowering_error(
                        LoweringErrorKind::UnsupportedNode,
                        contract.marker_span(),
                    ));
                }
        }
    }
    Ok(())
}
// These binding shapes have dedicated lowering checks. Other bindings still require
// the older whole-function CFG frontier, including RangeView and carrier aliases.
fn has_dedicated_binding_path(
    file: &lang_frontend::parser::ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    observes_returned_field: bool,
) -> Result<bool, LoweringError> {
    let UnitLoanTarget::Place(place) = fact.origin() else {
        return Ok(false);
    };
    if fact.storage() != BorrowBindingStorage::BorrowedStorage || place.element().is_some() {
        return Ok(false);
    }
    let source_unit = fact.binding().source_unit();
    let parent = fact.parent();
    if let Some(source) = fact.source_loan() {
        let call = source.call();
        let initializer = fact.initializer();
        return Ok(typed.map_require_value(call).is_some_and(|descriptor| {
            descriptor.expression() == call
                && descriptor.receiver() == source.argument()
                && call.source_unit() == source_unit
                && descriptor.receiver().source_unit() == source_unit
                && descriptor.key().source_unit() == source_unit
                && initializer.source_unit() == source_unit
                && place.root().source_unit() == source_unit
                && place.is_root()
                && parent.is_none()
                && crate::ssa::borrow_result_support::ungroup(
                    file,
                    initializer.expression(),
                    fact.marker_span(),
                ) == Ok(call.expression())
        }));
    }
    if observes_returned_field
        && let Some(parent) = parent
        && parent.source_unit() == source_unit
        && fact.initializer().source_unit() == source_unit
        && let Some(ty) = typed.symbol_type(parent)
        && matches!(typed.types().get(ty), Some(UnitTypeKind::Nominal { .. }))
        && typed.symbol_type(fact.binding()) == Some(ty)
    {
        let expression = crate::ssa::borrow_result_support::ungroup(
            file,
            fact.initializer().expression(),
            fact.marker_span(),
        )?;
        let bindings = owned.borrow_results().bindings();
        // The parent already holds the returned storage. Its type may differ
        // from the entire source lease when the callee returns a projection.
        if typed.expression_type(UnitExpressionId::new(source_unit, expression)) == Some(ty)
            && branch_declaration::is_symbol(file, names, expression, parent)
            && bindings
                .binary_search_by_key(&parent, |binding| binding.binding())
                .is_ok_and(|index| {
                    let parent = &bindings[index];
                    parent.storage() == BorrowBindingStorage::BorrowedStorage
                        && parent.origin() == fact.origin()
                })
        {
            return Ok(true);
        }
    }
    if !place.is_root() {
        if parent.is_some() {
            return Ok(false);
        }
        let expression = crate::ssa::borrow_result_support::ungroup(
            file,
            fact.initializer().expression(),
            fact.marker_span(),
        )?;
        return Ok(typed
                .aggregate_projection(UnitExpressionId::new(source_unit, expression))
                .is_some_and(|projection| {
                    matches!(projection.receiver(), UnitAggregateProjectionReceiver::Expression(receiver)
                        if receiver.source_unit() == source_unit)
                        && place.fields().last() == Some(&projection.field())
                }));
    }
    let root = place.root();
    let initializer = fact.initializer();
    let source_symbol = parent.unwrap_or(root);
    if root.source_unit() == source_unit
        && source_symbol.source_unit() == source_unit
        && initializer.source_unit() == source_unit
        && (owned.formed_owned_locals().binary_search(&root).is_ok()
            || matches!(
                owned.binding_kind(root),
                Some(OwnershipBindingKind::Owned | OwnershipBindingKind::Shared)
            )
            || (parent.is_some()
                && owned.binding_kind(root) == Some(OwnershipBindingKind::Exclusive)))
    {
        let expression = crate::ssa::borrow_result_support::ungroup(
            file,
            initializer.expression(),
            fact.marker_span(),
        )?;
        let source = UnitExpressionId::new(source_unit, expression);
        // The sealed frontend fact establishes the root. The reached lowerer
        // and verifier check storage and the actual loan extent.
        if let Some(ty) = typed.symbol_type(root)
            && typed.symbol_type(source_symbol) == Some(ty)
            && typed.expression_type(source) == Some(ty)
            && file
                .ast()
                .expressions()
                .get(expression)
                .is_ok_and(|node| matches!(node.payload(), Expression::Name))
        {
            if let Some(parent) = parent {
                if matches!(
                    typed.types().get(ty),
                    Some(UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::Map
                            | IntrinsicTypeConstructor::MutableMap,
                        ..
                    })
                ) {
                    return Ok(false);
                }
                // Unit publishes these facts ordered by their source-qualified binding.
                let bindings = owned.borrow_results().bindings();
                return Ok(bindings
                    .binary_search_by_key(&parent, |binding| binding.binding())
                    .is_ok_and(|index| {
                        let parent = &bindings[index];
                        parent.storage() == BorrowBindingStorage::BorrowedStorage
                            && parent.origin() == fact.origin()
                    }));
            }
            return Ok(true);
        }
    }
    if parent.is_some() {
        return Ok(false);
    }
    Ok(owned.map_iterations().iter().any(|plan| {
        let statement = plan.descriptor().statement();
        statement.source_unit() == source_unit
            && plan.source() == Some(fact.origin())
            && typed.map_iteration(statement).is_some()
    }))
}
fn scope_has_binding(
    file: &lang_frontend::parser::ParsedFile,
    scope: StatementId,
    marker: Span,
) -> bool {
    file.ast().statements().get(scope).is_ok_and(|node| {
        matches!(node.payload(), Statement::Block { elements } | Statement::ControlBody { elements } if elements.iter().any(|statement| {
            local_if::binding_marker(file, *statement) == Some(marker)
        }))
    })
}
#[derive(Default)]
struct ScopeIndexes<'facts> {
    branch_children: std::cell::OnceCell<branch_child::Index<'facts>>,
    named_branches: branch_child_named::Authorities,
    derived_breaks: std::collections::HashMap<UnitSymbolId, Option<derived_break::Control>>,
    prefixes: std::cell::OnceCell<range_prefix::CallPrefixes<'facts>>,
    ends: std::cell::OnceCell<lexical_end::LexicalEnds>,
    markers: std::cell::OnceCell<lexical_marker::LexicalMarkers>,
    fatal_bodies: fatal_range_arm::Bodies,
    fresh_list_borrows: std::cell::OnceCell<
        std::collections::HashMap<
            UnitSymbolId,
            &'facts lang_frontend::ownership_checking::UnitIterationOwnershipPlan,
        >,
    >,
}
fn validate_binding<'facts>(
    file: &lang_frontend::parser::ParsedFile,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &'facts dyn UnitPreflightFacts,
    fact: &BorrowBindingFact<UnitExpressionId, UnitSymbolId, UnitLoanTarget>,
    mut allowed_controls: Option<std::collections::BTreeSet<usize>>,
    observer_loops: &std::collections::BTreeSet<usize>,
    scope_indexes: Option<&ScopeIndexes<'facts>>,
) -> Result<(), LoweringError> {
    if file.source_id() != fact.marker_span().source_id() {
        return Err(lowering_error(
            LoweringErrorKind::MissingFact,
            fact.marker_span(),
        ));
    }
    #[cfg(test)]
    prefix_scan_work::visit(0);
    let rows = owned.borrow_results().range_uses();
    let standalone;
    let calls = if let Some(indexes) = scope_indexes {
        indexes
            .prefixes
            .get_or_init(|| range_prefix::CallPrefixes::build(rows))
            .matching(fact.binding().source_unit(), fact.origin())
    } else {
        standalone = range_prefix::walk_matching(rows, fact.binding().source_unit(), fact.origin());
        &standalone
    };
    let prefixes = calls
        .iter()
        .filter_map(|call| {
            file.ast()
                .expressions()
                .get(call.expression())
                .ok()
                .map(|node| node.span())
        })
        .collect::<Vec<_>>();
    let bindings = owned.borrow_results().bindings();
    let ends_at = |binding: UnitSymbolId, scope| {
        #[cfg(test)]
        lexical_end_work::visit(0);
        let expected_end =
            UnitDropPoint::AfterStatement(UnitStatementId::new(binding.source_unit(), scope));
        let ends = owned.borrow_results().ends();
        let matches = if let Some(indexes) = scope_indexes {
            indexes
                .ends
                .get_or_init(|| lexical_end::LexicalEnds::build(ends))
                .ends_at(binding, expected_end)
        } else {
            lexical_end::walk_ends_at(ends, binding, expected_end)
        };
        #[cfg(test)]
        if matches {
            lexical_end_work::visit(2);
        }
        matches
    };
    let binding_at_marker = |marker| {
        #[cfg(test)]
        marker_scope_work::visit(0);
        let found = if let Some(indexes) = scope_indexes {
            indexes
                .markers
                .get_or_init(|| lexical_marker::LexicalMarkers::build(bindings))
                .ordinal(marker)
                .and_then(|ordinal| bindings.get(ordinal))
        } else {
            lexical_marker::walk_matching(bindings, marker)
        };
        #[cfg(test)]
        if found.is_some() {
            marker_scope_work::visit(2);
        }
        found
    };
    let scope_member = |marker, scope, metadata| {
        let Some(other) = binding_at_marker(marker) else {
            return false;
        };
        if other.origin() != fact.origin() || !ends_at(other.binding(), scope) {
            return false;
        }
        match other.storage() {
            BorrowBindingStorage::NewRangeDescriptor => other.source_loan().is_some(),
            BorrowBindingStorage::BorrowedCarrierMetadata if metadata => {
                is_local_range_binding(file, names, typed, owned, other)
                    && other.parent().is_some_and(|parent| {
                        bindings
                            .binary_search_by_key(&parent, |binding| binding.binding())
                            .is_ok_and(|index| {
                                let parent = &bindings[index];
                                parent.source_loan().is_some()
                                    && parent.marker_span().end() <= other.marker_span().start()
                                    && local_if::metadata::enclosing_scopes(file, scope).any(
                                        |block| {
                                            scope_has_binding(file, block, parent.marker_span())
                                                && ends_at(parent.binding(), block)
                                        },
                                    )
                            })
                    })
            }
            _ => false,
        }
    };
    let scope = crate::ssa::borrow_result_support::range_scope(
        file,
        fact.marker_span(),
        |marker, scope| scope_member(marker, scope, false),
    );
    if let (Some(scope), Some(indexes), Some(allowed)) =
        (scope, scope_indexes, &mut allowed_controls)
        && let Some(control) = branch_child::candidate(file, scope)
        && let Some(control) = branch_child::admitted(
            file,
            names,
            typed,
            indexes
                .branch_children
                .get_or_init(|| branch_child::Index::build(names, owned)),
            fact,
            (scope, control),
            None,
        )
    {
        allowed.insert(control.index());
    }
    branch_child_named::allow(scope_indexes, fact.binding(), &mut allowed_controls);
    derived_break::allow(scope_indexes, fact.binding(), &mut allowed_controls);
    loop_observers::allow((
        file,
        names,
        typed,
        owned,
        fact,
        scope,
        scope_indexes,
        &mut allowed_controls,
    ));
    if let (Some(scope), Some(indexes), Some(allowed)) =
        (scope, scope_indexes, &mut allowed_controls)
        && let Some(control) =
            fatal_range_arm::admit(file, names, typed, fact, scope, &indexes.fatal_bodies)
    {
        allowed.insert(control.index());
    }
    let builtin = |expression| match typed
        .expression_type(UnitExpressionId::new(
            fact.binding().source_unit(),
            expression,
        ))
        .and_then(|ty| typed.types().get(ty))
    {
        Some(UnitTypeKind::Builtin(builtin)) => Some(*builtin),
        _ => None,
    };
    let readonly_call = |call: &UnitCallDescriptor| {
        let mode_allowed = |mode, ty| {
            mode == ParameterMode::Borrow
                || (mode == ParameterMode::Value
                    && typed.copyability(ty) == lang_frontend::type_checking::Copyability::Copyable)
        };
        !call.aborts()
            && !matches!(call.target(), UnitCallTarget::FunctionValue)
            && call.arguments().iter().all(|argument| {
                !argument.crosses_thread()
                    && mode_allowed(argument.mode(), argument.parameter_type())
            })
            && call
                .receiver()
                .is_none_or(|receiver| mode_allowed(receiver.mode(), receiver.ty()))
    };
    let call_allowed = |expression, access| {
        typed
            .call(UnitExpressionId::new(
                fact.binding().source_unit(),
                expression,
            ))
            .is_some_and(|call| {
                call.result_source() == CallableResultSource::Owned
                    && (access == CallAccess::OwnedResult || readonly_call(call))
            })
    };
    if let Some(allowed) = &mut allowed_controls
        && matches!(
            fact.storage(),
            BorrowBindingStorage::NewRangeDescriptor
                | BorrowBindingStorage::BorrowedCarrierMetadata
        )
    {
        // Both the alias and its descriptor must admit the branch inside the alias's block.
        let metadata_markers = scope
            .is_none()
            .then_some(fact.marker_span())
            .into_iter()
            .chain(bindings.iter().filter_map(|child| {
                (child.storage() == BorrowBindingStorage::BorrowedCarrierMetadata
                    && child.parent() == Some(fact.binding()))
                .then_some(child.marker_span())
            }));
        let mut metadata_scopes = std::collections::BTreeSet::new();
        for marker in metadata_markers {
            if let Some(scope) = local_if::metadata::scope(file, marker, |marker, scope| {
                scope_member(marker, scope, true)
            }) && metadata_scopes.insert(scope.index())
            {
                local_if::metadata::normal_controls(
                    file,
                    scope,
                    &builtin,
                    &|id| call_allowed(id, CallAccess::ReadOnly),
                    |block, marker| {
                        let Some(other) = binding_at_marker(marker) else {
                            return false;
                        };
                        match other.storage() {
                            BorrowBindingStorage::BorrowedCarrierMetadata => block == scope,
                            BorrowBindingStorage::NewRangeDescriptor => {
                                other.origin() == fact.origin()
                                    && ends_at(other.binding(), block)
                                    && bindings.iter().any(|child| {
                                        child.storage()
                                            == BorrowBindingStorage::BorrowedCarrierMetadata
                                            && child.parent() == Some(other.binding())
                                            && scope_has_binding(file, scope, child.marker_span())
                                    })
                                    && is_local_range_binding(file, names, typed, owned, other)
                                    && other.source_loan().is_some_and(|source| {
                                        typed.call(source.call()).is_some_and(&readonly_call)
                                            && owned.loans().iter().any(|loan| {
                                                loan.call() == source.call()
                                                    && loan.argument() == source.argument()
                                                    && loan.target() == other.origin()
                                            })
                                            && local_if::metadata::readonly_initializer(
                                                file,
                                                source.call().expression(),
                                                &builtin,
                                                &|id| call_allowed(id, CallAccess::ReadOnly),
                                            )
                                    })
                            }
                            BorrowBindingStorage::BorrowedStorage => false,
                        }
                    },
                    allowed,
                );
            }
        }
        local_if::return_controls(
            file,
            fact.marker_span(),
            &builtin,
            &|id| call_allowed(id, CallAccess::ReadOnly),
            |returned| {
                let point = UnitDropPoint::ControlTransfer(UnitExpressionId::new(
                    fact.binding().source_unit(),
                    returned,
                ));
                owned
                    .borrow_results()
                    .ends()
                    .iter()
                    .any(|end| end.binding() == fact.binding() && end.point() == point)
            },
            allowed,
        );
    }
    let invariant = crate::ssa::borrow_result_support::invariant_while::admitted(
        file, names, typed, owned, fact,
    );
    if let Some(statement) = invariant
        && let Some(tail) =
            crate::ssa::borrow_result_support::invariant_while::conditional_jump(file, statement)
        && let Some(allowed) = &mut allowed_controls
    {
        allowed.insert(tail.control.index());
    }
    if let Some(statement) = invariant
        && let Some(returned) =
            crate::ssa::borrow_result_support::invariant_while::tail_return(file, statement)
        && let Some(allowed) = &mut allowed_controls
    {
        allowed.insert(returned.index());
    }
    let branch_no_carry =
        crate::ssa::borrow_result_support::branch_no_carry::admitted(file, owned, fact);
    if let Some((_, control)) = branch_no_carry {
        allowed_controls
            .get_or_insert_with(Default::default)
            .insert(control.index());
        for tail in owned.no_carry_break_branches().iter().filter(|b| {
            owned.owns_no_carry_break_branch(b)
                && b.pair().branch().expression() == control
                && b.pair().branch().source_unit() == fact.binding().source_unit()
        }) {
            allowed_controls
                .get_or_insert_with(Default::default)
                .insert(tail.break_expression().expression().index());
        }
        for prefix in owned.no_carry_break_prefixes().iter().filter(|p| {
            owned.owns_no_carry_break_prefix(p)
                && p.pair().pair().branch().expression() == control
                && p.prefix().source_unit() == fact.binding().source_unit()
        }) {
            allowed_controls
                .get_or_insert_with(Default::default)
                .insert(prefix.prefix().expression().index());
        }
        for cb in
            crate::ssa::borrow_result_support::branch_no_carry::counter_breaks(owned).filter(|b| {
                crate::ssa::borrow_result_support::branch_no_carry::owns_counter_break(owned, b)
                    && b.counter().pair().branch().expression() == control
                    && b.counter().pair().branch().source_unit() == fact.binding().source_unit()
            })
        {
            let allowed = allowed_controls.get_or_insert_with(Default::default);
            allowed.insert(cb.break_control().expression().index());
            allowed.insert(cb.break_expression().expression().index());
            allowed.insert(cb.counter().condition().expression().index());
            allowed.insert(cb.counter().decrement().expression().index());
        }
        for prefix in owned.no_carry_prefix_counter_breaks().iter().filter(|p| {
            owned.owns_no_carry_prefix_counter_break(p)
                && p.counter_break().counter().pair().branch().expression() == control
                && p.prefix().source_unit() == fact.binding().source_unit()
        }) {
            allowed_controls
                .get_or_insert_with(Default::default)
                .insert(prefix.prefix().expression().index());
        }
        // Only the separately owned bounded fact admits its exact guard/update.
        // Other binary expressions retain the ordinary borrow-binding frontier.
        for counter in owned.no_carry_counter_branches().iter().filter(|c| {
            owned.owns_no_carry_counter_branch(c)
                && c.pair().branch().expression() == control
                && c.pair().branch().source_unit() == fact.binding().source_unit()
        }) {
            let allowed = allowed_controls.get_or_insert_with(Default::default);
            allowed.insert(counter.condition().expression().index());
            allowed.insert(counter.decrement().expression().index());
        }
    }
    #[cfg(any(
        feature = "two-source-unit",
        all(test, feature = "e2-two-source-test-support")
    ))]
    let experimental = crate::ssa::two_source_binding::admitted(file, owned, fact);
    #[cfg(any(
        feature = "two-source-unit",
        all(test, feature = "e2-two-source-test-support")
    ))]
    if let Some((controls, _)) = experimental {
        allowed_controls
            .get_or_insert_with(Default::default)
            .extend(controls.map(|id| id.index()));
    }
    let no_carry = crate::ssa::borrow_result_support::no_carry::admitted(file, owned, fact);
    let no_carry_siblings =
        crate::ssa::borrow_result_support::no_carry::siblings(file, owned, fact);
    let closed_whiles =
        crate::ssa::borrow_result_support::closed_while::following(file, typed, owned, fact);
    let fresh = scope_indexes
        .and_then(|indexes| {
            indexes
                .fresh_list_borrows
                .get_or_init(|| owned.fresh_list_body_borrows())
                .get(&fact.binding())
        })
        .filter(|plan| {
            plan.permits_fresh_local_borrow(fact.binding(), fact.initializer(), fact.origin())
        });
    if let Some(guard) = fresh.and_then(|plan| {
        plan.fresh_local_borrow_guard(fact.binding(), fact.initializer(), fact.origin())
    }) && guard.source_unit() == fact.binding().source_unit()
    {
        allowed_controls
            .get_or_insert_with(Default::default)
            .insert(guard.expression().index());
    }
    // A terminal is eligible only with the same sealed binding and two distinct Move sites.
    if let Some((jump, early, tail)) = fresh.and_then(|plan| {
        plan.fresh_local_borrow_terminal(fact.binding(), fact.initializer(), fact.origin())
    }) && early != tail
        && [jump, early, tail].into_iter().all(|id| id.source_unit() == fact.binding().source_unit())
    {
        allowed_controls.get_or_insert_with(Default::default).insert(jump.expression().index());
    }
    crate::ssa::borrow_result_support::binding(
        file,
        fact.marker_span(),
        fact.storage()
            == lang_frontend::ownership_checking::BorrowBindingStorage::NewRangeDescriptor,
        &prefixes,
        allowed_controls.as_ref(),
        scope,
        builtin,
        call_allowed,
        |statement| {
            #[cfg(any(
                feature = "two-source-unit",
                all(test, feature = "e2-two-source-test-support")
            ))]
            if experimental.is_some_and(|(_, approved)| approved == statement) {
                return true;
            }
            if observer_loops.contains(&statement.index())
                || closed_whiles.contains(&statement)
                || invariant == Some(statement)
                || no_carry == Some(statement)
                || branch_no_carry.is_some_and(|(s, _)| s == statement)
                || no_carry_siblings.contains(&statement)
            {
                return true;
            }
            let statement = UnitStatementId::new(fact.binding().source_unit(), statement);
            if fresh.is_some_and(|plan| plan.descriptor().statement() == statement) {
                return true;
            }
            owned.map_iterations().iter().any(|plan| {
                plan.descriptor().statement() == statement && plan.source() == Some(fact.origin())
            })
        },
    )?;
    if !matches!(fact.origin(), UnitLoanTarget::Place(place) if place.element().is_none()) {
        return Err(lowering_error(
            LoweringErrorKind::UnsupportedNode,
            fact.marker_span(),
        ));
    }
    Ok(())
}

impl UnitExpressionLowerer<'_> {
    pub(in crate::ssa) fn lower_result_binding(
        &mut self,
        symbol: UnitSymbolId,
        initializer: ExpressionId,
        span: Span,
    ) -> Result<LoweredValue, LoweringError> {
        let id = UnitExpressionId::new(self.source_unit, initializer);
        let fact = self
            .owned
            .borrow_results()
            .bindings()
            .iter()
            .find(|fact| fact.binding() == symbol && fact.initializer() == id)
            .ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, span))?;
        // Only direct root Borrow parameter aliases remain here (SPEC-0393).
        let origin = match fact.origin() {
            UnitLoanTarget::Place(origin)
                if fact.storage() == BorrowBindingStorage::BorrowedStorage
                    && fact.source_loan().is_none()
                    && fact.parent().is_none()
                    && origin.is_root() =>
            {
                origin
            }
            _ => {
                // Preserve the legacy diagnostic for shapes that cannot lower on this route.
                validate_binding(
                    self.parsed,
                    self.names,
                    self.typed,
                    self.owned,
                    fact,
                    None,
                    &Default::default(),
                    None,
                )?;
                return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
            }
        };
        if self.direct_name_symbol(initializer, span)? != Some(origin.root()) {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let Some(source) = self.borrow_bindings.get(&origin.root()).copied() else {
            return Err(lowering_error(LoweringErrorKind::UnsupportedNode, span));
        };
        let ty = EntityType::Loan {
            kind: LoanKind::Shared,
            target: self.expression_ssa_type(initializer, span)?,
        };
        if self
            .function
            .entity(EntityId::Loan(source))
            .map(|data| data.ty)
            != Some(ty)
        {
            return Err(lowering_error(LoweringErrorKind::MissingFact, span));
        }
        let (_, results) = self
            .function
            .append_instruction(
                self.block,
                Operation::SharedReborrow { source },
                vec![ty],
                Origin::Source(span),
            )
            .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        let EntityId::Loan(loan) = results[0] else {
            return Err(lowering_error(LoweringErrorKind::InvalidModel, span));
        };
        self.borrow_bindings.insert(symbol, loan);
        Ok(LoweredValue::Unit)
    }

    pub(in crate::ssa) fn end_result_bindings(
        &mut self,
        point: UnitDropPoint,
    ) -> Result<(), LoweringError> {
        let ends = self
            .owned
            .borrow_results()
            .ends()
            .iter()
            .filter(|fact| fact.point() == point)
            .copied()
            .collect::<Vec<_>>();
        for fact in ends {
            let Some(loan) = self.borrow_bindings.remove(&fact.binding()) else {
                continue;
            };
            let span = self
                .function
                .entity(EntityId::Loan(loan))
                .ok_or_else(|| {
                    lowering_error(LoweringErrorKind::MissingFact, self.function.origin.span())
                })?
                .origin
                .span();
            self.function
                .append_instruction(
                    self.block,
                    Operation::BorrowEnd { loan },
                    Vec::new(),
                    Origin::Source(span),
                )
                .map_err(|_| lowering_error(LoweringErrorKind::InvalidModel, span))?;
        }
        Ok(())
    }
}
fn binding_parsed_sources<'a>(
    parsed: &[&'a ParsedFile],
) -> std::collections::HashMap<lang_frontend::source::SourceId, &'a ParsedFile> {
    let mut by_source = std::collections::HashMap::with_capacity(parsed.len());
    for &file in parsed {
        #[cfg(test)]
        parsed_source_work::visit(1);
        // Preserve the previous first-match walk, including duplicate IDs.
        by_source.entry(file.source_id()).or_insert(file);
    }
    by_source
}

#[cfg(test)]
pub(crate) fn validate_bindings(
    parsed: &[&lang_frontend::parser::ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    legacy_gate: bool,
) -> Result<(), LoweringError> {
    validate_bindings_for_ordinary(parsed, names, typed, owned, legacy_gate, false).map(drop)
}

pub(in crate::ssa) fn validate_bindings_for_ordinary(
    parsed: &[&ParsedFile],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
    owned: &dyn UnitPreflightFacts,
    legacy_gate: bool,
    allow_derived_returns: bool,
) -> Result<DerivedReturns, LoweringError> {
    let mut files_by_source = None;
    let bindings: Vec<_> = owned
        .borrow_results()
        .bindings()
        .iter()
        .map(|fact| {
            #[cfg(test)]
            parsed_source_work::visit(0);
            let file = files_by_source
                .get_or_insert_with(|| binding_parsed_sources(parsed))
                .get(&fact.marker_span().source_id())
                .copied();
            #[cfg(test)]
            if file.is_some() {
                parsed_source_work::visit(2);
            }
            let policy = file.and_then(|file| ordinary_local::policy(file, typed, owned, fact));
            (fact, file, policy)
        })
        .collect();
    // Siblings may reuse initializer proof only through the lexical disjointness walk.
    let argument_controls = bindings
        .iter()
        .filter_map(|&(fact, file, policy)| {
            if policy != Some(ordinary_local::Policy::Scoped) {
                return None;
            }
            let controls = ordinary_local::argument_returns(file?, typed, owned, fact, false)?;
            Some((fact.initializer(), controls))
        })
        .collect();
    let closed_range_joins = owned.closed_range_join_authorities();
    let alias_overwrites = owned.alias_range_replacement_controls();
    let range_loop_reuses = owned.named_range_loop_reuse_controls();
    let mut nullable = nullable_presence::Observers::new(names, typed, owned, &bindings);
    let mut scope_indexes =
        branch_child_named::prepare(ScopeIndexes::default(), parsed, names, typed, owned);
    let derived_returns = derived_break::prepare(
        &mut scope_indexes,
        parsed,
        names,
        typed,
        owned,
        allow_derived_returns,
    );
    for (fact, file, policy) in bindings {
        let file =
            file.ok_or_else(|| lowering_error(LoweringErrorKind::MissingFact, fact.marker_span()))?;
        match policy {
            Some(ordinary_local::Policy::Scoped) => {
                let (mut observers, loops) = nullable
                    .take(file, names, typed, owned, fact)
                    .unwrap_or_default();
                extend_observer_returns(file, owned, fact, &mut observers);
                let mut allowed = ordinary_local::allowed_controls(
                    file,
                    typed,
                    owned,
                    fact,
                    &argument_controls,
                    &observers,
                );
                if let Some(tail) = named_range_tail::admitted(file, names, typed, owned, fact) {
                    allowed.insert(tail.index());
                }
                validate_binding(
                    file,
                    names,
                    typed,
                    owned,
                    fact,
                    Some(allowed),
                    &loops,
                    Some(&scope_indexes),
                )?;
            }
            Some(ordinary_local::Policy::NarrowedWhen) => {
                ordinary_local::validate_narrowed_when_initializer(file, typed, owned, fact)?;
            }
            None if legacy_gate
                && !has_dedicated_binding_path(
                    file,
                    names,
                    typed,
                    owned,
                    fact,
                    nullable.uses_returned_field(fact.binding()),
                )? =>
            {
                let allowed = is_local_range_binding(file, names, typed, owned, fact).then(|| {
                    let mut allowed = ordinary_local::allowed_controls(
                        file,
                        typed,
                        owned,
                        fact,
                        &argument_controls,
                        &Default::default(),
                    );
                    allowed.extend(alias_overwrites.get(&fact.binding()).map(|control| control.expression().index()));
                    if let Some(authority) = closed_range_joins.get(&fact.binding()).copied()
                        && authority.control().source_unit() == fact.binding().source_unit()
                        && authority.terminal().is_none_or(|jump| {
                            closed_range_join::exact_terminal_arm(
                                file,
                                authority.control(),
                                jump,
                                authority.terminal_move(),
                            )
                        })
                    {
                        allowed.insert(authority.control().expression().index());
                        if let Some(jump) = authority.terminal() {
                            allowed.insert(jump.expression().index());
                        }
                    }
                    if let Some((control, transfer)) =
                        range_loop_reuses.get(&fact.binding()).copied()
                        && control.source_unit() == fact.binding().source_unit()
                        && transfer.is_none_or(|transfer| {
                            exact_range_loop_transfer_arm(file, typed, control, transfer)
                        })
                    {
                        allowed.insert(control.expression().index());
                        if let Some(NamedRangeLoopTransfer::Return(jump)) = transfer {
                            allowed.insert(jump.expression().index());
                        }
                    }
                    allowed
                });
                validate_binding(
                    file,
                    names,
                    typed,
                    owned,
                    fact,
                    allowed,
                    &Default::default(),
                    Some(&scope_indexes),
                )?;
            }
            _ => {}
        }
    }
    Ok(derived_returns)
}
