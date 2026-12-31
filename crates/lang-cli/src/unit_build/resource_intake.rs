//! Native retry policy for explicit user-source provenance.
use super::{
    CheckedUnit, SourceId, TypeEnvironment, UnitBuildError, UnitNameSnapshot, UnitTypeKind,
    check_unit_frontend_for,
};

/// Source admission for both single-file check and native commands. The sealed
/// refinement facts permit frontend completion, not native entry or SSA success.
pub(crate) fn check_single_unit_frontend<'a>(
    snapshot: &'a UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    source: SourceId,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    check_unit_frontend_for(snapshot, type_environment, ResourceIntake::Single(source))
}

#[derive(Clone, Copy)]
pub(super) enum ResourceIntake<'a> {
    Disabled,
    Single(SourceId),
    Project(&'a crate::project_build::ProjectResourceSources),
}

impl<'a> ResourceIntake<'a> {
    // This receipt is authorized by the actual user SourceId supplied by the
    // host. Neither a dependency with the same spelling nor a split-source
    // capability may grant this independent same-user lexical resource lane.
    fn allows_nullable_lexical_resource(
        self,
        view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
        row: &lang_frontend::ownership_checking::PreparedNullableLexicalResource,
    ) -> bool {
        use lang_frontend::{
            name_resolution::SymbolKind,
            type_checking::{UnitCallTarget, UnitCallableTarget},
        };

        let user = row.original().source_id();
        let authorized = match self {
            Self::Disabled => false,
            Self::Single(source) => source == user,
            Self::Project(project) => {
                project.users.as_slice() == [user]
                    && project.user_pair.is_none()
                    && project.complementary_user_triple.is_none()
                    && !project.standard.contains(&user)
            }
        };
        let unit = row.callable().source_unit();
        let names = view.names().names();
        let index = names.index();
        let typed = view.types();
        if !authorized
            || !view.callers().is_empty()
            || view.when_resource().is_some()
            || row.root().source_unit() != unit
            || row.call().source_unit() != unit
            || index
                .source_units()
                .get(unit.index())
                .is_none_or(|source| source.id() != unit || source.source_id() != user)
            || typed.symbol_type(row.root()) != Some(row.nullable_type())
            || typed.types().get(row.nullable_type())
                != Some(&UnitTypeKind::Nullable(row.resource()))
            || typed.is_resource_type(row.resource()) != Some(true)
        {
            return false;
        }
        let Some(root) = names
            .source_units()
            .get(unit.index())
            .filter(|source| source.source_unit() == unit)
            .and_then(|source| {
                source
                    .resolution()
                    .symbols()
                    .get(row.root().symbol().index())
            })
        else {
            return false;
        };
        if root.id() != row.root().symbol()
            || root.kind() != SymbolKind::ValueParameter
            || root.span() != row.original()
        {
            return false;
        }

        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments,
        }) = typed.types().get(row.resource())
        else {
            return false;
        };
        let UnitCallableTarget::Declaration(callee) = row.callee() else {
            return false;
        };
        let same_source = |decl: &lang_frontend::name_resolution::UnitDeclaration| {
            decl.source_unit() == unit && decl.name_span().source_id() == user
        };
        let mut callers = index.declarations().iter().filter(|decl| {
            same_source(decl)
                && decl.root() == row.callable().item()
                && decl.kind() == SymbolKind::Function
        });
        let Some(caller) = callers.next() else {
            return false;
        };
        arguments.is_empty()
            && callers.next().is_none()
            && caller.id() != callee
            && index
                .declarations()
                .get(declaration.index())
                .is_some_and(|decl| {
                    decl.id() == *declaration
                        && same_source(decl)
                        && decl.kind() == SymbolKind::Classifier
                })
            && index
                .declarations()
                .get(callee.index())
                .is_some_and(|decl| {
                    decl.id() == callee && same_source(decl) && decl.kind() == SymbolKind::Function
                })
            && typed.call(row.call()).is_some_and(|call| {
                call.expression() == row.call()
                    && call.target() == UnitCallTarget::Declaration(callee)
            })
    }

    pub(super) fn allows_partial_display_retry(self) -> bool {
        match self {
            Self::Disabled => false,
            Self::Single(_) => true,
            Self::Project(project) => {
                project.complementary_user_triple.is_none() && project.guarded_user_quad.is_none()
            }
        }
    }

    pub(super) fn allows_loop(
        self,
        view: &lang_frontend::ownership_checking::PreparedLoopResourceRefineView<'_, '_>,
    ) -> bool {
        let Self::Project(project) = self else {
            return matches!(self, Self::Single(_));
        };
        let Some(production_roots) = &project.production_loop_roots else {
            return false;
        };
        // Only the exact one-row ordinary loop receipt may cross this host
        // boundary. Keep owner and consuming helper in the loop's own root
        // source; the selected production entry may call it from another file.
        let mut callers = view.callers().values();
        let Some(proof) = callers.next() else {
            return false;
        };
        let source = proof.original().source_id();
        if callers.next().is_some() || !production_roots.contains(&source) {
            return false;
        }
        let index = view.names().names().index();
        let unit = proof.callable().source_unit();
        let Some(UnitTypeKind::Nominal { declaration, .. }) =
            view.types().types().get(proof.resource())
        else {
            return false;
        };
        index
            .source_units()
            .get(unit.index())
            .is_some_and(|row| row.id() == unit && row.source_id() == source)
            && [*declaration, proof.callee()].into_iter().all(|id| {
                index
                    .declarations()
                    .iter()
                    .any(|row| row.id() == id && row.source_unit() == unit)
            })
    }

    pub(super) fn factory_sources(self) -> Option<([SourceId; 2], &'a [SourceId])> {
        let Self::Project(project) = self else {
            return None;
        };
        let pair = project.user_pair?;
        let roots = project.production_loop_roots.as_ref()?;
        if pair[0] == pair[1]
            || project.users.len() != 2
            || roots.len() != 2
            || project.complementary_user_triple.is_some()
            || project.guarded_user_quad.is_some()
            || !pair.iter().all(|id| {
                project.users.contains(id) && roots.contains(id) && !project.standard.contains(id)
            })
        {
            return None;
        }
        Some((pair, &project.standard))
    }

    pub(super) fn allows(
        self,
        view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    ) -> bool {
        // No factory receipt may use a Single, dependency, private-test or
        // mismatched Project source capability. Existing complementary host
        // checks still run after this additional exact source guard.
        for (caller_item, proof) in view.callers() {
            let Some(factory) = proof.factory_acquisition() else {
                return false;
            };
            if let Some((call, declaration)) = factory {
                let Some((pair, standard)) = self.factory_sources() else {
                    return false;
                };
                let Some(issued) = proof.project_factory_sources() else {
                    return false;
                };
                let names = view.names().names();
                let index = names.index();
                let caller = caller_item.source_unit();
                let root = proof.root();
                let Some(binding) = names
                    .source_units()
                    .get(caller.index())
                    .filter(|unit| unit.source_unit() == caller && root.source_unit() == caller)
                    .and_then(|unit| unit.resolution().symbols().get(root.symbol().index()))
                    .filter(|symbol| {
                        symbol.id() == root.symbol()
                            && symbol.kind() == lang_frontend::name_resolution::SymbolKind::Variable
                            && !symbol.is_synthetic()
                    })
                else {
                    return false;
                };
                let Some(sibling) = index
                    .declarations()
                    .get(declaration.index())
                    .filter(|row| row.id() == declaration)
                else {
                    return false;
                };
                let other = sibling.name_span().source_id();
                let body = binding.span().source_id();
                if issued != pair
                    || body == other
                    || !pair.contains(&body)
                    || !pair.contains(&other)
                    || view.callers().len() != 1
                    || call.source_unit() != caller
                    || index.source_units().get(caller.index()).is_none_or(|unit| {
                        unit.id() != caller
                            || unit.source_id() != body
                            || unit.project_name().is_some()
                    })
                    || index
                        .source_units()
                        .get(sibling.source_unit().index())
                        .is_none_or(|unit| {
                            unit.id() != sibling.source_unit()
                                || unit.source_id() != other
                                || unit.project_name().is_some()
                        })
                    || view.inputs().len() != 2 + standard.len()
                    || !view.inputs().iter().all(|input| {
                        pair.contains(&input.source_id()) || standard.contains(&input.source_id())
                    })
                    || !view.types().call(call).is_some_and(|row| {
                        row.target()
                            == lang_frontend::type_checking::UnitCallTarget::Declaration(
                                declaration,
                            )
                    })
                {
                    return false;
                }
            }
        }
        // A quad is not a general Project resource permit; no old host
        // permit may carry the new guarded third column.
        if let Self::Project(project) = self
            && let Some(quad) = project.guarded_user_quad
        {
            return guarded_quad_allows(project, quad, view);
        }
        if view.callers().values().any(|proof| {
            proof
                .guarded_complementary()
                .is_some_and(|row| row.third_sibling().is_some())
        }) {
            return false;
        }
        if let Some(row) = view.nullable_lexical_resource() {
            return self.allows_nullable_lexical_resource(view, row);
        }
        let Self::Project(project) = self else {
            return matches!(self, Self::Single(_))
                && !view.callers().values().any(|proof| {
                    proof.complementary_peer_drops().is_some()
                        || proof.guarded_complementary().is_some()
                });
        };
        // The dedicated three-source capability is not an ordinary resource,
        // Result, display, or loop admission. A validated view with any other
        // receipt shape stays outside this gate.
        if project.complementary_user_triple.is_some()
            && !view.callers().values().any(|proof| {
                proof
                    .additional_column()
                    .is_some_and(|column| column.consumes_on_opposite_arm())
            })
        {
            return false;
        }
        if let Some(row) = view.when_resource() {
            let Some(UnitTypeKind::Nominal { declaration, .. }) =
                view.types().types().get(row.resource())
            else {
                return false;
            };
            let names = view.names().names();
            let index = names.index();
            let caller = row.callable().source_unit();
            let user = row.original().source_id();
            if !view.callers().is_empty()
                || project.users.as_slice() != [user]
                || index
                    .source_units()
                    .get(caller.index())
                    .is_none_or(|unit| unit.id() != caller || unit.source_id() != user)
            {
                return false;
            }
            let Some(owner) = index
                .declarations()
                .get(declaration.index())
                .filter(|decl| decl.id() == *declaration)
            else {
                return false;
            };
            if owner.source_unit() == caller {
                // Existing same-user enum rule.
                return true;
            }
            // Cross-source only for the bounded local Result receipt and
            // the exact host-authorized declaration AND its registry SourceId.
            // Logical path/name spellings, even identical ones, grant nothing.
            let owner_unit = owner.source_unit();
            return row.ordered_preceding().next().is_none()
                && names.builtin_result_declaration() == Some(*declaration)
                && index
                    .source_units()
                    .get(owner_unit.index())
                    .is_some_and(|unit| {
                        unit.id() == owner_unit
                            && Some(unit.source_id()) == project.builtin_result
                            && owner.name_span().source_id() == unit.source_id()
                    })
                && (row.result_test().is_some()
                    || row.bound_test().is_some()
                    || (row.has_lexical_callable_take()
                        && project.user_pair.is_none()
                        && !project.standard.contains(&user)
                        && project.builtin_result.is_some_and(|source| {
                            source != user && project.standard.contains(&source)
                        })
                        && row.root().source_unit() == caller
                        && row.control().source_unit() == caller
                        && row.payload().source_unit() == caller
                        && row.continuation().source_unit() == caller)
                    || joined_active_err(view, row, caller, user));
        }
        let mut callers = view.callers().iter();
        let Some((caller, proof)) = callers.next() else {
            return false;
        };
        if callers.next().is_some() {
            return false;
        }
        let index = view.names().names().index();
        let source = |unit: lang_frontend::name_resolution::SourceUnitId| {
            index
                .source_units()
                .get(unit.index())
                .filter(|row| row.id() == unit)
                .map(|row| row.source_id())
        };
        let declared_in = |declaration| {
            index
                .declarations()
                .iter()
                .find(|row| row.id() == declaration)
                .and_then(|row| source(row.source_unit()))
        };
        let Some(UnitTypeKind::Nominal { declaration, .. }) =
            view.types().types().get(proof.resource())
        else {
            return false;
        };
        let (Some(owner), Some(body), Some(callee)) = (
            declared_in(*declaration),
            source(caller.source_unit()),
            match proof.callee() {
                lang_frontend::type_checking::UnitCallableTarget::Declaration(declaration) => {
                    declared_in(declaration)
                }
                lang_frontend::type_checking::UnitCallableTarget::Symbol(symbol) => {
                    source(symbol.source_unit())
                }
            },
        ) else {
            return false;
        };
        if proof.guarded_complementary().is_some()
            && !proof
                .additional_column()
                .is_some_and(|column| column.consumes_on_opposite_arm())
        {
            return false;
        }
        if let Some(column) = proof.additional_column() {
            if column.consumes_on_opposite_arm() {
                use lang_frontend::{
                    ownership_checking::{OwnershipDeferredReason, UnitDropPoint, UnitDropTarget},
                    type_checking::UnitCallableTarget,
                };

                let unit = caller.source_unit();
                let markers = view.ownership().deferred();
                let (
                    UnitCallableTarget::Declaration(_),
                    UnitCallableTarget::Declaration(secondary),
                ) = (proof.callee(), column.callee())
                else {
                    return false;
                };
                // The prepared view binds each call expression to its typed
                // declaration and its actual arm. Keep the existing one/two
                // source gate, or authenticate exactly two distinct sibling
                // declarations against the dedicated production triple.
                // The resource and control provenance stays with the caller.
                let split_siblings = declared_in(secondary).is_some_and(|second| {
                    body != callee
                        && body != second
                        && callee != second
                        && project.complementary_user_triple.is_some_and(|sources| {
                            sources.contains(&body)
                                && sources.contains(&callee)
                                && sources.contains(&second)
                        })
                });
                let mixed_siblings = declared_in(secondary).is_some_and(|second| {
                    // Exactly one of the two selected declarations is local
                    // to the caller. The other must be the sole registered
                    // sibling production source, not a dependency or test.
                    let sibling = match (callee == body, second == body) {
                        (true, false) => second,
                        (false, true) => callee,
                        _ => return false,
                    };
                    project.complementary_user_triple.is_none()
                        && project
                            .user_pair
                            .is_some_and(|pair| pair.contains(&body) && pair.contains(&sibling))
                        && project.users.len() == 2
                        && project.users.contains(&body)
                        && project.users.contains(&sibling)
                        && project.production_loop_roots.as_ref().is_some_and(|roots| {
                            roots.len() == 2 && roots.contains(&body) && roots.contains(&sibling)
                        })
                });
                let admitted_sources = split_siblings
                    || mixed_siblings
                    || project.production_loop_roots.as_ref().is_some_and(|roots| {
                        if callee == body {
                            project.users.as_slice() == [body]
                                && roots.as_slice() == [body]
                                && declared_in(secondary) == Some(body)
                        } else {
                            declared_in(secondary) == Some(callee)
                                && project.user_pair.is_some_and(|pair| {
                                    pair.contains(&body) && pair.contains(&callee)
                                })
                                && project.users.len() == 2
                                && project.users.contains(&body)
                                && project.users.contains(&callee)
                                && roots.len() == 2
                                && roots.contains(&body)
                                && roots.contains(&callee)
                        }
                    });
                let guarded_sources = if let Some(guarded) = proof.guarded_complementary() {
                    let [first, sentinel, last] = guarded.roots();
                    let [outer_condition, inner_condition] = guarded.conditions();
                    let [outer_selector, inner_selector] = guarded.selectors();
                    split_siblings
                        && project.users.is_empty()
                        && project.user_pair.is_none()
                        && project.production_loop_roots.is_none()
                        && project.complementary_user_triple.is_some_and(|sources| {
                            sources
                                .iter()
                                .all(|source| !project.standard.contains(source))
                        })
                        && [first, last] == [proof.root(), column.root()]
                        && sentinel != first
                        && sentinel != last
                        && proof
                            .ordinary()
                            .is_some_and(|row| row.target() == UnitDropTarget::Named(sentinel))
                        && proof.complementary_peer_drops().is_none()
                        && proof.absent_arm() == 0
                        && guarded.outer() != proof.control()
                        && outer_condition != inner_condition
                        && outer_selector != inner_selector
                        && [first, sentinel, last, outer_selector, inner_selector]
                            .iter()
                            .all(|symbol| symbol.source_unit() == unit)
                        && [
                            guarded.outer(),
                            outer_condition,
                            inner_condition,
                            guarded.output(),
                        ]
                        .into_iter()
                        .chain(guarded.formations())
                        .all(|id| id.source_unit() == unit)
                        && markers.len() == 2
                        && [guarded.outer(), proof.control()].iter().all(|control| {
                            markers
                                .iter()
                                .filter(|marker| {
                                    marker.expression() == *control
                                        && marker.reason()
                                            == OwnershipDeferredReason::ResourceLifetime
                                })
                                .count()
                                == 1
                        })
                } else {
                    matches!(markers, [marker] if marker.expression() == proof.control()
                        && marker.reason() == OwnershipDeferredReason::ResourceLifetime)
                };
                return admitted_sources
                    && guarded_sources
                    && owner == body
                    && column.resource() == proof.resource()
                    && column.separate_split().is_none()
                    && proof.propagation().is_none()
                    && column.propagation().is_none()
                    && proof.early_exit().is_none()
                    && proof.nested_reinit().is_none()
                    && proof.second_close_error_drop().is_none()
                    && proof.absent_arm() < 2
                    && column.rank() == 0
                    && proof.root() != column.root()
                    && proof.root().source_unit() == unit
                    && column.root().source_unit() == unit
                    && proof.call() != column.call()
                    && [
                        proof.control(),
                        proof.call(),
                        column.call(),
                        proof.returned(),
                    ]
                    .into_iter()
                    .all(|id| id.source_unit() == unit)
                    // The validated receipt already equates both origin source IDs.
                    && column.origin().source_id() == body
                    && {
                        let valid_peer = |row: lang_frontend::ownership_checking::UnitDropFact| {
                            matches!(row.target(), UnitDropTarget::Named(peer)
                                if peer.source_unit() == unit && peer != proof.root()
                                    && peer != column.root())
                                && row.point() == UnitDropPoint::ControlTransfer(proof.returned())
                                && row.value_origin().source_id() == body
                                && !row.is_conditional_temporary()
                        };
                        proof.ordinary().is_some_and(valid_peer)
                            || (split_siblings && proof.complementary_peer_drops().is_some_and(|rows| {
                                // Exactly the two- or three-peer complementary receipts.
                                // The prepared view owns lexical/generation proof; the host
                                // authenticates every distinct actual source-qualified row.
                                matches!(rows.len(), 2 | 3)
                                    && rows.iter().copied().enumerate().all(|(index, row)| {
                                        valid_peer(row)
                                            && rows[..index].iter().all(|earlier| {
                                                earlier.target() != row.target()
                                                    && earlier.value_origin() != row.value_origin()
                                            })
                                    })
                            }))
                    };
            }
            // Distinct from SPEC-0612's single-column route; never pass a
            // two-column receipt to its kernel as if it had one column.
            // The validated view already checked both acquisition and
            // transfer rows against actual drops. Recheck host provenance.
            use lang_frontend::type_checking::{ParameterMode, UnitCallableTarget};
            let (Some((second, 0)), Some(a), Some(b), UnitCallableTarget::Symbol(member)) = (
                column.separate_split(),
                proof.propagation(),
                column.propagation(),
                column.callee(),
            ) else {
                return false;
            };
            let unit = caller.source_unit();
            let controls = [proof.control(), second];
            let markers = view.ownership().deferred();
            let Some(nominal) = view
                .types()
                .signatures()
                .declaration(*declaration)
                .and_then(|item| item.nominal())
            else {
                return false;
            };
            let mut definitions = nominal
                .members()
                .iter()
                .filter(|m| m.target() == proof.callee());
            let Some(method) = definitions.next() else {
                return false;
            };
            return project.users.contains(&body)
                && owner != body
                && (project.standard.contains(&owner)
                    || project
                        .user_pair
                        .is_some_and(|pair| pair.contains(&owner) && pair.contains(&body)))
                && callee == owner
                && source(member.source_unit()) == Some(owner)
                && proof.callee() == column.callee()
                && definitions.next().is_none()
                && method.has_body()
                && method.parameters().is_empty()
                && method.receiver().is_some_and(|r| {
                    r.ty() == proof.resource() && r.mode() == ParameterMode::Value
                })
                && column.resource() == proof.resource()
                && column.origin().source_id() == body
                && proof.root() != column.root()
                && proof.root().source_unit() == unit
                && column.root().source_unit() == unit
                && proof.absent_arm() == 0
                && column.rank() == 0
                && match (proof.ordinary(), proof.second_close_error_drop()) {
                    (None, None) => false,
                    (Some(normal), Some(error)) => {
                        use lang_frontend::ownership_checking::{UnitDropPoint, UnitDropTarget};
                        matches!(normal.target(), UnitDropTarget::Named(peer)
                            if peer.source_unit() == unit && peer != proof.root()
                                && peer != column.root())
                            && normal.point() == UnitDropPoint::ControlTransfer(proof.returned())
                            && error.point() == UnitDropPoint::ControlTransfer(b)
                            && normal.target() == error.target()
                            && normal.value_origin() == error.value_origin()
                            && normal.value_origin().source_id() == body
                            && !normal.is_conditional_temporary()
                            && !error.is_conditional_temporary()
                    }
                    _ => false,
                }
                && proof.early_exit().is_none()
                && proof.nested_reinit().is_none()
                && a != b
                && proof.call() != column.call()
                && controls[0] != controls[1]
                && [proof.call(), column.call(), a, b, proof.returned()]
                    .iter()
                    .all(|id| id.source_unit() == unit)
                && markers.len() == 2
                && controls.into_iter().all(|id| {
                    id.source_unit() == unit && markers.iter().any(|row| row.expression() == id)
                });
        }
        if project.standard.contains(&owner) {
            // A standard resource can cross the user boundary only through
            // the exact consuming member on its own validated declaration.
            return owner == callee
                && project.users.contains(&body)
                && proof.propagation().is_some()
                && view
                    .types()
                    .signatures()
                    .declaration(*declaration)
                    .and_then(|item| item.nominal())
                    .is_some_and(|nominal| {
                        nominal.members().iter().any(|member| {
                            member.target() == proof.callee()
                                && member.has_body()
                                && member.receiver().is_some_and(|receiver| {
                                    receiver.ty() == proof.resource()
                                        && receiver.mode()
                                            == lang_frontend::type_checking::ParameterMode::Value
                                })
                        })
                    });
        }
        let Some(user_pair) = project.user_pair else {
            return false;
        };
        let encode = |id: SourceId| -> u32 {
            if id == user_pair[0] {
                0
            } else if id == user_pair[1] {
                1
            } else {
                2
            }
        };
        let body_code = if body == owner {
            encode(owner)
        } else {
            encode(body)
        };
        lang_cli_kernel::resource_intake_policy::allows_cross_file_resource_intake(
            1,
            false,
            true,
            encode(owner),
            body_code,
            encode(callee),
            0,
            if user_pair[0] == user_pair[1] { 0 } else { 1 },
        )
    }
}

