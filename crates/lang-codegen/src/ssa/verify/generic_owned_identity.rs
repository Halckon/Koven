//! RCB05 independent physical identity verification after ordinary whole-SSA
//! verification. Only an authenticated ordinary source receipt and existing
//! concrete CallableAbi can select this narrow route, never a scoped-owner
//! exception or a model-only test proof.
use super::*;
#[cfg(test)]
use crate::ssa::lowering_support::callable_instances::{
    CallableArena, CallableKey, CallableToken, SourceIdentity, SourceToken,
};
use crate::ssa::model::{
    ClosureCaptureMode, ClosureCaptureOperand, LoanKind, Operation, Ownership, ValueId,
};
use lang_frontend::source::Span;
#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct SourceSpans {
    pub(in crate::ssa) caller: Span,
    pub(in crate::ssa) worker: Span,
    pub(in crate::ssa) formal: Span,
    pub(in crate::ssa) returned: Span,
    pub(in crate::ssa) captured: Span,
    /// Independently authored concrete constructor argument, not a same-type
    /// payload inferred from the actual allocation.
    pub(in crate::ssa) capture_scalar: Span,
    pub(in crate::ssa) capture_value: i128,
    pub(in crate::ssa) formation: Span,
    pub(in crate::ssa) capture_reference: Span,
    pub(in crate::ssa) member_read: Span,
    pub(in crate::ssa) thunk_return: Span,
    pub(in crate::ssa) ingress: Span,
    pub(in crate::ssa) reads: [Span; 2],
    pub(in crate::ssa) print: Span,
    /// Genuine source layout for interpolation; the old model fixture has
    /// no real interpolation AST and uses its separate two-append oracle.
    pub(in crate::ssa) actual_interpolation: Option<[Span; 2]>,
    pub(in crate::ssa) drop_origin: Span,
    pub(in crate::ssa) lexical_exit: Span,
    pub(in crate::ssa) tail: Span,
}

/// Existing concrete representation selected for one exact source token.
/// No layout equality can substitute for token or source identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct ConcreteCallable {
    pub(in crate::ssa) layout: SsaTypeId,
    pub(in crate::ssa) thunk: FunctionId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct IdentitySignature<T> {
    token: T,
    caller: FunctionId,
    worker: FunctionId,
    concrete: ConcreteCallable,
    captured_type: SsaTypeId,
    captured_payload: SsaTypeId,
    environment: SsaTypeId,
    returned_scalar: SsaTypeId,
    source: SourceSpans,
}

#[cfg(test)]
impl IdentitySignature<CallableToken> {
    /// Bind the independently selected ingress and return tokens to the same
    /// actual arena lambda, exact worker slot, and existing concrete layout.
    /// This function does not intern a new layout or mutate any generic guard.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn freeze<K: SourceIdentity, E: Clone + Ord>(
        module: &Module,
        arena: &CallableArena<K, E>,
        sources: &BTreeMap<SourceToken, FunctionId>,
        layouts: &BTreeMap<CallableToken, ConcreteCallable>,
        caller: SourceToken,
        worker: SourceToken,
        formation: &E,
        parameter_token: CallableToken,
        return_token: CallableToken,
        source: SourceSpans,
    ) -> Option<Self> {
        if caller == worker || parameter_token != return_token {
            return None;
        }
        arena.source(caller)?;
        if arena.source(worker)?.callable_arguments() != [(0, parameter_token)]
            || !matches!(arena.callable(parameter_token), Some(CallableKey::Lambda {owner, expression})
                if *owner==caller && expression==formation)
        {
            return None;
        }
        let caller = *sources.get(&caller)?;
        let worker = *sources.get(&worker)?;
        let concrete = *layouts.get(&parameter_token)?;
        Self::freeze_physical(module, caller, worker, concrete, parameter_token, source)
    }
}

