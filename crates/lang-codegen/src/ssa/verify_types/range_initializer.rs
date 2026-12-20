//! Prove the non-escaping range reference from actual SSA uses, independently of
//! the source extension. Ordinary operation and ownership checks still verify the
//! argument types, active reborrows and end order.

use super::*;
use crate::ssa::model::{
    ClosureCaptureOperand, EntityId, EntityType, Function, Instruction, LoanKind, Operation,
    SequentialContainerKind,
};

#[derive(Default)]
struct Scope {
    closures: BTreeSet<SsaTypeId>,
    environments: BTreeSet<SsaTypeId>,
    references: BTreeSet<SsaTypeId>,
    entities: BTreeSet<EntityId>,
}

pub(super) fn verified_slots(module: &Module) -> BTreeSet<SsaTypeId> {
    if !module.types.iter().any(|kind| {
        matches!(kind, SsaTypeKind::SharedReference { target }
        if matches!(module.type_kind(*target), Some(SsaTypeKind::RangeView { .. })))
    }) {
        return BTreeSet::new();
    }
    let mut scope = Scope::default();
    for caller in &module.functions {
        for instruction in &caller.instructions {
            if let Operation::ClosureConstruct {
                closure,
                thunk,
                captures,
            } = &instruction.operation
                && let Some(SsaTypeKind::ConcreteClosure {
                    environment,
                    captures: slots,
                    ..
                }) = module.type_kind(*closure)
                && let Some(field) = slots.iter().position(|slot| {
                    matches!(
                        module.type_kind(slot.ty),
                        Some(SsaTypeKind::RangeView { .. })
                    )
                })
            {
                let Some(reference) = module
                    .aggregate_fields(*environment)
                    .and_then(|fields| fields.get(field))
                else {
                    return BTreeSet::new();
                };
                if slots.len() != 2
                    || !slots
                        .iter()
                        .all(|slot| slot.mode == ClosureCaptureMode::Shared)
                    || !matches!(
                        module.type_kind(slots[1 - field].ty),
                        Some(SsaTypeKind::CallableView { .. })
                    )
                    || module.type_kind(*reference)
                        != Some(&SsaTypeKind::SharedReference {
                            target: slots[field].ty,
                        })
                    || !captures
                        .iter()
                        .all(|slot| matches!(slot, ClosureCaptureOperand::Shared(_)))
                    || !scope.closures.insert(*closure)
                    || !scope.environments.insert(*environment)
                    || scope.initializer(module, caller, instruction).is_none()
                    || module
                        .function(*thunk)
                        .and_then(|f| scope.environment(f, *environment, field))
                        .is_none()
                {
                    return BTreeSet::new();
                }
                scope.references.insert(*reference);
            }
        }
    }
    if module.types.iter().enumerate().any(|(index, kind)| {
        !scope.valid_storage(
            SsaTypeId {
                module: module.id,
                index,
            },
            kind,
        )
    }) || module.functions.iter().any(|f| !scope.valid_scope(f))
    {
        return BTreeSet::new();
    }
    scope.closures.extend(scope.references);
    scope.closures
}

fn users(f: &Function, entity: EntityId) -> Vec<&Instruction> {
    f.instructions
        .iter()
        .filter(|i| i.operation.entities().contains(&entity))
        .collect()
}

impl Scope {
    fn initializer(
        &mut self,
        module: &Module,
        f: &Function,
        formation: &Instruction,
    ) -> Option<()> {
        let [owner @ EntityId::Value(_)] = formation.results.as_slice() else {
            return None;
        };
        let [root, drop] = users(f, *owner)[..] else {
            return None;
        };
        let [place @ EntityId::Place(_)] = root.results.as_slice() else {
            return None;
        };
        let [begin] = users(f, *place)[..] else {
            return None;
        };
        let [loan @ EntityId::Loan(_)] = begin.results.as_slice() else {
            return None;
        };
        let [generate, end] = users(f, *loan)[..] else {
            return None;
        };
        if !matches!(root.operation, Operation::RootPlace { .. })
            || !matches!(
                begin.operation,
                Operation::BorrowBegin {
                    kind: LoanKind::Shared,
                    ..
                }
            )
            || !matches!(generate.operation, Operation::ContainerGenerateBorrowed { container, .. }
                if matches!(module.type_kind(container), Some(SsaTypeKind::SequentialContainer { kind: SequentialContainerKind::List, .. })))
            || !matches!(end.operation, Operation::BorrowEnd { .. })
            || !matches!(drop.operation, Operation::Drop { .. })
        {
            return None;
        }
        self.entities.extend([*owner, *place, *loan]);
        Some(())
    }

