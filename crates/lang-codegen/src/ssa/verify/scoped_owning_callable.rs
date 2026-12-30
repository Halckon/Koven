//! Verify the sealed carrier and restrict every use to one synchronous direct edge.
mod copy_relay;
mod invariant_loop;
mod nested;
mod rhs;

use super::{VerifyError, VerifyErrorKind, VerifyLocation};
use crate::ssa::model::{
    ClosureCaptureMode, EntityId, EntityType, Function, InstructionId, Module, Operation,
    ScopedOwningBody, SsaTypeId, SsaTypeKind, TerminatorKind, ValueId,
};

fn carrier_type(module: &Module, ty: SsaTypeId) -> bool {
    matches!(
        module.type_kind(ty),
        Some(SsaTypeKind::ScopedOwningCallable)
    )
}

pub(crate) fn is_carrier(module: &Module, function: &Function, id: EntityId) -> bool {
    function
        .entity(id)
        .is_some_and(|entity| carrier_type(module, entity.ty.semantic_type()))
}

pub(in crate::ssa) fn verify_pack(
    module: &Module,
    function: &Function,
    payload: ValueId,
    results: &[EntityType],
) -> bool {
    let Some(EntityType::Value(ty)) = function.entity(EntityId::Value(payload)).map(|e| e.ty)
    else {
        return false;
    };
    let Some(SsaTypeKind::ConcreteClosure {
        signature,
        captures,
        ..
    }) = module.type_kind(ty)
    else {
        return false;
    };
    // No supplied code/drop pointers: the only operand is the entire concrete closure.
    let captures_allowed = captures.iter().all(|capture| {
        capture.mode == ClosureCaptureMode::Owned
            && matches!(
                module.type_kind(capture.ty),
                Some(SsaTypeKind::StringOwner | SsaTypeKind::Integer { .. })
            )
    }) || (matches!(captures.as_slice(), [capture] if capture.mode == ClosureCaptureMode::Owned
        && rhs::is_int_list(module, capture.ty))
        && function.blocks.first().is_some_and(|entry| {
            rhs::signature(module, function, &entry.parameters)
                || nested::signature(module, function, &entry.parameters)
        }));
    lang_codegen_kernel::scoped_worker_gate::scoped_pack_shape_valid(
        signature.parameters.is_empty(),
        signature.returns.is_empty(),
        signature.never_returns,
        !captures.is_empty(),
        captures_allowed,
        matches!(results, [EntityType::Value(result)] if carrier_type(module, *result)),
    )
}

pub(in crate::ssa) fn verify_wrap(
    module: &Module,
    function: &Function,
    body: ScopedOwningBody,
    results: &[EntityType],
) -> bool {
    if !function
        .blocks
        .first()
        .is_some_and(|entry| nested::signature(module, function, &entry.parameters))
        || !matches!(results, [EntityType::Value(result)] if carrier_type(module, *result))
    {
        return false;
    }
    match body {
        ScopedOwningBody::Empty { callable } => nested::empty_thunk(module, function, callable),
        ScopedOwningBody::Capture { inner } => is_carrier(module, function, EntityId::Value(inner)),
    }
}

pub(super) fn nested_worker_signature(module: &Module, function: &Function) -> bool {
    function
        .blocks
        .first()
        .is_some_and(|entry| nested::signature(module, function, &entry.parameters))
}

fn worker_parameters<'a>(module: &Module, function: &'a Function) -> Option<&'a [EntityId]> {
    let block = function.blocks.first()?;
    let owners = match block.parameters.as_slice() {
        parameters @ [_, carrier, _] if rhs::signature(module, function, parameters) => {
            std::slice::from_ref(carrier)
        }
        [param]
            if function.blocks.len() == 1 && block.terminator.as_ref().is_some_and(|term| {
                term.abort.is_none()
                    && matches!(&term.kind, TerminatorKind::Return { values } if values.is_empty())
            }) =>
        {
            std::slice::from_ref(param)
        }
        parameters @ [incoming, _] if nested::signature(module, function, parameters) => {
            std::slice::from_ref(incoming)
        }
        [owners @ .., loan]
            if matches!(owners.len(), 1 | 2)
                && invariant_loop::list_parameter(module, function, *loan)
                && function.blocks.len() == 4 =>
        {
            owners
        }
        _ => return None,
    };
    lang_codegen_kernel::scoped_worker_gate::scoped_worker_header_valid(
        owners.len(),
        owners.len() != 2 || owners[0] != owners[1],
        owners.iter().copied().all(|param| {
            matches!(param, EntityId::Value(_)) && is_carrier(module, function, param)
        }),
        function.receiver.is_some(),
        !function.return_types.is_empty(),
        function.borrow_return.is_some(),
        function.carrier_return.is_some(),
        function.never_returns,
    )
    .then_some(owners)
}