impl<T: Copy + Eq> IdentitySignature<T> {
    fn freeze_physical(
        module: &Module,
        caller: FunctionId,
        worker: FunctionId,
        concrete: ConcreteCallable,
        parameter_token: T,
        source: SourceSpans,
    ) -> Option<Self> {
        if caller == worker
            || concrete.thunk == worker
            || concrete.thunk == caller
            || caller.module() != module.id
            || worker.module() != module.id
            || concrete.thunk.module() != module.id
        {
            return None;
        }
        module.function(caller)?;
        module.function(worker)?;
        if module.function(concrete.thunk)?.origin != Origin::Source(source.formation) {
            return None;
        }
        let Some(SsaTypeKind::ConcreteClosure {
            signature,
            captures,
            environment,
            ..
        }) = module.type_kind(concrete.layout)
        else {
            return None;
        };
        let [capture] = captures.as_slice() else {
            return None;
        };
        let [returned_scalar] = signature.returns.as_slice() else {
            return None;
        };
        if !signature.parameters.is_empty()
            || signature.never_returns
            || capture.mode != ClosureCaptureMode::Owned
            || module.type_ownership(capture.ty) != Some(Ownership::MoveOnly)
            || module.type_ownership(concrete.layout) != Some(Ownership::MoveOnly)
            || module.type_kind(*returned_scalar)
                != Some(&SsaTypeKind::Integer {
                    bits: 32,
                    signed: true,
                })
            || !matches!(module.type_kind(*environment), Some(SsaTypeKind::Aggregate {fields,ownership:Ownership::MoveOnly,..})
                if fields.as_slice()==[capture.ty])
        {
            return None;
        }
        let Some(SsaTypeKind::HeapOwner {
            payload: Some(captured_payload),
            boxed: false,
            ..
        }) = module.type_kind(capture.ty)
        else {
            return None;
        };
        module.deinit(capture.ty)?;
        if !matches!(module.type_kind(*captured_payload),Some(SsaTypeKind::Aggregate {fields,..})
            if fields.as_slice()==[*returned_scalar])
            || i32::try_from(source.capture_value).is_err()
        {
            return None;
        }
        let file = source.caller.source_id();
        // The approved contract is same-source, not simply same layout.
        if [
            source.worker,
            source.formal,
            source.returned,
            source.captured,
            source.capture_scalar,
            source.formation,
            source.capture_reference,
            source.member_read,
            source.thunk_return,
            source.ingress,
            source.reads[0],
            source.reads[1],
            source.print,
            source.drop_origin,
            source.lexical_exit,
            source.tail,
        ]
        .iter()
        .any(|span| span.source_id() != file)
        {
            return None;
        }
        let contains = |outer: Span, inner: Span| {
            outer.source_id() == inner.source_id()
                && outer.start() <= inner.start()
                && inner.end() <= outer.end()
        };
        if !contains(source.worker, source.formal)
            || !contains(source.worker, source.returned)
            || !contains(source.caller, source.lexical_exit)
            || !contains(source.caller, source.tail)
            || !contains(source.captured, source.capture_scalar)
            || !contains(source.formation, source.member_read)
            || !contains(source.member_read, source.capture_reference)
            || !contains(source.formation, source.thunk_return)
            || [
                source.captured,
                source.formation,
                source.ingress,
                source.reads[0],
                source.reads[1],
                source.print,
                source.drop_origin,
            ]
            .iter()
            .any(|span| !contains(source.lexical_exit, *span))
            || !contains(source.print, source.reads[0])
            || !contains(source.print, source.reads[1])
            || source.reads[0].end() > source.reads[1].start()
            || source.ingress.end() > source.reads[0].start()
            || source.lexical_exit.end() > source.tail.start()
        {
            return None;
        }
        Some(Self {
            token: parameter_token,
            caller,
            worker,
            concrete,
            captured_type: capture.ty,
            captured_payload: *captured_payload,
            environment: *environment,
            returned_scalar: *returned_scalar,
            source,
        })
    }

    fn parameter(self) -> EntityType {
        EntityType::Value(self.concrete.layout)
    }
    fn returns(self) -> [SsaTypeId; 1] {
        [self.concrete.layout]
    }
}

/// Model identities emitted for the already-selected source receipt. Each must
/// be independently recovered from the actual SSA below; none is trusted alone.
#[derive(Clone, Copy, Debug)]
struct EmittedIdentity<T> {
    token: T,
    capture: ValueId,
    formation: InstructionId,
    ingress: InstructionId,
    reads: [InstructionId; 2],
    print: InstructionId,
    drop: InstructionId,
    tail: InstructionId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Use {
    Instruction(InstructionId),
    Terminator(BlockId),
}

/// One index built from the same immutable globally verified module, not a
/// rescan per relay, callable, or candidate.
struct PhysicalIndex<'a> {
    module: &'a Module,
    incoming: HashMap<FunctionId, Vec<InstructionId>>,
    addressed: HashSet<FunctionId>,
    uses: HashMap<EntityId, Vec<Use>>,
    positions: HashMap<InstructionId, (BlockId, usize)>,
}

