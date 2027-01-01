//! Reject unproved borrowed environments only at owned escape delivery boundaries.

pub(in crate::ssa) mod proof {
    use std::collections::BTreeMap;

    use super::TypeCaptures;
    use crate::ssa::verify::content_flow;
    use crate::ssa::{
        model::{
            ClosureCaptureOperand, EntityId, Function, Instruction, Operation, PlaceAccess,
            PlaceId, TerminatorKind, ValueId,
        },
        verify_ownership::{AliasRoots, all_entities, edges, root_exchange},
    };

    pub(super) type State = Vec<bool>;

    pub(super) struct ValueProof<'a> {
        function: &'a Function,
        defaults: State,
        projected: Vec<bool>,
        affected: BTreeMap<EntityId, Vec<(usize, bool)>>,
    }

    impl<'a> ValueProof<'a> {
        pub(super) fn new(function: &'a Function, types: &TypeCaptures) -> Self {
            // Keep Values first so delivery checks can still index directly by ValueId.
            let entities = all_entities(function);
            let defaults = entities
                .iter()
                .map(|entity| {
                    types.contains(
                        function
                            .entity(*entity)
                            .expect("verified entity")
                            .ty
                            .semantic_type(),
                    )
                })
                .collect::<Vec<_>>();
            let aliases = AliasRoots::compute(function);
            let projected = projected_places(function, &aliases);
            let mut affected = BTreeMap::new();
            for instruction in &function.instructions {
                let access = match instruction.operation {
                    Operation::Mutate { place, .. } => EntityId::Place(place),
                    Operation::HeapFieldReplace { receiver, .. }
                    | Operation::InlineFieldReplace { receiver, .. }
                    | Operation::LoanMutate { loan: receiver, .. }
                    | Operation::LoanReplace { loan: receiver, .. }
                    | Operation::ContainerAppendInout { loan: receiver, .. }
                    | Operation::ContainerMutateInout { loan: receiver, .. } => {
                        EntityId::Loan(receiver)
                    }
                    Operation::HeapFieldExchange { owner, .. }
                    | Operation::ContainerReplace { owner, .. }
                    | Operation::ContainerAppend { owner, .. }
                    | Operation::ContainerClear { owner, .. }
                    | Operation::ContainerRemoveAt { owner, .. }
                    | Operation::ContainerRemoveFirst { owner, .. }
                    | Operation::ContainerRemoveLast { owner, .. }
                    | Operation::ContainerInsertAt { owner, .. } => EntityId::Value(owner),
                    _ => continue,
                };
                affected.entry(access).or_insert_with(|| {
                    let exact_owners = match access {
                        EntityId::Place(place) if !projected[place.index()] => entities
                            .iter()
                            .filter_map(|entity| match entity {
                                EntityId::Value(owner)
                                    if aliases.overlap(access, *entity)
                                        && root_exchange::exact_place(
                                            function, *owner, place, &aliases,
                                        ) =>
                                {
                                    Some(*owner)
                                }
                                _ => None,
                            })
                            .collect::<Vec<_>>(),
                        _ => Vec::new(),
                    };
                    entities
                        .iter()
                        .enumerate()
                        .filter_map(|(index, entity)| {
                            if !defaults[index] || !aliases.overlap(access, *entity) {
                                return None;
                            }
                            let exact = match entity {
                                EntityId::Value(owner) => exact_owners.contains(owner),
                                EntityId::Place(place) => exact_owners.iter().any(|owner| {
                                    root_exchange::exact_inline_place(
                                        function, *owner, *place, &aliases,
                                    )
                                }),
                                _ => false,
                            };
                            Some((index, exact))
                        })
                        .collect()
                });
            }
            Self {
                function,
                defaults,
                projected,
                affected,
            }
        }

        pub(super) fn is_projected(&self, place: PlaceId) -> bool {
            self.projected[place.index()]
        }

        /// OR joins preserve proofs only when every incoming execution is known clean.
        pub(super) fn block_entries(&self) -> Vec<State> {
            let function = self.function;
            content_flow::block_entries(
                function,
                &self.defaults,
                |block, state| {
                    for id in &block.instructions {
                        self.apply(
                            function.instruction(*id).expect("verified instruction"),
                            state,
                        );
                    }
                    self.apply_terminator(
                        &block.terminator.as_ref().expect("verified terminator").kind,
                        state,
                    );
                },
                |edge, state| {
                    let target = function.block(edge.target).expect("verified target");
                    let rebound = edge
                        .arguments
                        .iter()
                        .zip(&target.parameters)
                        .map(|(argument, parameter)| {
                            (
                                content_index(function, *parameter),
                                state[content_index(function, *argument)],
                            )
                        })
                        .collect::<Vec<_>>();
                    let mut incoming = state.clone();
                    for (parameter, may_capture) in rebound {
                        incoming[parameter] = may_capture;
                    }
                    incoming
                },
                |previous, incoming| {
                    let mut changed = false;
                    for (previous, incoming) in previous.iter_mut().zip(incoming) {
                        if incoming && !*previous {
                            *previous = true;
                            changed = true;
                        }
                    }
                    changed
                },
            )
        }

        pub(super) fn apply(&self, instruction: &Instruction, state: &mut State) {
            let may = |value: ValueId| state[value.index()];
            let results = instruction
                .results
                .iter()
                .filter_map(|entity| match entity {
                    EntityId::Value(value) => Some(*value),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let proof = match &instruction.operation {
                Operation::FunctionAddress { .. } | Operation::NullableNull { .. } => Some(false),
                Operation::ClosureConstruct { captures, .. } => {
                    Some(captures.iter().any(|capture| match capture {
                        ClosureCaptureOperand::Shared(_) | ClosureCaptureOperand::Exclusive(_) => {
                            true
                        }
                        ClosureCaptureOperand::Owned(value) => may(*value),
                    }))
                }
                Operation::AggregateConstruct { fields, .. }
                | Operation::ContainerConstruct {
                    elements: fields, ..
                } => Some(fields.iter().copied().any(may)),
                Operation::TaggedConstruct { payload, .. }
                | Operation::HeapAllocate { payload, .. }
                | Operation::SharedAllocate { payload, .. } => Some(may(*payload)),
                Operation::NullableWrap { owner, .. }
                | Operation::NullableTake { owner, .. }
                | Operation::TaggedTake { owner, .. }
                | Operation::BoxUnbox { owner }
                | Operation::RootPlaceTake { owner, .. } => Some(may(*owner)),
                Operation::Copy { source } => Some(may(*source)),
                Operation::SharedRetain { owner }
                | Operation::SharedPayloadPlace { owner }
                | Operation::ContainerElementPlace { owner, .. } => {
                    Some(state[content_index(self.function, *owner)])
                }
                Operation::RootPlace { owner }
                | Operation::HeapPayloadPlace { owner }
                | Operation::TaggedPayloadPlace { owner, .. } => Some(may(*owner)),
                Operation::BorrowBegin { place, .. }
                | Operation::FieldPlace { base: place, .. } => {
                    Some(state[content_index(self.function, EntityId::Place(*place))])
                }
                Operation::SharedReborrow { source }
                | Operation::SharedLoanRebase { source, .. }
                | Operation::CallableViewOf { source }
                | Operation::RangeElementPlace { view: source, .. }
                | Operation::SharedFieldLoan { base: source, .. }
                | Operation::SharedHeapFieldLoan { base: source, .. }
                | Operation::SharedTaggedPayloadLoan { base: source, .. }
                | Operation::SharedHeapPayloadLoan { source }
                | Operation::SharedPayloadLoan { source } => {
                    Some(state[content_index(self.function, EntityId::Loan(*source))])
                }
                Operation::SharedReferenceFollow { .. } => None,
                Operation::Read { source } => Some(
                    state[content_index(
                        self.function,
                        match source {
                            PlaceAccess::Place(place) => EntityId::Place(*place),
                            PlaceAccess::Loan(loan) => EntityId::Loan(*loan),
                        },
                    )],
                ),
                Operation::AggregateProject { aggregate, .. }
                | Operation::AggregateExplode { aggregate }
                | Operation::AggregateCopyExplode { aggregate }
                    if !may(*aggregate) =>
                {
                    Some(false)
                }
                Operation::RootReplace {
                    owner, replacement, ..
                } => {
                    let old = may(*owner);
                    let replacement = may(*replacement);
                    state[results[0].index()] = replacement;
                    state[results[1].index()] = old;
                    return;
                }
                Operation::RootSwap { owners, .. } => {
                    let left = may(owners[0]);
                    let right = may(owners[1]);
                    state[results[0].index()] = right;
                    state[results[1].index()] = left;
                    return;
                }
                Operation::HeapFieldExchange { owner, .. } if !may(*owner) => Some(false),
                _ => None,
            };
            let write = match instruction.operation {
                Operation::Mutate { place, value } => Some((
                    EntityId::Place(place),
                    may(value),
                    !self.is_projected(place),
                )),
                Operation::HeapFieldReplace {
                    receiver, value, ..
                }
                | Operation::InlineFieldReplace {
                    receiver, value, ..
                }
                | Operation::LoanMutate {
                    loan: receiver,
                    value,
                }
                | Operation::LoanReplace {
                    loan: receiver,
                    value,
                }
                | Operation::ContainerAppendInout {
                    loan: receiver,
                    element: value,
                } => Some((EntityId::Loan(receiver), may(value), false)),
                Operation::ContainerMutateInout {
                    loan: receiver,
                    element: Some(value),
                    ..
                } => Some((EntityId::Loan(receiver), may(value), false)),
                Operation::HeapFieldExchange {
                    owner, replacement, ..
                } => Some((EntityId::Value(owner), may(replacement), false)),
                Operation::ContainerReplace { owner, value, .. } => {
                    Some((EntityId::Value(owner), may(value), false))
                }
                Operation::ContainerAppend { owner, element }
                | Operation::ContainerInsertAt { owner, element, .. } => {
                    Some((EntityId::Value(owner), may(element), false))
                }
                _ => None,
            };
            if let Some((access, replacement, whole_root)) = write {
                for (owner, exact) in &self.affected[&access] {
                    state[*owner] =
                        lang_codegen_kernel::closure_escape_gate::escape_write_next_state(
                            state[*owner],
                            replacement,
                            whole_root,
                            *exact,
                        );
                }
                if matches!(instruction.operation, Operation::Mutate { .. }) {
                    let target = content_index(self.function, access);
                    state[target] = self.defaults[target] && replacement;
                }
            }
            for result in &instruction.results {
                let index = content_index(self.function, *result);
                state[index] = lang_codegen_kernel::closure_escape_gate::escape_result_state(
                    self.defaults[index],
                    proof.is_some(),
                    proof.unwrap_or(false),
                );
            }
        }

        pub(super) fn apply_terminator(&self, terminator: &TerminatorKind, state: &mut State) {
            if let TerminatorKind::NullableBranch { owner, view, .. } = terminator {
                let view = content_index(self.function, EntityId::Loan(*view));
                state[view] = self.defaults[view] && state[owner.index()];
            }
        }
    }

    pub(in crate::ssa) fn content_index(function: &Function, entity: EntityId) -> usize {
        match entity {
            EntityId::Value(value) => value.index(),
            EntityId::Place(place) => function.values.len() + place.index(),
            EntityId::Loan(loan) => function.values.len() + function.places.len() + loan.index(),
        }
    }

    /// A mixed root/projected CFG join is a possible storage write, never a proven local root.
    pub(in crate::ssa) fn projected_places(function: &Function, aliases: &AliasRoots) -> Vec<bool> {
        let mut projected = vec![false; function.places.len()];
        let mut incoming = vec![false; function.places.len()];
        for block in &function.blocks {
            for edge in edges(&block.terminator.as_ref().expect("verified terminator").kind) {
                for parameter in &function
                    .block(edge.target)
                    .expect("verified target")
                    .parameters
                {
                    if let EntityId::Place(place) = parameter {
                        incoming[place.index()] = true;
                    }
                }
            }
        }
        for block in &function.blocks {
            for parameter in &block.parameters {
                if let EntityId::Place(place) = parameter {
                    projected[place.index()] =
                        lang_codegen_kernel::closure_escape_gate::entry_place_is_projected(
                            incoming[place.index()],
                            aliases.overlap(EntityId::Place(*place), EntityId::Place(*place)),
                        );
                }
            }
        }
        for instruction in &function.instructions {
            if matches!(
                instruction.operation,
                Operation::FieldPlace { .. }
                    | Operation::ContainerElementPlace { .. }
                    | Operation::RangeElementPlace { .. }
                    | Operation::TaggedPayloadPlace { .. }
                    | Operation::HeapPayloadPlace { .. }
                    | Operation::SharedPayloadPlace { .. }
            ) {
                let EntityId::Place(place) = instruction.results[0] else {
                    unreachable!("verified place result")
                };
                projected[place.index()] = true;
            }
        }
        loop {
            let mut changed = false;
            for block in &function.blocks {
                for edge in edges(&block.terminator.as_ref().expect("verified terminator").kind) {
                    for (argument, parameter) in edge.arguments.iter().zip(
                        &function
                            .block(edge.target)
                            .expect("verified target")
                            .parameters,
                    ) {
                        if let (EntityId::Place(argument), EntityId::Place(parameter)) =
                            (argument, parameter)
                            && projected[argument.index()]
                            && !projected[parameter.index()]
                        {
                            projected[parameter.index()] = true;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        projected
    }
}

use std::collections::VecDeque;

use crate::ssa::{
    model::{
        ClosureCaptureMode, EntityId, Function, Module, Operation, SsaTypeId, SsaTypeKind,
        TerminatorKind,
    },
    verify::{VerifyError, VerifyErrorKind, VerifyLocation},
};

#[cfg(test)]
mod graph_tests {
    use super::*;
    use crate::ssa::model::{ClosureCaptureType, Program};

    fn borrowed(module: &mut Module) -> SsaTypeId {
        let integer = module.intern_type(SsaTypeKind::Integer {
            bits: 32,
            signed: true,
        });
        let reference = module
            .add_shared_reference_type(integer)
            .expect("reference");
        let environment = module
            .add_aggregate_type("Env", vec![reference])
            .expect("environment");
        module
            .add_concrete_closure_type(
                "Borrowed",
                vec![],
                vec![],
                environment,
                vec![ClosureCaptureType {
                    mode: ClosureCaptureMode::Shared,
                    ty: integer,
                }],
            )
            .expect("closure")
    }

    #[test]
    fn capture_type_graph_deep_storage_uses_iteration_and_visits_each_edge_once() {
        let mut program = Program::default();
        let id = program.add_module("deep-capture-types");
        let module = program.module_mut(id).expect("module");
        let mut current = borrowed(module);
        // This is an IR type-classification test, not a claim of source/native deep-layout support.
        for index in 0..2000 {
            current = module
                .add_aggregate_type(format!("Layer{index}"), vec![current])
                .expect("layer");
        }
        let proof = TypeCaptures::compute(module);
        assert!(proof.contains(current));
        assert_eq!(proof.stats.node_visits, 2004);
        assert_eq!(proof.stats.storage_edge_visits, 2001);
        assert_eq!(proof.stats.propagation_edge_visits, 2000);
    }

    #[test]
    fn capture_type_graph_shared_dag_counts_storage_edges_instead_of_expanding_paths() {
        let mut program = Program::default();
        let id = program.add_module("shared-capture-types");
        let module = program.module_mut(id).expect("module");
        let mut current = borrowed(module);
        // Each layer has two paths to one existing identity, never two newly cloned subgraphs.
        for index in 0..256 {
            current = module
                .add_aggregate_type(format!("Pair{index}"), vec![current, current])
                .expect("pair");
        }
        let proof = TypeCaptures::compute(module);
        assert!(proof.contains(current));
        assert_eq!(proof.stats.node_visits, 260);
        assert_eq!(proof.stats.storage_edge_visits, 513);
        assert_eq!(proof.stats.propagation_edge_visits, 512);
    }

    #[test]
    fn capture_type_graph_owner_cycles_reach_a_fixed_point_and_clean_cycles_stay_clean() {
        let mut program = Program::default();
        let id = program.add_module("recursive-capture-types");
        let module = program.module_mut(id).expect("module");
        let closure = borrowed(module);
        let owner = module.declare_heap_owner("Recursive").expect("owner");
        let payload = module
            .add_aggregate_type("Payload", vec![owner, closure])
            .expect("payload");
        module
            .define_heap_owner(owner, payload)
            .expect("recursive payload");
        let clean_owner = module
            .declare_heap_owner("CleanRecursive")
            .expect("clean owner");
        let clean_payload = module
            .add_aggregate_type("CleanPayload", vec![clean_owner])
            .expect("clean payload");
        module
            .define_heap_owner(clean_owner, clean_payload)
            .expect("clean recursive payload");
        let proof = TypeCaptures::compute(module);
        assert!(proof.contains(owner));
        assert!(proof.contains(payload));
        assert!(!proof.contains(clean_owner));
        assert!(!proof.contains(clean_payload));
        assert_eq!(proof.stats.node_visits, 8);
        assert_eq!(proof.stats.storage_edge_visits, 6);
        assert_eq!(proof.stats.propagation_edge_visits, 3);
    }

    #[test]
    fn capture_type_graph_does_not_treat_signatures_or_reference_targets_as_owned_storage() {
        let mut program = Program::default();
        let id = program.add_module("capture-storage-boundaries");
        let module = program.module_mut(id).expect("module");
        let closure = borrowed(module);
        let pointer = module
            .add_function_pointer_type(vec![closure], vec![closure])
            .expect("pointer signature");
        let reference = module
            .add_shared_reference_type(closure)
            .expect("reference target");
        let wrapper = module
            .add_aggregate_type("LeafWrapper", vec![pointer, reference])
            .expect("wrapper");
        let proof = TypeCaptures::compute(module);
        assert!(proof.contains(closure));
        for leaf in [pointer, reference, wrapper] {
            assert!(!proof.contains(leaf));
        }
        assert_eq!(proof.stats.node_visits, 7);
        assert_eq!(proof.stats.storage_edge_visits, 3);
        assert_eq!(proof.stats.propagation_edge_visits, 0);
    }
}

const REASON: &str = "borrowed closure cannot escape through owned value delivery";

pub(in crate::ssa) struct TypeCaptures {
    may_contain: Vec<bool>,
    narrow_writers: std::collections::BTreeMap<
        crate::ssa::model::FunctionId,
        (crate::ssa::model::InstructionId, crate::ssa::model::LoanId),
    >,
    #[cfg(test)]
    stats: ClassificationStats,
}

#[cfg(test)]
#[derive(Default)]
struct ClassificationStats {
    node_visits: usize,
    storage_edge_visits: usize,
    propagation_edge_visits: usize,
}

impl TypeCaptures {
    /// The module's type and deinit checks must have succeeded before indexing storage edges.
    pub(in crate::ssa) fn compute(module: &Module) -> Self {
        let mut parents = vec![Vec::new(); module.types.len()];
        let mut may_contain = vec![false; module.types.len()];
        let mut pending = VecDeque::new();
        #[cfg(test)]
        let mut stats = ClassificationStats::default();
        for (index, kind) in module.types.iter().enumerate() {
            #[cfg(test)]
            {
                stats.node_visits += 1;
            }
            let children = match kind {
                SsaTypeKind::Aggregate { fields, .. } => fields.clone(),
                SsaTypeKind::TaggedUnion { variants, .. } => variants.clone(),
                SsaTypeKind::HeapOwner { payload, .. }
                | SsaTypeKind::SharedOwner { payload, .. } => payload.iter().copied().collect(),
                SsaTypeKind::NullableHandle { inner }
                | SsaTypeKind::InlineNullable { inner, .. } => vec![*inner],
                SsaTypeKind::SequentialContainer { element, .. } => vec![*element],
                SsaTypeKind::ConcreteClosure { captures, .. } => {
                    if captures
                        .iter()
                        .any(|capture| capture.mode != ClosureCaptureMode::Owned)
                    {
                        may_contain[index] = true;
                        pending.push_back(index);
                    }
                    captures
                        .iter()
                        .filter(|capture| capture.mode == ClosureCaptureMode::Owned)
                        .map(|capture| capture.ty)
                        .collect()
                }
                _ => Vec::new(),
            };
            for child in children {
                parents[child.index()].push(index);
                #[cfg(test)]
                {
                    stats.storage_edge_visits += 1;
                }
            }
        }
        while let Some(child) = pending.pop_front() {
            for parent in &parents[child] {
                #[cfg(test)]
                {
                    stats.propagation_edge_visits += 1;
                }
                if !may_contain[*parent] {
                    may_contain[*parent] = true;
                    pending.push_back(*parent);
                }
            }
        }
        Self {
            may_contain,
            narrow_writers: Default::default(),
            #[cfg(test)]
            stats,
        }
    }

    pub(in crate::ssa) fn with_narrow_writers(
        mut self,
        verified: std::collections::BTreeMap<
            crate::ssa::model::FunctionId,
            (crate::ssa::model::InstructionId, crate::ssa::model::LoanId),
        >,
    ) -> Self {
        self.narrow_writers = verified;
        self
    }

    pub(in crate::ssa) fn narrow_writer(
        &self,
        function: crate::ssa::model::FunctionId,
    ) -> Option<(crate::ssa::model::InstructionId, crate::ssa::model::LoanId)> {
        self.narrow_writers.get(&function).copied()
    }

    pub(in crate::ssa) fn contains(&self, ty: SsaTypeId) -> bool {
        self.may_contain[ty.index()]
    }
}

pub(in crate::ssa) fn verify(
    function: &Function,
    types: &TypeCaptures,
    errors: &mut Vec<VerifyError>,
) {
    if !function
        .values
        .iter()
        .chain(&function.loans)
        .any(|entity| types.contains(entity.ty.semantic_type()))
    {
        return;
    }
    let proof = proof::ValueProof::new(function, types);
    let entries = proof.block_entries();
    for block in &function.blocks {
        let mut state = entries[block.id.index()].clone();
        for id in &block.instructions {
            let instruction = function.instruction(*id).expect("verified instruction");
            let may = |value: crate::ssa::model::ValueId| state[value.index()];
            let escapes = match &instruction.operation {
                Operation::DirectCall {
                    receiver,
                    arguments,
                    ..
                } => receiver
                    .iter()
                    .chain(arguments)
                    .any(|argument| matches!(argument, EntityId::Value(value) if may(*value))),
                Operation::BorrowCall { arguments, .. }
                | Operation::RangeCall { arguments, .. }
                | Operation::CallableInvoke { arguments, .. }
                | Operation::CallableInvokeView { arguments, .. } => arguments
                    .iter()
                    .any(|argument| matches!(argument, EntityId::Value(value) if may(*value))),
                Operation::AggregateConstruct { fields, .. } => fields.iter().copied().any(may),
                Operation::ContainerConstruct { elements, .. } => elements.iter().copied().any(may),
                Operation::TaggedConstruct { payload, .. }
                | Operation::HeapAllocate { payload, .. }
                | Operation::SharedAllocate { payload, .. } => may(*payload),
                Operation::HeapFieldReplace { value, .. }
                | Operation::InlineFieldReplace { value, .. }
                | Operation::ContainerReplace { value, .. }
                | Operation::ContainerAppend { element: value, .. }
                | Operation::ContainerAppendInout { element: value, .. }
                | Operation::ContainerMutateInout {
                    element: Some(value),
                    ..
                }
                | Operation::ContainerInsertAt { element: value, .. } => may(*value),
                // Source admission defers closure storage swaps. Keep raw SSA from
                // moving borrowed environments into a previously clean container.
                Operation::ProjectedSwap {
                    loans: [loan, _], ..
                }
                | Operation::InoutExchange { loan, .. } => function
                    .entity(EntityId::Loan(*loan))
                    .is_some_and(|loan| types.contains(loan.ty.semantic_type())),
                Operation::HeapFieldExchange { replacement, .. }
                | Operation::HeapReceiverFieldExchange { replacement, .. } => may(*replacement),
                Operation::Mutate { place, value } => {
                    lang_codegen_kernel::closure_escape_gate::mutate_place_escapes(
                        proof.is_projected(*place),
                        may(*value),
                    )
                }
                Operation::LoanMutate { value, .. } | Operation::LoanReplace { value, .. } => {
                    may(*value)
                }
                _ => false,
            };
            if escapes {
                errors.push(VerifyError {
                    kind: VerifyErrorKind::OperationContract { reason: REASON },
                    location: VerifyLocation::Instruction(instruction.id),
                    origin: Some(instruction.origin.clone()),
                });
            }
            proof.apply(instruction, &mut state);
        }
        let terminator = block.terminator.as_ref().expect("verified terminator");
        proof.apply_terminator(&terminator.kind, &mut state);
        if let TerminatorKind::Return { values } = &terminator.kind
            && values.iter().any(|value| state[value.index()])
        {
            errors.push(VerifyError {
                kind: VerifyErrorKind::OperationContract { reason: REASON },
                location: VerifyLocation::Terminator(block.id),
                origin: Some(terminator.origin.clone()),
            });
        }
    }
}