/// The sealed receipt already proves the move, continuation and cleanup.
/// Qualify only the new cross-source lane by its actual second-parameter
/// payload selector; equal instantiated payload types convey no case identity.
fn joined_active_err(
    view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
    row: &lang_frontend::ownership_checking::PreparedWhenResource,
    caller: lang_frontend::name_resolution::SourceUnitId,
    user: SourceId,
) -> bool {
    use lang_frontend::{
        name_resolution::UnitReferenceTarget,
        parser::{Expression, WhenCondition},
        type_checking::{
            Copyability, UnitAggregateProjectionReceiver, UnitExpressionId, UnitTypeRefId,
        },
    };
    let checked = || {
        let typed = view.types();
        if row.result_test().is_some()
            || row.bound_test().is_some()
            || row.control().source_unit() != caller
            || row.payload().source_unit() != caller
            || row.root().source_unit() != caller
            || typed.when_closed_after(row.control()) != Some(2)
            || !matches!(
                (row.consumed_entry(), row.retained_entry()),
                (0, 1) | (1, 0)
            )
            || typed.symbol_type(row.root())? != row.resource()
        {
            return None;
        }
        let input = view
            .inputs()
            .iter()
            .find(|input| input.source_id() == user)?;
        let ast = input.parsed().ast();
        let Expression::When {
            subject: Some(subject),
            entries,
            ..
        } = ast
            .expressions()
            .get(row.control().expression())
            .ok()?
            .payload()
        else {
            return None;
        };
        if entries.len() != 2 {
            return None;
        }
        let root_reference = |expression| {
            let node = ast.expressions().get(expression).ok()?;
            (matches!(node.payload(), Expression::Name)
                && matches!(view.names().names().references_at(caller, node.span()),
                    [reference] if reference.target() == &UnitReferenceTarget::Symbol(row.root())))
            .then_some(())
        };
        root_reference(*subject)?;
        if typed.expression_type(UnitExpressionId::new(caller, *subject))? != row.resource() {
            return None;
        }
        let UnitTypeKind::Nominal {
            declaration,
            arguments,
        } = typed.types().get(row.resource())?
        else {
            return None;
        };
        let [_, error] = arguments.as_slice() else {
            return None;
        };
        if typed.is_resource_type(*error) != Some(true)
            || typed.copyability(*error) != Copyability::MoveOnly
        {
            return None;
        }
        let nominal = typed.signatures().declaration(*declaration)?.nominal()?;
        let [ok_param, err_param] = nominal.type_parameters() else {
            return None;
        };
        if nominal.enum_cases().len() != 2 {
            return None;
        }
        let selector = |entry: usize, parameter| {
            let [
                WhenCondition::TypeTest {
                    negated: false,
                    type_ref,
                    ..
                },
            ] = entries.get(entry)?.conditions.as_slice()
            else {
                return None;
            };
            let case_ty = typed.type_ref_type(UnitTypeRefId::new(caller, *type_ref))?;
            let UnitTypeKind::EnumCase { root, case } = typed.types().get(case_ty)? else {
                return None;
            };
            if *root != row.resource() {
                return None;
            }
            let mut cases = nominal
                .enum_cases()
                .iter()
                .filter(|candidate| candidate.type_symbol() == *case);
            let [payload] = cases.next()?.payloads() else {
                return None;
            };
            if cases.next().is_some()
                || !matches!(typed.types().get(payload.ty()), Some(UnitTypeKind::TypeParameter(actual)) if *actual == parameter)
            {
                return None;
            }
            Some((case_ty, payload.symbol()))
        };
        let (active, field) = selector(row.consumed_entry(), *err_param)?;
        let (retained, other_field) = selector(row.retained_entry(), *ok_param)?;
        if active == retained || field == other_field {
            return None;
        }
        let projection = typed.aggregate_projection(row.payload())?;
        let UnitAggregateProjectionReceiver::Expression(receiver) = projection.receiver() else {
            return None;
        };
        if receiver.source_unit() != caller
            || projection.expression() != row.payload()
            || projection.field() != field
            || projection.ty() != *error
            || typed.expression_type(receiver)? != active
            || typed.expression_type(row.payload())? != *error
        {
            return None;
        }
        root_reference(receiver.expression())
    };
    checked().is_some()
}