impl<'a> PhysicalIndex<'a> {
    fn from_verified(verified: &'a VerifiedProgram<'_>, module: ModuleId) -> Option<Self> {
        let module = verified.program().module(module)?;
        let mut index = Self {
            module,
            incoming: Default::default(),
            addressed: Default::default(),
            uses: Default::default(),
            positions: Default::default(),
        };
        for function in &module.functions {
            for block in &function.blocks {
                for (position, &inst) in block.instructions.iter().enumerate() {
                    let row = function.instruction(inst)?;
                    if index.positions.insert(inst, (block.id, position)).is_some() {
                        return None;
                    }
                    match row.operation {
                        Operation::DirectCall { callee, .. } => {
                            index.incoming.entry(callee).or_default().push(inst)
                        }
                        Operation::FunctionAddress { target } => {
                            index.addressed.insert(target);
                        }
                        _ => {}
                    }
                    for operand in row.operation.entities() {
                        index
                            .uses
                            .entry(operand)
                            .or_default()
                            .push(Use::Instruction(inst));
                    }
                }
                for operand in block.terminator.as_ref()?.kind.entities() {
                    index
                        .uses
                        .entry(operand)
                        .or_default()
                        .push(Use::Terminator(block.id));
                }
            }
        }
        Some(index)
    }

    fn only_uses(&self, entity: EntityId, expected: &[Use]) -> bool {
        let Some(actual) = self.uses.get(&entity) else {
            return false;
        };
        // Each expected identity must occur once; repeated operand occurrences
        // are not silently deduplicated.
        actual.len() == expected.len()
            && expected
                .iter()
                .all(|entry| actual.iter().filter(|row| *row == entry).count() == 1)
    }

    fn exact_worker<T: Copy + Eq>(&self, signature: IdentitySignature<T>) -> Option<ValueId> {
        let worker = self.module.function(signature.worker)?;
        let [block] = worker.blocks.as_slice() else {
            return None;
        };
        let [EntityId::Value(formal)] = block.parameters.as_slice() else {
            return None;
        };
        let formal_entity = worker.entity(EntityId::Value(*formal))?;
        let term = block.terminator.as_ref()?;
        if worker.origin != Origin::Source(signature.source.worker)
            || formal_entity.origin != Origin::Source(signature.source.formal)
            || term.origin != Origin::Source(signature.source.returned)
            || worker.receiver.is_some()
            || worker.borrow_return.is_some()
            || worker.carrier_return.is_some()
            || worker.never_returns
            || worker.return_types.as_slice() != signature.returns()
            || formal_entity.ty != signature.parameter()
            || formal_entity.definition
                != (Definition::BlockParameter {
                    block: block.id,
                    index: 0,
                })
            || worker.values.len() != 1
            || !worker.places.is_empty()
            || !worker.loans.is_empty()
            || !worker.instructions.is_empty()
            || !block.instructions.is_empty()
            || term.abort.is_some()
            || !matches!(&term.kind,TerminatorKind::Return {values} if values.as_slice()==[*formal])
            || !self.only_uses(EntityId::Value(*formal), &[Use::Terminator(block.id)])
        {
            return None;
        }
        Some(*formal)
    }