pub(in crate::ssa) fn direct_worker_arguments(
    module: &Module,
    caller: &Function,
    callee: crate::ssa::model::FunctionId,
    arguments: &[EntityId],
) -> bool {
    let Some(callee) = module.function(callee) else {
        return false;
    };
    if worker_parameters(module, callee).is_none() {
        return false;
    }
    let parameters = &callee.blocks[0].parameters;
    parameters.len() == arguments.len()
        && arguments.iter().zip(parameters).all(|(arg, formal)| {
            caller.entity(*arg).map(|data| data.ty) == callee.entity(*formal).map(|data| data.ty)
        })
}

/// A checked pack-to-direct-call operand. This verifies an existing ingress,
/// not permission to forward an already-owned formal or end its backing.
#[derive(Clone, Copy)]
struct PackedIngress {
    pack: crate::ssa::model::InstructionId,
    call: crate::ssa::model::InstructionId,
    callee: crate::ssa::model::FunctionId,
    owner: EntityId,
    formal: EntityId,
    ordinal: usize,
}

fn packed_ingress_matches(module: &Module, caller: &Function, edge: PackedIngress) -> bool {
    let Some(pack) = caller.instruction(edge.pack) else {
        return false;
    };
    let Some(call) = caller.instruction(edge.call) else {
        return false;
    };
    let Some(target) = module.function(edge.callee) else {
        return false;
    };
    let Some(entry) = target.blocks.first() else {
        return false;
    };
    let matches_call = matches!(&call.operation, Operation::DirectCall {
        callee, receiver: None, arguments,
    } if *callee == edge.callee && arguments.get(edge.ordinal) == Some(&edge.owner));
    let (Some(owner), Some(formal)) = (caller.entity(edge.owner), target.entity(edge.formal))
    else {
        return false;
    };
    matches_call
        && pack.block == call.block
        && call.results.is_empty()
        && entry.parameters.get(edge.ordinal) == Some(&edge.formal)
        && owner.ty == formal.ty
        && is_carrier(module, caller, edge.owner)
        && matches!(pack.operation, Operation::PackScopedOwningCallable { .. })
        && pack.results.as_slice() == [edge.owner]
}

/// Exact verified forward instructions, keyed by the module-qualified
/// instruction identity (which also includes the caller).
#[derive(Default)]
pub(crate) struct VerifiedCopyRelays(std::collections::BTreeMap<InstructionId, ValueId>);

impl VerifiedCopyRelays {
    pub(crate) fn owner(&self, instruction: InstructionId) -> Option<ValueId> {
        self.0.get(&instruction).copied()
    }

    pub(super) fn extend(&mut self, other: Self) {
        self.0.extend(other.0);
    }
}