fn guarded_quad_allows(
    project: &crate::project_build::ProjectResourceSources,
    quad: crate::project_build::GuardedUserQuad,
    view: &lang_frontend::ownership_checking::PreparedResourceRefineView<'_, '_>,
) -> bool {
    use lang_frontend::{
        name_resolution::SymbolKind,
        type_checking::{UnitCallableTarget, UnitTypeKind},
    };
    if project.user_pair.is_some()
        || project.complementary_user_triple.is_some()
        || !project.users.is_empty()
        || !project.standard.is_empty()
        || project.production_loop_roots.is_some()
        || project.builtin_result.is_some()
        || view.when_resource().is_some()
        || view.nullable_lexical_resource().is_some()
        || view.callers().len() != 1
    {
        return false;
    }
    // The checked FE handoff authenticates exact source CFG and typed call
    // delivery. Host authority only binds it to the four rooted user
    // sources assigned before standard injection.
    let Some((caller, proof)) = view.callers().first_key_value() else {
        return false;
    };
    let Some(guarded) = proof.guarded_complementary() else {
        return false;
    };
    let Some(third) = guarded.third_sibling() else {
        return false;
    };
    let Some(second) = proof.additional_column() else {
        return false;
    };
    let index = view.names().names().index();
    let source = |unit: lang_frontend::name_resolution::SourceUnitId| {
        index
            .source_units()
            .get(unit.index())
            .filter(|row| row.id() == unit)
            .map(|row| row.source_id())
    };
    let declaration = |target, kind| {
        let UnitCallableTarget::Declaration(id) = target else {
            return None;
        };
        let decl = index.declarations().get(id.index())?;
        (decl.id() == id
            && decl.kind() == kind
            && decl.name_span().source_id() == source(decl.source_unit())?)
        .then_some((decl.source_unit(), decl.name_span().source_id()))
    };
    let Some(body) = source(caller.source_unit()) else {
        return false;
    };
    let Some(UnitTypeKind::Nominal {
        declaration: owner,
        arguments,
    }) = view.types().types().get(proof.resource())
    else {
        return false;
    };
    let (_, _, _, target, sibling) = third.delivery();
    let Some((_, first)) = declaration(proof.callee(), SymbolKind::Function) else {
        return false;
    };
    let Some((_, second)) = declaration(second.callee(), SymbolKind::Function) else {
        return false;
    };
    let Some((third_unit, third_source)) = declaration(target, SymbolKind::Function) else {
        return false;
    };
    arguments.is_empty()
        && declaration(
            UnitCallableTarget::Declaration(*owner),
            SymbolKind::Classifier,
        ) == Some((caller.source_unit(), body))
        && third_unit == sibling
        && third.birth().2.source_id() == body
        && quad.contains_resolved_sources(body, [first, second, third_source])
}