    /// Exact thunk replay: one borrowed environment, one exact owned capture
    /// field loan, one actual heap-field read, close that loan, return THAT
    /// Int. A normal-valid same-typed constant is not this source operation.
    fn exact_thunk<T: Copy + Eq>(&self, signature: IdentitySignature<T>) -> Option<()> {
        let function = self.module.function(signature.concrete.thunk)?;
        let [block] = function.blocks.as_slice() else {
            return None;
        };
        let [env @ EntityId::Loan(env_value)] = block.parameters.as_slice() else {
            return None;
        };
        let [field, read, end] = block.instructions.as_slice() else {
            return None;
        };
        let (field, read, end) = (
            function.instruction(*field)?,
            function.instruction(*read)?,
            function.instruction(*end)?,
        );
        let [capture @ EntityId::Loan(capture_loan)] = field.results.as_slice() else {
            return None;
        };
        let [result @ EntityId::Value(scalar)] = read.results.as_slice() else {
            return None;
        };
        let term = block.terminator.as_ref()?;
        if function.origin != Origin::Source(signature.source.formation)
            || function.receiver.is_some()
            || function.borrow_return.is_some()
            || function.carrier_return.is_some()
            || function.never_returns
            || function.return_types.as_slice() != [signature.returned_scalar]
            || function.instructions.len() != 3
            || function.values.len() != 1
            || !function.places.is_empty()
            || function.loans.len() != 2
            || function.entity(*env)?.ty
                != (EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: signature.environment,
                })
            || field.origin != Origin::Source(signature.source.capture_reference)
            || !matches!(field.operation,Operation::SharedFieldLoan {base,field:0} if base==*env_value)
            || function.entity(*capture)?.ty
                != (EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: signature.captured_type,
                })
            || read.origin != Origin::Source(signature.source.member_read)
            || !matches!(read.operation,Operation::HeapFieldRead {receiver,field:0} if receiver==*capture_loan)
            || function.entity(*result)?.ty != EntityType::Value(signature.returned_scalar)
            || function.entity(*env)?.origin != Origin::Source(signature.source.formation)
            || function.entity(*capture)?.origin != field.origin
            || function.entity(*result)?.origin != read.origin
            || !matches!(end.origin, Origin::Source(span) if span.source_id()==signature.source.formation.source_id() && signature.source.formation.start()<=span.start() && span.end()<=signature.source.formation.end())
            || !matches!(end.operation,Operation::BorrowEnd {loan} if loan==*capture_loan)
            || !end.results.is_empty()
            || term.origin != Origin::Source(signature.source.thunk_return)
            || term.abort.is_some()
            || !matches!(&term.kind,TerminatorKind::Return {values} if values.as_slice()==[*scalar])
            || !self.only_uses(*env, &[Use::Instruction(field.id)])
            || !self.only_uses(
                *capture,
                &[Use::Instruction(read.id), Use::Instruction(end.id)],
            )
            || !self.only_uses(*result, &[Use::Terminator(block.id)])
        {
            return None;
        }
        Some(())
    }

    fn drop_after(
        &self,
        function: &Function,
        owner: ValueId,
        other: InstructionId,
    ) -> Option<InstructionId> {
        let entity = EntityId::Value(owner);
        let uses = self.uses.get(&entity)?;
        let [a, b] = uses.as_slice() else {
            return None;
        };
        let drop = match (*a, *b) {
            (Use::Instruction(x), Use::Instruction(y)) if x == other => y,
            (Use::Instruction(x), Use::Instruction(y)) if y == other => x,
            _ => return None,
        };
        let actual = function.instruction(drop)?;
        (matches!(actual.operation,Operation::Drop {owner:actual} if actual==owner)
            && actual.results.is_empty())
        .then_some(drop)
    }

    fn before(&self, left: InstructionId, right: InstructionId) -> bool {
        self.positions
            .get(&left)
            .zip(self.positions.get(&right))
            .is_some_and(|(&(a, p), &(b, q))| a == b && p < q)
    }

    fn defined_instruction(
        function: &Function,
        entity: EntityId,
    ) -> Option<&crate::ssa::model::Instruction> {
        let Definition::InstructionResult {
            instruction,
            index: 0,
        } = function.entity(entity)?.definition
        else {
            return None;
        };
        let row = function.instruction(instruction)?;
        (row.id == instruction && row.results.as_slice() == [entity]).then_some(row)
    }

    /// Recover the real final PrintString from its shared loan and exact
    /// StringAppend chain; the output derives from the two actual invoke
    /// results in source order. It is not just an arbitrary print anchor.
    #[cfg(test)]
    fn exact_output(
        &self,
        function: &Function,
        print: InstructionId,
        outputs: [EntityId; 2],
        retirement: InstructionId,
    ) -> Option<Vec<InstructionId>> {
        let print = function.instruction(print)?;
        let Operation::PrintString { value: loan } = print.operation else {
            return None;
        };
        let begin = Self::defined_instruction(function, EntityId::Loan(loan))?;
        let Operation::BorrowBegin {
            place,
            kind: LoanKind::Shared,
        } = begin.operation
        else {
            return None;
        };
        let root = Self::defined_instruction(function, EntityId::Place(place))?;
        let Operation::RootPlace { owner: accumulator } = root.operation else {
            return None;
        };
        let outer = Self::defined_instruction(function, EntityId::Value(accumulator))?;
        let Operation::StringAppend {
            owner: prefix,
            fragment: EntityId::Value(last),
        } = outer.operation
        else {
            return None;
        };
        let inner = Self::defined_instruction(function, EntityId::Value(prefix))?;
        let Operation::StringAppend {
            owner: first,
            fragment: EntityId::Value(space),
        } = inner.operation
        else {
            return None;
        };
        let (first_owner, last_owner, space_owner) = (first, last, space);
        let first = Self::defined_instruction(function, EntityId::Value(first_owner))?;
        let last = Self::defined_instruction(function, EntityId::Value(last_owner))?;
        let space = Self::defined_instruction(function, EntityId::Value(space_owner))?;
        if !matches!(first.operation,Operation::StringFromScalar {scalar} if EntityId::Value(scalar)==outputs[0])
            || !matches!(last.operation,Operation::StringFromScalar {scalar} if EntityId::Value(scalar)==outputs[1])
            || !matches!(&space.operation,Operation::StringLiteral {bytes,..} if bytes.as_slice()==b" ")
            || !print.results.is_empty()
            || !self.only_uses(outputs[0], &[Use::Instruction(first.id)])
            || !self.only_uses(outputs[1], &[Use::Instruction(last.id)])
            || !self.only_uses(EntityId::Value(first_owner), &[Use::Instruction(inner.id)])
            || !self.only_uses(EntityId::Value(prefix), &[Use::Instruction(outer.id)])
            || !self.only_uses(EntityId::Place(place), &[Use::Instruction(begin.id)])
        {
            return None;
        }
        let space_drop = self.drop_after(function, space_owner, inner.id)?;
        let last_drop = self.drop_after(function, last_owner, outer.id)?;
        let accumulator_drop = self.drop_after(function, accumulator, root.id)?;
        let [Use::Instruction(a), Use::Instruction(b)] =
            self.uses.get(&EntityId::Loan(loan))?.as_slice()
        else {
            return None;
        };
        let end = if *a == print.id {
            *b
        } else if *b == print.id {
            *a
        } else {
            return None;
        };
        if !matches!(function.instruction(end)?.operation,Operation::BorrowEnd {loan:actual} if actual==loan)
            || !self.before(inner.id, space_drop)
            || !self.before(space_drop, retirement)
            || !self.before(outer.id, last_drop)
            || !self.before(last_drop, retirement)
            || !self.before(print.id, end)
            || !self.before(end, accumulator_drop)
            || !self.before(accumulator_drop, retirement)
        {
            return None;
        }
        Some(vec![
            first.id,
            space.id,
            inner.id,
            space_drop,
            last.id,
            outer.id,
            last_drop,
            root.id,
            begin.id,
            print.id,
            end,
            accumulator_drop,
        ])
    }

    /// Independently recover the concrete linear transfer/return and the
    /// resulting holder's two read-only invocations, followed by lexical drop.
    fn authenticate<T: Copy + Eq>(
        &self,
        signature: IdentitySignature<T>,
        receipt: EmittedIdentity<T>,
    ) -> Option<Vec<InstructionId>> {
        self.exact_worker(signature)?;
        self.exact_thunk(signature)?;
        if receipt.token != signature.token
            || self.addressed.contains(&signature.worker)
            || self.incoming.get(&signature.worker)?.as_slice() != [receipt.ingress]
        {
            return None;
        }
        let caller = self.module.function(signature.caller)?;
        // This approved source shape has a single, straight-line caller. Any
        // future physical CFG with extra real blocks needs its own replay proof.
        let [block] = caller.blocks.as_slice() else {
            return None;
        };
        let term = block.terminator.as_ref()?;
        if caller.origin != Origin::Source(signature.source.caller)
            || term.abort.is_some()
            || !matches!(&term.kind,TerminatorKind::Return {values} if values.is_empty())
        {
            return None;
        }
        let ids = [
            receipt.formation,
            receipt.ingress,
            receipt.reads[0],
            receipt.reads[1],
            receipt.print,
            receipt.drop,
            receipt.tail,
        ];
        let spans = [
            signature.source.formation,
            signature.source.ingress,
            signature.source.reads[0],
            signature.source.reads[1],
            signature.source.print,
            signature.source.drop_origin,
            signature.source.tail,
        ];
        let mut previous = None;
        for (&id, &span) in ids.iter().zip(&spans) {
            let (actual_block, pos) = *self.positions.get(&id)?;
            let instruction = caller.instruction(id)?;
            if actual_block != block.id
                || instruction.id != id
                || instruction.block != block.id
                || instruction.origin != Origin::Source(span)
                || previous.is_some_and(|prior| prior >= pos)
            {
                return None;
            }
            previous = Some(pos);
        }
        let captured = caller.entity(EntityId::Value(receipt.capture))?;
        if captured.ty != EntityType::Value(signature.captured_type)
            || captured.origin != Origin::Source(signature.source.captured)
        {
            return None;
        }
        // The captured source value is an actual fresh class allocation, not
        // a same-typed arbitrary entry value substituted by a lowering bug.
        let Definition::InstructionResult {
            instruction: allocation,
            index: 0,
        } = captured.definition
        else {
            return None;
        };
        let allocate = caller.instruction(allocation)?;
        let Operation::HeapAllocate { owner, payload } = allocate.operation else {
            return None;
        };
        let (alloc_block, alloc_pos) = *self.positions.get(&allocation)?;
        let (_, formation_pos) = *self.positions.get(&receipt.formation)?;
        if allocate.id != allocation
            || allocate.block != block.id
            || alloc_block != block.id
            || alloc_pos >= formation_pos
            || allocate.origin != Origin::Source(signature.source.captured)
            || owner != signature.captured_type
            || allocate.results.as_slice() != [EntityId::Value(receipt.capture)]
            || caller.entity(EntityId::Value(payload))?.ty
                != EntityType::Value(signature.captured_payload)
        {
            return None;
        }
        let actual_payload = Self::defined_instruction(caller, EntityId::Value(payload))?;
        let Operation::AggregateConstruct { aggregate, fields } = &actual_payload.operation else {
            return None;
        };
        let [scalar] = fields.as_slice() else {
            return None;
        };
        let producer = Self::defined_instruction(caller, EntityId::Value(*scalar))?;
        if *aggregate != signature.captured_payload
            || actual_payload.origin != Origin::Source(signature.source.captured)
            || producer.origin != Origin::Source(signature.source.capture_scalar)
            || caller.entity(EntityId::Value(*scalar))?.ty
                != EntityType::Value(signature.returned_scalar)
            || !matches!(producer.operation,Operation::Constant(crate::ssa::model::ScalarConstant::Integer(value)) if value==signature.source.capture_value)
            || !self.only_uses(
                EntityId::Value(*scalar),
                &[Use::Instruction(actual_payload.id)],
            )
            || !self.only_uses(EntityId::Value(payload), &[Use::Instruction(allocation)])
        {
            return None;
        }
        let formation = caller.instruction(receipt.formation)?;
        let Operation::ClosureConstruct {
            closure,
            thunk,
            captures,
        } = &formation.operation
        else {
            return None;
        };
        let [formed @ EntityId::Value(_)] = formation.results.as_slice() else {
            return None;
        };
        let formed_data = caller.entity(*formed)?;
        if *closure != signature.concrete.layout
            || *thunk != signature.concrete.thunk
            || captures.as_slice() != [ClosureCaptureOperand::Owned(receipt.capture)]
            || formed_data.ty != signature.parameter()
            || formed_data.definition
                != (Definition::InstructionResult {
                    instruction: receipt.formation,
                    index: 0,
                })
            || !self.only_uses(
                EntityId::Value(receipt.capture),
                &[Use::Instruction(receipt.formation)],
            )
        {
            return None;
        }
        let ingress = caller.instruction(receipt.ingress)?;
        if !matches!(&ingress.operation,Operation::DirectCall {callee,receiver:None,arguments}
            if *callee==signature.worker && arguments.as_slice()==[*formed])
            || !self.only_uses(*formed, &[Use::Instruction(receipt.ingress)])
        {
            return None;
        }
        let [holder @ EntityId::Value(holder_value)] = ingress.results.as_slice() else {
            return None;
        };
        let holder_data = caller.entity(*holder)?;
        if *holder == *formed
            || holder_data.ty != signature.parameter()
            || holder_data.definition
                != (Definition::InstructionResult {
                    instruction: receipt.ingress,
                    index: 0,
                })
        {
            return None;
        }
        let mut outputs = Vec::new();
        for read in receipt.reads {
            let invoke = caller.instruction(read)?;
            let [result @ EntityId::Value(_)] = invoke.results.as_slice() else {
                return None;
            };
            let result_data = caller.entity(*result)?;
            if !matches!(&invoke.operation,Operation::CallableInvoke {callable,arguments}
                if *callable==*holder_value && arguments.is_empty())
                || result_data.ty != EntityType::Value(signature.returned_scalar)
                || result_data.definition
                    != (Definition::InstructionResult {
                        instruction: read,
                        index: 0,
                    })
            {
                return None;
            }
            outputs.push(*result);
        }
        let [one, two] = outputs.as_slice() else {
            return None;
        };
        if one == two {
            return None;
        }
        // A genuine source receipt never falls back to the model fixture's
        // shorter two-append representation.
        let mut effects = if signature.source.actual_interpolation.is_some() {
            self.exact_actual_output(caller, receipt, [*one, *two], signature.source)?
        } else {
            #[cfg(test)]
            {
                self.exact_output(caller, receipt.print, [*one, *two], receipt.drop)?
            }
            #[cfg(not(test))]
            return None;
        };
        let tail_effects =
            self.exact_tail(caller, receipt.tail, receipt.drop, signature.source.tail)?;
        let cleanup = caller.instruction(receipt.drop)?;
        if !matches!(cleanup.operation,Operation::Drop {owner} if owner==*holder_value)
            || !cleanup.results.is_empty()
            || !self.only_uses(
                *holder,
                &[
                    Use::Instruction(receipt.reads[0]),
                    Use::Instruction(receipt.reads[1]),
                    Use::Instruction(receipt.drop),
                ],
            )
        {
            return None;
        }
        effects.extend([
            producer.id,
            actual_payload.id,
            allocation,
            receipt.formation,
            receipt.ingress,
            receipt.reads[0],
            receipt.reads[1],
            receipt.drop,
        ]);
        // Each recovered intermediate effect belongs to this actual lexical
        // scope; the only outside effect is the exact tail print. The global
        // cover below also catches extra instructions with invented origins.
        let scope = signature.source.lexical_exit;
        for &id in &effects {
            if !matches!(caller.instruction(id)?.origin,Origin::Source(span)
                if span.source_id()==scope.source_id()&&scope.start()<=span.start()&&span.end()<=scope.end())
            {
                return None;
            }
        }
        effects.extend(tail_effects);
        Some(effects)
    }

    /// Only a complete disjoint caller cover can authorize the bounded
    /// physical shape. Route-local evidence alone never authorizes output or
    /// effects. All actual caller instructions must be covered exactly once,
    /// regardless of their origin, including interleaved twin test routes.
    /// O(Unit) total: constant-size replay per route plus one caller scan.
    fn authenticate_all<T: Copy + Eq>(
        &self,
        routes: &[(IdentitySignature<T>, EmittedIdentity<T>)],
    ) -> Option<()> {
        let mut covered = HashMap::<FunctionId, HashSet<InstructionId>>::new();
        for &(signature, receipt) in routes {
            let actual = self.authenticate(signature, receipt)?;
            let caller = covered.entry(signature.caller).or_default();
            for instruction in actual {
                if !caller.insert(instruction) {
                    return None;
                }
            }
        }
        if covered.is_empty() {
            return None;
        }
        for (id, covered) in covered {
            let caller = self.module.function(id)?;
            let [block] = caller.blocks.as_slice() else {
                return None;
            };
            if caller.instructions.len() != covered.len()
                || block.instructions.len() != covered.len()
                || !block.instructions.iter().all(|inst| covered.contains(inst))
            {
                return None;
            }
        }
        Some(())
    }
}

mod actual;
pub(in crate::ssa) use actual::{VerifiedActualIdentity, verify_actual_identity};
#[cfg(test)]
mod tests;