pub(in crate::ssa) fn verify_scopes(
    module: &Module,
    errors: &mut Vec<VerifyError>,
) -> VerifiedCopyRelays {
    let mut relays = VerifiedCopyRelays::default();
    if module.scoped_owning_callable_type().is_none() {
        return relays;
    }
    let ingress = copy_relay::DirectIngressIndex::build(module);
    let ct = |ty| carrier_type(module, ty);
    let sig = |signature: &crate::ssa::model::CallableSignature| {
        signature.returns.iter().copied().any(ct)
            || signature
                .parameters
                .iter()
                .any(|parameter| ct(parameter.semantic_type()))
    };
    let report = |errors: &mut Vec<_>, location, origin| {
        errors.push(VerifyError {
            kind: VerifyErrorKind::OperationContract {
                reason: "scoped owning callable cannot escape its sealed pack or direct worker",
            },
            location,
            origin,
        })
    };
    if module.types.iter().any(|kind| match kind {
        SsaTypeKind::Aggregate { fields, .. } => fields.iter().copied().any(ct),
        SsaTypeKind::TaggedUnion { variants, .. } => variants.iter().copied().any(ct),
        SsaTypeKind::HeapOwner { payload, .. } | SsaTypeKind::SharedOwner { payload, .. } => {
            payload.is_some_and(ct)
        }
        SsaTypeKind::NullableHandle { inner }
        | SsaTypeKind::InlineNullable { inner, .. }
        | SsaTypeKind::SequentialContainer { element: inner, .. }
        | SsaTypeKind::RangeView { source: inner }
        | SsaTypeKind::SharedReference { target: inner }
        | SsaTypeKind::ExclusiveReference { target: inner } => ct(*inner),
        SsaTypeKind::MapContainer { key, value, .. } => ct(*key) || ct(*value),
        SsaTypeKind::ConcreteClosure {
            signature,
            environment,
            captures,
            ..
        } => ct(*environment) || captures.iter().any(|capture| ct(capture.ty)) || sig(signature),
        SsaTypeKind::FunctionPointer { signature } | SsaTypeKind::CallableView { signature } => {
            sig(signature)
        }
        _ => false,
    }) {
        report(errors, VerifyLocation::Module(module.id), None);
    }
    for function in &module.functions {
        let workers = worker_parameters(module, function);
        let carrier = |id| is_carrier(module, function, id);
        if let Some(formals) = workers
            && function.blocks.len() != 1
        {
            let rhs = rhs::signature(module, function, &function.blocks[0].parameters);
            if (if rhs {
                rhs::verify(module, function)
            } else if nested_worker_signature(module, function) {
                nested::verify(module, function)
            } else {
                invariant_loop::verify(module, function, formals)
            })
            .is_none()
            {
                report(
                    errors,
                    VerifyLocation::Function(function.id),
                    Some(function.origin.clone()),
                );
            }
            continue;
        }
        let worker = workers.map(|ids| ids[0]);
        let relay = worker.and_then(|_| copy_relay::exact_forward(module, function, &ingress));
        if let Some((owner, instruction)) = relay {
            relays.0.insert(instruction, owner);
        }
        if function.return_types.iter().copied().any(ct)
            || function.receiver.is_some_and(|receiver| ct(receiver.semantic_type()))
            || (relay.is_none() && worker.is_some_and(|param| {
                function.instructions.iter().filter(|instruction| matches!(&instruction.operation,
                    Operation::CallableInvoke { callable, .. } if EntityId::Value(*callable) == param)).count() != 1
            }))
        {
            report(errors, VerifyLocation::Function(function.id), Some(function.origin.clone()));
        }
        let mut sealed_packs = std::collections::HashSet::new();
        let mut sealed_calls = std::collections::HashSet::new();
        for block in &function.blocks {
            for (ordinal, id) in block.instructions.iter().enumerate() {
                let Some(next) = function.instruction(*id) else {
                    continue;
                };
                let Operation::DirectCall {
                    receiver: None,
                    arguments,
                    callee,
                } = &next.operation
                else {
                    continue;
                };
                let Some(target) = module.function(*callee) else {
                    continue;
                };
                let Some(owners) = worker_parameters(module, target) else {
                    continue;
                };
                let Some(start) = ordinal.checked_sub(owners.len()) else {
                    continue;
                };
                let run = &block.instructions[start..ordinal];
                if !direct_worker_arguments(module, function, *callee, arguments) {
                    continue;
                }
                let at = usize::from(rhs::signature(module, target, &target.blocks[0].parameters));
                if run
                    .iter()
                    .zip(&arguments[at..])
                    .enumerate()
                    .all(|(i, (pack, arg))| {
                        let ordinal = at + i;
                        packed_ingress_matches(
                            module,
                            function,
                            PackedIngress {
                                pack: *pack,
                                call: next.id,
                                callee: *callee,
                                owner: *arg,
                                formal: target.blocks[0].parameters[ordinal],
                                ordinal,
                            },
                        )
                    })
                {
                    sealed_packs.extend(run.iter().copied());
                    sealed_calls.insert(next.id);
                }
            }

            if block
                .parameters
                .iter()
                .copied()
                .any(|p| carrier(p) && Some(p) != worker)
                || block
                    .terminator
                    .as_ref()
                    .is_some_and(|term| term.kind.entities().into_iter().any(carrier))
            {
                report(
                    errors,
                    VerifyLocation::Block(block.id),
                    Some(block.origin.clone()),
                );
            }
        }
        for instruction in &function.instructions {
            let ok = match &instruction.operation {
                Operation::PackScopedOwningCallable { .. } => {
                    worker.is_none() && sealed_packs.contains(&instruction.id)
                }
                Operation::DirectCall {
                    receiver: None,
                    arguments,
                    ..
                } if arguments.iter().copied().any(carrier) => {
                    (worker.is_none() && sealed_calls.contains(&instruction.id)
                        || relay.is_some_and(|(_, forward)| instruction.id == forward))
                        && instruction.results.is_empty()
                }
                Operation::FunctionAddress { target }
                    if module
                        .function(*target)
                        .is_some_and(|f| worker_parameters(module, f).is_some()) =>
                {
                    false
                }
                Operation::CallableInvoke {
                    callable,
                    arguments,
                } if Some(EntityId::Value(*callable)) == worker => {
                    arguments.is_empty() && instruction.results.is_empty()
                }
                Operation::Drop { owner } if Some(EntityId::Value(*owner)) == worker => {
                    instruction.results.is_empty()
                }
                Operation::Constant(crate::ssa::model::ScalarConstant::Unit)
                    if worker.is_some() =>
                {
                    !instruction.results.iter().copied().any(carrier)
                }
                operation => {
                    worker.is_none()
                        && !operation.entities().into_iter().any(carrier)
                        && !instruction.results.iter().copied().any(carrier)
                }
            };
            if !ok {
                report(
                    errors,
                    VerifyLocation::Instruction(instruction.id),
                    Some(instruction.origin.clone()),
                );
            }
        }
    }
    relays
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::ssa::model::{ClosureCaptureType, Edge, FunctionId, InstructionId, Origin, Program};
    use crate::ssa::verify::verify_program;
    use lang_frontend::source::SourceMap;

    #[derive(Clone, Copy)]
    pub(crate) enum Mutation {
        None,
        DropBeforeInvoke,
        DoubleDrop,
        MissingDrop,
        WrongOwner,
        InvalidPack,
    }

    fn value(id: EntityId) -> ValueId {
        let EntityId::Value(value) = id else {
            panic!("value required")
        };
        value
    }

    pub(crate) fn fixture(mutation: Mutation) -> (Program, ValueId) {
        let mut sources = SourceMap::default();
        let source = sources.add_source("scoped-callable.ko", "oracle").unwrap();
        let origin = Origin::Source(sources.span(source, 0, 6).unwrap());
        let mut program = Program::default();
        let module_id = program.add_module("scoped");
        let module = program.module_mut(module_id).unwrap();
        let carrier = module.intern_type(SsaTypeKind::ScopedOwningCallable);
        let flag = module.intern_type(SsaTypeKind::Boolean);
        let string = module.intern_type(SsaTypeKind::StringOwner);
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 64,
            signed: true,
        });
        let mut concrete = [string; 2];
        for (index, fields) in [vec![string], vec![string, integer]]
            .into_iter()
            .enumerate()
        {
            let environment = module
                .add_aggregate_type(format!("Env{index}"), fields.clone())
                .unwrap();
            let captures = fields
                .into_iter()
                .map(|ty| ClosureCaptureType {
                    ty,
                    mode: ClosureCaptureMode::Owned,
                })
                .collect();
            concrete[index] = module
                .add_concrete_closure_type(
                    format!("Closure{index}"),
                    vec![],
                    vec![],
                    environment,
                    captures,
                )
                .unwrap();
        }
        let worker = module
            .add_function("worker", vec![], origin.clone())
            .unwrap();
        let driver = module
            .add_function("driver", vec![], origin.clone())
            .unwrap();
        let function = module.function_mut(driver).unwrap();
        let entry = function
            .add_block(
                vec![
                    EntityType::Value(flag),
                    EntityType::Value(concrete[0]),
                    EntityType::Value(concrete[1]),
                ],
                origin.clone(),
            )
            .unwrap();
        let parameters = function.block(entry).unwrap().parameters.clone();
        let condition = value(parameters[0]);
        let wrong_owner = value(parameters[1]);
        let mut edges = Vec::new();
        for index in 0..2 {
            let arm = function
                .add_block(
                    concrete.into_iter().map(EntityType::Value).collect(),
                    origin.clone(),
                )
                .unwrap();
            edges.push(Edge {
                target: arm,
                arguments: parameters[1..].to_vec(),
            });
            let inputs = function.block(arm).unwrap().parameters.clone();
            let other = value(inputs[1 - index]);
            let selected = value(inputs[index]);
            function
                .append_instruction(
                    arm,
                    Operation::Drop { owner: other },
                    vec![],
                    origin.clone(),
                )
                .unwrap();
            let payload = if index == 0 && matches!(mutation, Mutation::InvalidPack) {
                condition
            } else {
                selected
            };
            let (_, packed) = function
                .append_instruction(
                    arm,
                    Operation::PackScopedOwningCallable { payload },
                    vec![EntityType::Value(carrier)],
                    origin.clone(),
                )
                .unwrap();
            function
                .append_instruction(
                    arm,
                    Operation::DirectCall {
                        callee: worker,
                        receiver: None,
                        arguments: packed,
                    },
                    vec![],
                    origin.clone(),
                )
                .unwrap();
            function
                .set_terminator(
                    arm,
                    TerminatorKind::Return { values: vec![] },
                    origin.clone(),
                )
                .unwrap();
        }
        let [when_true, when_false]: [Edge; 2] = edges.try_into().unwrap();
        function
            .set_terminator(
                entry,
                TerminatorKind::Conditional {
                    condition,
                    when_true,
                    when_false,
                },
                origin.clone(),
            )
            .unwrap();
        let function = module.function_mut(worker).unwrap();
        let body = function
            .add_block(vec![EntityType::Value(carrier)], origin.clone())
            .unwrap();
        let parameter = value(function.block(body).unwrap().parameters[0]);
        let mut emit = |operation| {
            function
                .append_instruction(body, operation, vec![], origin.clone())
                .unwrap()
                .0
        };
        let drop = || Operation::Drop { owner: parameter };
        if matches!(mutation, Mutation::DropBeforeInvoke) {
            emit(drop());
        }
        emit(Operation::CallableInvoke {
            callable: parameter,
            arguments: vec![],
        });
        let forged = match mutation {
            Mutation::MissingDrop | Mutation::DropBeforeInvoke => None,
            Mutation::DoubleDrop => {
                emit(drop());
                emit(drop());
                None
            }
            _ => Some(emit(drop())),
        };
        if matches!(mutation, Mutation::WrongOwner) {
            function.instructions[forged.unwrap().index()].operation =
                Operation::Drop { owner: wrong_owner };
        }
        function
            .set_terminator(body, TerminatorKind::Return { values: vec![] }, origin)
            .unwrap();
        (program, parameter)
    }

    fn relay_fixture() -> (Program, FunctionId, FunctionId, FunctionId, InstructionId) {
        let (mut program, _) = fixture(Mutation::None);
        let module = &mut program.modules[0];
        let worker = module.functions[0].id;
        let driver = module.functions[1].id;
        let origin = module.functions[0].origin.clone();
        let carrier = module.scoped_owning_callable_type().unwrap();
        let mut errors = Vec::new();
        verify_scopes(module, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");

        // Preserve each original Pack -> direct ingress and the actual terminal.
        // The new Unit-returning relay passes its existing formal without repack
        // or local Drop. Today this edge has no sealed contract.
        let relay = module
            .add_function("relay", vec![], origin.clone())
            .unwrap();
        for inst in &mut module.function_mut(driver).unwrap().instructions {
            if let Operation::DirectCall { callee, .. } = &mut inst.operation {
                assert_eq!(*callee, worker);
                *callee = relay;
            }
        }

        let function = module.function_mut(relay).unwrap();
        let body = function
            .add_block(vec![EntityType::Value(carrier)], origin.clone())
            .unwrap();
        let formal = function.block(body).unwrap().parameters[0];
        let (forward, _) = function
            .append_instruction(
                body,
                Operation::DirectCall {
                    callee: worker,
                    receiver: None,
                    arguments: vec![formal],
                },
                vec![],
                origin.clone(),
            )
            .unwrap();
        function
            .set_terminator(body, TerminatorKind::Return { values: vec![] }, origin)
            .unwrap();

        (program, driver, relay, worker, forward)
    }

    #[test]
    fn scoped_owning_callable_refuses_forwarding_an_already_owned_formal() {
        let (program, _, relay, _, forward) = relay_fixture();
        let module = &program.modules[0];
        let mut errors = Vec::new();
        verify_scopes(module, &mut errors);
        for expected in [
            VerifyLocation::Instruction(forward),
            VerifyLocation::Function(relay),
        ] {
            assert!(
                errors.iter().any(|error| error.location == expected
                    && matches!(
                        error.kind,
                        VerifyErrorKind::OperationContract {
                            reason: "scoped owning callable cannot escape its sealed pack or direct worker"
                        }
                    )),
                "{errors:?}"
            );
        }
    }

    /// These identities stand in for the yet-unpublished typed source-plan
    /// transaction. The receipt below never confers ownership or enables SSA.
    #[derive(Clone, Copy)]
    struct RelayTransition {
        driver: FunctionId,
        pack: InstructionId,
        ingress: InstructionId,
        packed_owner: EntityId,
        relay: FunctionId,
        relay_formal: EntityId,
        relay_ordinal: usize,
        forward: InstructionId,
        terminal: FunctionId,
        terminal_formal: EntityId,
        terminal_ordinal: usize,
    }

    fn verify_fixture_relay_transition(module: &Module, proof: RelayTransition) -> bool {
        let unit_formal = |function: &Function, formal, ordinal| {
            if function.receiver.is_some()
                || function.borrow_return.is_some()
                || function.carrier_return.is_some()
                || function.never_returns
                || !function.return_types.is_empty()
                || ordinal != 0
            {
                return None;
            }
            let [entry] = function.blocks.as_slice() else {
                return None;
            };
            (entry.parameters.as_slice() == [formal]
                && is_carrier(module, function, formal)
                && matches!(entry.terminator.as_ref().map(|term| &term.kind),
                    Some(TerminatorKind::Return { values }) if values.is_empty()))
            .then(|| entry.instructions.clone())
        };
        let audit = || -> Option<()> {
            let driver = module.function(proof.driver)?;
            let relay = module.function(proof.relay)?;
            let terminal = module.function(proof.terminal)?;
            if proof.driver == proof.relay
                || proof.driver == proof.terminal
                || proof.relay == proof.terminal
            {
                return None;
            }
            let pack = driver.instruction(proof.pack)?;
            let ingress = driver.instruction(proof.ingress)?;
            let Operation::PackScopedOwningCallable { payload } = &pack.operation else {
                return None;
            };
            let pos = driver
                .block(pack.block)?
                .instructions
                .windows(2)
                .any(|pair| pair == [proof.pack, proof.ingress]);
            let ty = driver.entity(proof.packed_owner).map(|entity| entity.ty)?;
            if !pos
                || !packed_ingress_matches(
                    module,
                    driver,
                    PackedIngress {
                        pack: proof.pack,
                        call: proof.ingress,
                        callee: proof.relay,
                        owner: proof.packed_owner,
                        formal: proof.relay_formal,
                        ordinal: proof.relay_ordinal,
                    },
                )
                || !verify_pack(module, driver, *payload, &[ty])
                || !matches!(&ingress.operation, Operation::DirectCall { arguments, .. }
                    if arguments.len() == 1)
            {
                return None;
            }
            let source = unit_formal(relay, proof.relay_formal, proof.relay_ordinal)?;
            let target = unit_formal(terminal, proof.terminal_formal, proof.terminal_ordinal)?;
            let [invoke, drop] = target.as_slice() else {
                return None;
            };
            if source.as_slice() != [proof.forward]
                || relay.instructions.len() != 1
                || terminal.instructions.len() != 2
                || relay.entity(proof.relay_formal)?.ty
                    != terminal.entity(proof.terminal_formal)?.ty
            {
                return None;
            }
            let forward = relay.instruction(proof.forward)?;
            let invoke = terminal.instruction(*invoke)?;
            let drop = terminal.instruction(*drop)?;
            let terminal_owner = value(proof.terminal_formal);
            (forward.results.is_empty() && invoke.results.is_empty() && drop.results.is_empty()
                && matches!(&forward.operation, Operation::DirectCall { callee, receiver: None, arguments }
                    if *callee == proof.terminal && arguments.as_slice() == [proof.relay_formal])
                && matches!(&invoke.operation, Operation::CallableInvoke { callable, arguments }
                    if *callable == terminal_owner && arguments.is_empty())
                && matches!(drop.operation, Operation::Drop { owner } if owner == terminal_owner))
                .then_some(())
        };
        audit().is_some()
    }

    #[test]
    fn scoped_relay_fixture_requires_actual_source_and_exact_single_terminal_lifecycle() {
        let (mut program, driver, relay, terminal, forward) = relay_fixture();
        let module = &mut program.modules[0];
        let [first, second] = module
            .function(driver)
            .unwrap()
            .instructions
            .iter()
            .filter(|inst| matches!(inst.operation, Operation::PackScopedOwningCallable { .. }))
            .collect::<Vec<_>>()[..]
        else {
            panic!("fixture has two distinct packs")
        };
        let proof = RelayTransition {
            driver,
            relay,
            terminal,
            forward,
            pack: first.id,
            ingress: module.function(driver).unwrap().instructions[first.id.index() + 1].id,
            packed_owner: first.results[0],
            relay_formal: module.function(relay).unwrap().blocks[0].parameters[0],
            terminal_formal: module.function(terminal).unwrap().blocks[0].parameters[0],
            relay_ordinal: 0,
            terminal_ordinal: 0,
        };
        assert!(verify_fixture_relay_transition(module, proof));
        assert!(!verify_fixture_relay_transition(
            module,
            RelayTransition {
                ingress: second.id,
                ..proof
            }
        ));
        // Both packs have the same physical carrier type; a receipt for a
        // different producer or argument slot cannot be interchanged.
        assert!(!verify_fixture_relay_transition(
            module,
            RelayTransition {
                pack: second.id,
                ..proof
            }
        ));
        assert!(!verify_fixture_relay_transition(
            module,
            RelayTransition {
                relay_ordinal: 1,
                ..proof
            }
        ));
        assert!(!verify_fixture_relay_transition(
            module,
            RelayTransition {
                terminal_ordinal: 1,
                ..proof
            }
        ));
        assert!(!verify_fixture_relay_transition(
            module,
            RelayTransition {
                relay_formal: second.results[0],
                ..proof
            }
        ));

        let f = module.function_mut(relay).unwrap();
        let original_relay = f.clone();
        let block = f.blocks[0].id;
        let terminator = f.blocks[0].terminator.take().unwrap();
        f.append_instruction(
            block,
            Operation::Drop {
                owner: value(proof.relay_formal),
            },
            vec![],
            f.origin.clone(),
        )
        .unwrap();
        f.blocks[0].terminator = Some(terminator);
        assert!(!verify_fixture_relay_transition(module, proof));

        *module.function_mut(relay).unwrap() = original_relay;

        let f = module.function_mut(terminal).unwrap();
        let original_terminal = f.clone();
        f.blocks[0].instructions.remove(0);
        assert!(!verify_fixture_relay_transition(module, proof));

        *module.function_mut(terminal).unwrap() = original_terminal;
        module.function_mut(terminal).unwrap().instructions[0].operation = Operation::DirectCall {
            callee: relay,
            receiver: None,
            arguments: vec![proof.terminal_formal],
        };
        assert!(!verify_fixture_relay_transition(module, proof));
    }

    #[test]
    fn scoped_owning_callable_seals_two_layouts_into_one_affine_worker() {
        verify_program(&fixture(Mutation::None).0).unwrap();
        for mutation in [Mutation::DropBeforeInvoke, Mutation::DoubleDrop] {
            let (program, value) = fixture(mutation);
            let errors = verify_program(&program).unwrap_err().errors;
            assert!(
                errors
                    .iter()
                    .any(|error| error.kind == VerifyErrorKind::ValueUnavailable { value }),
                "{errors:?}"
            );
        }
        let (program, value) = fixture(Mutation::MissingDrop);
        let errors = verify_program(&program).unwrap_err().errors;
        assert!(
            errors
                .iter()
                .any(|error| error.kind == VerifyErrorKind::MissingOwnedExit { value }),
            "{errors:?}"
        );
        for mutation in [Mutation::WrongOwner, Mutation::InvalidPack] {
            let errors = verify_program(&fixture(mutation).0).unwrap_err().errors;
            assert!(
                errors.iter().any(|error| matches!(
                    error.kind,
                    VerifyErrorKind::OperationContract { .. } | VerifyErrorKind::WrongOwner
                )),
                "{errors:?}"
            );
        }
    }
}