    fn environment(&mut self, f: &Function, ty: SsaTypeId, field: usize) -> Option<()> {
        let env = *f.blocks.first()?.parameters.first()?;
        if f.entity(env)?.ty
            != (EntityType::Loan {
                kind: LoanKind::Shared,
                target: ty,
            })
        {
            return None;
        }
        let mut found = false;
        for user in users(f, env) {
            let Operation::SharedFieldLoan { field: index, .. } = user.operation else {
                return None;
            };
            if index != field {
                continue;
            }
            let [reference @ EntityId::Loan(_)] = user.results.as_slice() else {
                return None;
            };
            let [follow, end] = users(f, *reference)[..] else {
                return None;
            };
            let [view @ EntityId::Loan(_)] = follow.results.as_slice() else {
                return None;
            };
            let [project, release] = users(f, *view)[..] else {
                return None;
            };
            if found
                || !matches!(follow.operation, Operation::SharedReferenceFollow { .. })
                || !matches!(end.operation, Operation::BorrowEnd { .. })
                || !matches!(project.operation, Operation::RangeElementPlace { .. })
                || !matches!(release.operation, Operation::BorrowEnd { .. })
            {
                return None;
            }
            found = true;
            self.entities.extend([*reference, *view]);
        }
        self.entities.insert(env);
        found.then_some(())
    }

    fn restricted(&self, ty: SsaTypeId) -> bool {
        self.references.contains(&ty)
            || self.environments.contains(&ty)
            || self.closures.contains(&ty)
    }

    /// No extra block parameter, function return or terminator can relay these identities.
    fn valid_scope(&self, f: &Function) -> bool {
        !f.return_types.iter().any(|&ty| self.restricted(ty))
            && crate::ssa::verify_ownership::all_entities(f)
                .into_iter()
                .all(|entity| {
                    f.entity(entity).is_some_and(|data| {
                        !self.restricted(data.ty.semantic_type()) || self.entities.contains(&entity)
                    })
                })
            && f.blocks.iter().all(|b| {
                b.terminator.as_ref().is_none_or(|t| {
                    !t.kind
                        .entities()
                        .iter()
                        .any(|entity| self.entities.contains(entity))
                })
            })
    }

    /// The reference belongs only to checked environments, each environment to one closure.
    fn valid_storage(&self, id: SsaTypeId, kind: &SsaTypeKind) -> bool {
        let allowed = |ty: &SsaTypeId| !self.restricted(*ty);
        let signature_ok = |s: &CallableSignature| {
            s.returns.iter().all(allowed)
                && s.parameters.iter().all(|p| allowed(&p.semantic_type()))
        };
        match kind {
            SsaTypeKind::Aggregate { fields, .. } => fields.iter().all(|ty| {
                allowed(ty) || (self.environments.contains(&id) && self.references.contains(ty))
            }),
            SsaTypeKind::ConcreteClosure {
                signature,
                environment,
                captures,
                ..
            } => {
                (allowed(environment) || self.closures.contains(&id))
                    && captures.iter().all(|c| allowed(&c.ty))
                    && signature_ok(signature)
            }
            SsaTypeKind::CallableView { signature }
            | SsaTypeKind::FunctionPointer { signature } => signature_ok(signature),
            SsaTypeKind::TaggedUnion { variants, .. } => variants.iter().all(allowed),
            SsaTypeKind::HeapOwner { payload, .. } | SsaTypeKind::SharedOwner { payload, .. } => {
                payload.iter().all(allowed)
            }
            SsaTypeKind::MapContainer { key, value, .. } => allowed(key) && allowed(value),
            SsaTypeKind::SharedReference { target: ty }
            | SsaTypeKind::RangeView { source: ty }
            | SsaTypeKind::Thread { result: ty }
            | SsaTypeKind::ChannelEndpoint { element: ty, .. }
            | SsaTypeKind::SequentialContainer { element: ty, .. }
            | SsaTypeKind::NullableHandle { inner: ty }
            | SsaTypeKind::InlineNullable { inner: ty, .. } => allowed(ty),
            _ => true,
        }
    }
}
