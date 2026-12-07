//! Check the one nested sealed carrier without admitting carrier-typed
//! aggregate fields. The outer adapter is finite; its private backing may
//! contain exactly one live inner carrier. Track the actual identities on
//! every finite normal path, including distinct zero/true/false outcomes.
use super::*;
use crate::ssa::model::{
    BlockId, ClosureCaptureOperand, ComparisonOperator, Definition, Edge, Instruction, LoanKind,
    PlaceAccess, ScalarConstant,
};
use std::collections::BTreeSet;

pub(super) fn signature(module: &Module, f: &Function, parameters: &[EntityId]) -> bool {
    let (owner_ok, flags_ok) = match parameters {
        [owner, flags] => (
            is_carrier(module, f, *owner),
            invariant_loop::list_parameter(module, f, *flags),
        ),
        _ => (false, false),
    };
    lang_codegen_kernel::nested_carrier_gate::is_nested_carrier_signature(
        parameters.len(),
        owner_ok,
        flags_ok,
        f.blocks.len(),
    )
}

pub(super) fn empty_thunk(module: &Module, f: &Function, callable: ValueId) -> bool {
    let id = EntityId::Value(callable);
    let Some(data) = f.entity(id) else {
        return false;
    };
    let Some(SsaTypeKind::FunctionPointer { signature }) =
        module.type_kind(data.ty.semantic_type())
    else {
        return false;
    };
    let Definition::InstructionResult {
        instruction,
        index: 0,
    } = data.definition
    else {
        return false;
    };
    let Some(formation) = f.instruction(instruction) else {
        return false;
    };
    let Operation::FunctionAddress { target } = formation.operation else {
        return false;
    };
    let Some(thunk) = module.function(target) else {
        return false;
    };
    let [entry] = thunk.blocks.as_slice() else {
        return false;
    };
    signature.parameters.is_empty()
        && signature.returns.is_empty()
        && !signature.never_returns
        && formation.results.as_slice() == [id]
        && thunk.receiver.is_none()
        && thunk.return_types.is_empty()
        && thunk.borrow_return.is_none()
        && thunk.carrier_return.is_none()
        && !thunk.never_returns
        && entry.parameters.is_empty()
        && entry.terminator.as_ref().is_some_and(|term| {
            term.abort.is_none()
                && matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty())
        })
        && entry.instructions.iter().all(|&id| {
            thunk
                .instruction(id)
                .is_some_and(|i| matches!(i.operation, Operation::Constant(ScalarConstant::Unit)))
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Selected {
    Thin,
    Incoming,
    Local,
}

#[derive(Clone, Default)]
struct Path {
    incoming: Option<EntityId>,
    thin_address: Option<EntityId>,
    flags: Option<EntityId>,
    provider: Option<EntityId>,
    length: Option<EntityId>,
    zero: Option<EntityId>,
    first: Option<EntityId>,
    element: Option<EntityId>,
    nonempty_test: Option<EntityId>,
    selection_test: Option<EntityId>,
    nonempty: Option<bool>,
    choose_local: Option<bool>,
    thin: Option<EntityId>,
    list: Option<EntityId>,
    payload: Option<EntityId>,
    local: Option<EntityId>,
    outer: Option<(EntityId, Selected)>,
    invocation: Option<(EntityId, Selected)>,
    disposed: Option<Selected>,
    visited: BTreeSet<BlockId>,
}

fn sole(i: &Instruction) -> Option<EntityId> {
    let [id] = i.results.as_slice() else {
        return None;
    };
    Some(*id)
}

fn take(slot: &mut Option<EntityId>, value: ValueId) -> bool {
    if *slot != Some(EntityId::Value(value)) {
        return false;
    }
    slot.take();
    true
}

impl Path {
    fn operation(&mut self, module: &Module, f: &Function, i: &Instruction) -> Option<()> {
        match i.operation {
            Operation::FunctionAddress { .. }
                if self.thin_address.is_none()
                    && self.thin.is_none()
                    && self.nonempty.is_none() =>
            {
                let id @ EntityId::Value(callable) = sole(i)? else {
                    return None;
                };
                if !empty_thunk(module, f, callable) {
                    return None;
                }
                self.thin_address = Some(id);
            }
            Operation::WrapScopedOwningCallable {
                body: ScopedOwningBody::Empty { callable },
            } if self.thin.is_none()
                && self.incoming.is_some()
                && self.list.is_none()
                && self.disposed.is_none()
                && self.thin_address == Some(EntityId::Value(callable)) =>
            {
                self.thin = Some(sole(i)?);
            }
            Operation::ContainerConstruct {
                container,
                ref elements,
            } if rhs::is_int_list(module, container)
                && elements.len() == 1
                && self.nonempty == Some(true)
                && self.choose_local.is_none()
                && self.thin.is_some()
                && self.incoming.is_some()
                && self.list.is_none()
                && self.outer.is_none() =>
            {
                self.list = Some(sole(i)?);
            }
            Operation::ClosureConstruct { ref captures, .. } => {
                let [ClosureCaptureOperand::Owned(xs)] = captures.as_slice() else {
                    return None;
                };
                if self.choose_local != Some(true)
                    || self.payload.is_some()
                    || self.local.is_some()
                    || !take(&mut self.list, *xs)
                {
                    return None;
                }
                self.payload = Some(sole(i)?);
            }
            Operation::PackScopedOwningCallable { payload }
                if self.local.is_none() && take(&mut self.payload, payload) =>
            {
                self.local = Some(sole(i)?);
            }
            Operation::WrapScopedOwningCallable {
                body: ScopedOwningBody::Capture { inner },
            } if self.outer.is_none()
                && self.invocation.is_none()
                && self.disposed.is_none()
                && self.list.is_none()
                && self.payload.is_none()
                && self.thin.is_some() =>
            {
                let selected =
                    if self.choose_local == Some(false) && take(&mut self.incoming, inner) {
                        Selected::Incoming
                    } else if self.choose_local == Some(true)
                        && self.incoming.is_none()
                        && take(&mut self.local, inner)
                    {
                        Selected::Local
                    } else {
                        return None;
                    };
                self.outer = Some((sole(i)?, selected));
            }
            Operation::CallableInvoke {
                callable,
                ref arguments,
            } if i.results.is_empty()
                && arguments.is_empty()
                && self.invocation.is_none()
                && self.disposed.is_none() =>
            {
                let id = EntityId::Value(callable);
                let selected = if self.thin == Some(id) && self.outer.is_none() {
                    Selected::Thin
                } else if let Some((outer, selected)) = self.outer {
                    (outer == id).then_some(selected)?
                } else {
                    return None;
                };
                let sel = match selected {
                    Selected::Thin => {
                        lang_codegen_kernel::nested_carrier_gate::NestedSelection::Thin
                    }
                    Selected::Incoming => {
                        lang_codegen_kernel::nested_carrier_gate::NestedSelection::Incoming
                    }
                    Selected::Local => {
                        lang_codegen_kernel::nested_carrier_gate::NestedSelection::Local
                    }
                };
                if !lang_codegen_kernel::nested_carrier_gate::is_nested_invoke_clean(
                    self.provider.is_some(),
                    self.element.is_some(),
                    self.incoming.is_some(),
                    self.local.is_some(),
                    self.list.is_some(),
                    self.payload.is_some(),
                    sel,
                    self.thin.is_some(),
                ) {
                    return None;
                }
                self.invocation = Some((id, selected));
            }
            Operation::Drop { owner } if i.results.is_empty() => {
                let id = EntityId::Value(owner);
                if let Some((invoked, selected)) = self.invocation {
                    if invoked != id {
                        return None;
                    }
                    self.invocation.take();
                    if selected == Selected::Thin {
                        self.thin.take();
                    } else {
                        self.outer.take();
                    }
                    self.disposed = Some(selected);
                } else {
                    let matches_incoming = self.incoming == Some(id);
                    let matches_thin = self.thin == Some(id);
                    let matches_list = self.list == Some(id);
                    let nonempty_false = self.nonempty == Some(false);
                    let has_local = self.local.is_some();
                    let has_outer = self.outer.is_some();
                    let choose_local_false = self.choose_local == Some(false);
                    if !lang_codegen_kernel::nested_carrier_gate::is_nested_early_drop_allowed(
                        nonempty_false,
                        has_local,
                        matches_incoming,
                        has_outer,
                        matches_thin,
                        choose_local_false,
                        matches_list,
                    ) {
                        return None;
                    }
                    if (nonempty_false || has_local) && matches_incoming {
                        self.incoming.take();
                    } else if has_outer && matches_thin {
                        self.thin.take();
                    } else if choose_local_false && matches_list {
                        self.list.take();
                    }
                }
            }
            Operation::SharedReborrow { source }
                if self.flags == Some(EntityId::Loan(source))
                    && self.provider.is_none()
                    && self.nonempty.is_none() =>
            {
                self.provider = Some(sole(i)?);
            }
            Operation::ContainerLength { owner }
                if self.provider == Some(owner)
                    && self.length.is_none()
                    && self.nonempty.is_none() =>
            {
                self.length = Some(sole(i)?);
            }
            Operation::Constant(ScalarConstant::Integer(0))
                if self.nonempty.is_none() && self.zero.is_none() =>
            {
                self.zero = Some(sole(i)?);
            }
            Operation::Compare {
                operator: ComparisonOperator::LessThan,
                left,
                right,
            } if self.nonempty.is_none()
                && self.nonempty_test.is_none()
                && self.zero == Some(EntityId::Value(left))
                && self.length == Some(EntityId::Value(right)) =>
            {
                self.nonempty_test = Some(sole(i)?);
            }
            Operation::ContainerElementPlace { owner, index }
                if self.nonempty == Some(true)
                    && self.first.is_none()
                    && self.provider == Some(owner)
                    && self.zero == Some(EntityId::Value(index)) =>
            {
                self.first = Some(sole(i)?);
            }
            Operation::BorrowBegin {
                place,
                kind: LoanKind::Shared,
            } if self.first == Some(EntityId::Place(place))
                && self.element.is_none()
                && self.choose_local.is_none() =>
            {
                self.element = Some(sole(i)?);
            }
            Operation::Read {
                source: PlaceAccess::Loan(loan),
            } if self.element == Some(EntityId::Loan(loan))
                && self.selection_test.is_none()
                && self.choose_local.is_none() =>
            {
                self.selection_test = Some(sole(i)?);
            }
            Operation::BorrowEnd { loan } if i.results.is_empty() => {
                let id = EntityId::Loan(loan);
                if self.element == Some(id) && self.outer.is_some() && self.thin.is_none() {
                    self.element.take();
                } else if self.provider == Some(id)
                    && self.element.is_none()
                    && (self.nonempty == Some(false) || self.outer.is_some())
                {
                    self.provider.take();
                } else {
                    return None;
                }
            }
            // Scalar cursor and borrow machinery has its own typed/ownership
            // checks. No arbitrary call, external storage or recovery edge
            // may use the descriptor or invalidate the private backing.
            Operation::Constant(
                ScalarConstant::Unit | ScalarConstant::Integer(_) | ScalarConstant::Boolean(_),
            ) if i
                .operation
                .entities()
                .into_iter()
                .chain(i.results.iter().copied())
                .all(|id| !is_carrier(module, f, id)) => {}
            _ => return None,
        }
        Some(())
    }

    fn cross(&mut self, module: &Module, f: &Function, edge: &Edge) -> Option<()> {
        let target = f.block(edge.target)?;
        if self.visited.contains(&target.id) {
            return None;
        }
        let live = [
            self.incoming,
            self.thin,
            self.local,
            self.outer.map(|(id, _)| id),
        ];
        if edge
            .arguments
            .iter()
            .copied()
            .any(|id| is_carrier(module, f, id) && !live.contains(&Some(id)))
        {
            return None;
        }
        let transport = |id: EntityId| -> Option<EntityId> {
            let mut inputs = edge
                .arguments
                .iter()
                .enumerate()
                .filter(|(_, arg)| **arg == id);
            let Some((slot, _)) = inputs.next() else {
                // Ordinary SSA checks whether a dominating live value may
                // be referenced here. It must retain its same identity.
                return Some(id);
            };
            if inputs.next().is_some() {
                return None;
            }
            target.parameters.get(slot).copied()
        };
        for id in [
            &mut self.incoming,
            &mut self.thin,
            &mut self.list,
            &mut self.payload,
            &mut self.local,
            &mut self.flags,
            &mut self.provider,
            &mut self.length,
            &mut self.zero,
            &mut self.first,
            &mut self.element,
            &mut self.nonempty_test,
            &mut self.selection_test,
        ]
        .into_iter()
        .flatten()
        {
            *id = transport(*id)?;
        }
        if let Some((id, _)) = &mut self.outer {
            *id = transport(*id)?;
        }
        if let Some((id, _)) = &mut self.invocation {
            *id = transport(*id)?;
        }
        Some(())
    }
}

pub(super) fn verify(module: &Module, f: &Function) -> Option<()> {
    let entry = f.blocks.first()?;
    let [incoming, flags] = entry.parameters.as_slice() else {
        return None;
    };
    // Bounded by the sole emptiness test and one runtime selection. Reject
    // unaccounted blocks, duplicate arms, and an arbitrary cyclic/branchy ABI.
    let mut queue = vec![(
        entry.id,
        Path {
            incoming: Some(*incoming),
            flags: Some(*flags),
            ..Path::default()
        },
    )];
    let mut blocks = BTreeSet::new();
    let mut outcomes = BTreeSet::new();
    let mut split = BTreeSet::new();
    while let Some((block, mut path)) = queue.pop() {
        if !path.visited.insert(block) {
            return None;
        }
        blocks.insert(block);
        let body = f.block(block)?;
        for &id in &body.instructions {
            path.operation(module, f, f.instruction(id)?)?;
        }
        let end = body.terminator.as_ref()?;
        if end.abort.is_some() {
            return None;
        }
        match &end.kind {
            TerminatorKind::Branch(edge) => {
                path.cross(module, f, edge)?;
                queue.push((edge.target, path));
            }
            TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } if when_true.target != when_false.target => {
                split.insert(block);
                if split.len() > 2 {
                    return None;
                }
                let mut other = path.clone();
                let condition = Some(EntityId::Value(*condition));
                if path.nonempty.is_none() && path.nonempty_test == condition {
                    path.nonempty = Some(true);
                    other.nonempty = Some(false);
                } else if path.nonempty == Some(true)
                    && path.choose_local.is_none()
                    && path.selection_test == condition
                    && path.list.is_some()
                {
                    path.choose_local = Some(true);
                    other.choose_local = Some(false);
                } else {
                    return None;
                }
                path.cross(module, f, when_true)?;
                other.cross(module, f, when_false)?;
                queue.push((when_true.target, path));
                queue.push((when_false.target, other));
            }
            TerminatorKind::Return { values }
                if values.is_empty()
                    && [
                        path.incoming,
                        path.thin,
                        path.list,
                        path.payload,
                        path.local,
                    ]
                    .into_iter()
                    .all(|slot| slot.is_none())
                    && path.outer.is_none()
                    && path.invocation.is_none() =>
            {
                if !outcomes.insert(path.disposed?) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    lang_codegen_kernel::nested_carrier_gate::is_nested_verify_complete(
        blocks.len(),
        f.blocks.len(),
        split.len(),
        outcomes.contains(&Selected::Thin),
        outcomes.contains(&Selected::Incoming),
        outcomes.contains(&Selected::Local),
    )
    .then_some(())
}
