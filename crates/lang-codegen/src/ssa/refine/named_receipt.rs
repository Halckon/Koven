//! Optional bounded protocol-3 verification. The existing producers alone emit effects.
mod emitted {
    use super::*;
    #[cfg(test)]
    mod ci_tests {
        //! CI-only synthetic corruption. Local validation compiles these tests but never runs them.
        use super::*;
        use crate::ssa::{model::Origin, unit_lower_test_support};
        use lang_frontend::{
            name_resolution::SourceUnitInput, source::SourceMap,
            type_checking::standard_environments,
        };
        use std::cell::RefCell;

        #[derive(Clone)]
        struct Snapshot {
            plans: Plans,
            function: Function,
            receipt: Receipt,
            span: Span,
        }
        thread_local! { static SNAPSHOTS: RefCell<Option<Vec<Snapshot>>> = const { RefCell::new(None) }; }

        pub(super) fn record(plans: &Plans, function: &Function, receipts: &[Receipt]) {
            SNAPSHOTS.with(|snapshots| {
                if let Some(snapshots) = snapshots.borrow_mut().as_mut() {
                    for receipt in receipts {
                        let Origin::Source(span) = function.origin else {
                            panic!("source fixture")
                        };
                        snapshots.push(Snapshot {
                            plans: plans.clone(),
                            function: function.clone(),
                            receipt: receipt.clone(),
                            span,
                        });
                    }
                }
            });
        }

        fn capture() -> Snapshot {
            let text = "fun inspect(value: String): Int = 1\nfun run(own source: String): Unit { inspect(source) }";
            let mut sources = SourceMap::new();
            let (source, parsed) =
                unit_lower_test_support::parsed(&mut sources, "ci-receipt.ko", text);
            let inputs = [SourceUnitInput::memory_document(source, &parsed)];
            let (environment, types) = standard_environments();
            let (names, typed, owned) =
                unit_lower_test_support::analyze(&sources, &inputs, &environment, &types);
            let entry = names
                .names()
                .index()
                .declarations()
                .iter()
                .find(|d| d.name() == "run")
                .unwrap()
                .id();
            SNAPSHOTS.with(|snapshots| *snapshots.borrow_mut() = Some(Vec::new()));
            crate::ssa::unit_lower::lower_scalar_unit_with_entry(
                &sources, &inputs, &names, &types, &typed, &owned, entry,
            )
            .unwrap();
            let mut snapshots = SNAPSHOTS.with(|snapshots| snapshots.borrow_mut().take().unwrap());
            assert_eq!(snapshots.len(), 1);
            snapshots.pop().unwrap()
        }

        /// Recheck exact actual append identities. This never emits or reconstructs SSA operations.
        fn checked(
            snapshot: &Snapshot,
            count: usize,
            duplicate: bool,
            rebind: bool,
        ) -> Result<Emitted, LoweringError> {
            let mut emitted = Emitted::new(&snapshot.plans, &snapshot.function, snapshot.span)?;
            let plan = &snapshot.plans.entries[0];
            let mut current: BTreeMap<_, _> = [plan.owner, plan.place, plan.loan]
                .into_iter()
                .map(Option::unwrap)
                .zip(snapshot.receipt.entities.iter().copied())
                .collect();
            for (role, id) in snapshot.receipt.instructions.iter().take(count).enumerate() {
                if rebind && role == 3 {
                    current.insert(plan.loan.unwrap(), snapshot.receipt.entities[0]);
                }
                let tag = Tag {
                    plan: 0,
                    role: u8::try_from(role).unwrap(),
                };
                emitted.statement(
                    &snapshot.plans,
                    tag,
                    &snapshot.function,
                    *id,
                    &current,
                    snapshot.span,
                )?;
                if duplicate && role == 2 {
                    emitted.statement(
                        &snapshot.plans,
                        tag,
                        &snapshot.function,
                        *id,
                        &current,
                        snapshot.span,
                    )?;
                }
            }
            Ok(emitted)
        }

        #[test]
        fn ci_only_foreign_catalog_receipt_is_rejected() {
            let first = capture();
            let second = capture();
            let mut emitted = checked(&first, 5, false, false).unwrap();
            assert_ne!(first.receipt.ids, second.receipt.ids);
            emitted.receipts[0].ids = second.receipt.ids;
            assert!(
                emitted
                    .finish(&first.plans, &first.function, first.span)
                    .is_err()
            );
        }

        #[test]
        fn ci_only_duplicate_or_missing_role_is_rejected() {
            let snapshot = capture();
            assert!(checked(&snapshot, 5, true, false).is_err());
            let emitted = checked(&snapshot, 4, false, false).unwrap();
            assert!(
                emitted
                    .finish(&snapshot.plans, &snapshot.function, snapshot.span)
                    .is_err()
            );
            let mut plans = snapshot.plans.clone();
            plans.entries[0].stage = 4;
            assert!(
                plans
                    .finish(
                        &[plans.entries[0].drop_index].into_iter().collect(),
                        snapshot.span
                    )
                    .is_err()
            );
        }

        #[test]
        fn ci_only_rebound_slot_or_wrong_callee_is_rejected() {
            let mut snapshot = capture();
            assert!(checked(&snapshot, 5, false, true).is_err());
            let id = snapshot.receipt.instructions[2];
            let instruction = snapshot
                .function
                .instructions
                .iter_mut()
                .find(|i| i.id == id)
                .unwrap();
            let Operation::DirectCall { callee, .. } = &mut instruction.operation else {
                panic!("actual call")
            };
            *callee = snapshot.function.id;
            assert!(checked(&snapshot, 5, false, false).is_err());
        }

        #[test]
        fn ci_only_foreign_function_instruction_is_rejected() {
            let first = capture();
            let second = capture();
            let mut snapshot = first.clone();
            snapshot.receipt.instructions[2] = second.receipt.instructions[2];
            // Function-qualified instruction identity must fail lookup, before observing an operation.
            let mut emitted = Emitted::new(&first.plans, &first.function, first.span).unwrap();
            let foreign = snapshot.receipt.instructions[2];
            assert!(
                emitted
                    .statement(
                        &first.plans,
                        Tag { plan: 0, role: 0 },
                        &first.function,
                        foreign,
                        &BTreeMap::new(),
                        first.span
                    )
                    .is_err()
            );
        }
    }
    use crate::ssa::model::{BlockId, EntityId, Function, InstructionId, Operation};
    use std::collections::BTreeMap;
    #[derive(Clone, Debug)]
    pub(crate) struct Receipt {
        pub(crate) ids: Vec<UnitLoanActionId>,
        pub(crate) callable: UnitItemId,
        pub(crate) caller: FunctionId,
        pub(crate) call: UnitExpressionId,
        pub(crate) instructions: Vec<InstructionId>,
        /// Original parameter owner, root place, and caller-local argument loan.
        pub(crate) entities: Vec<EntityId>,
    }
    pub(in crate::ssa::refine) struct Emitted {
        receipts: Vec<Receipt>,
        blocks: Vec<Option<BlockId>>,
    }
    impl Emitted {
        pub(in crate::ssa::refine) fn new(
            plans: &Plans,
            function: &Function,
            span: Span,
        ) -> Result<Self, LoweringError> {
            let mut receipts = Vec::new();
            for p in &plans.entries {
                if p.stage != 5 || p.caller != function.id() {
                    return Err(invalid(span));
                }
                receipts.push(Receipt {
                    ids: p.ids.clone(),
                    callable: p.callable,
                    caller: p.caller,
                    call: p.call,
                    instructions: Vec::new(),
                    entities: Vec::new(),
                });
            }
            Ok(Self {
                blocks: vec![None; receipts.len()],
                receipts,
            })
        }
        pub(in crate::ssa::refine) fn statement(
            &mut self,
            plans: &Plans,
            tag: Tag,
            function: &Function,
            instruction: InstructionId,
            current: &BTreeMap<Slot, EntityId>,
            span: Span,
        ) -> Result<(), LoweringError> {
            let p = plans.entries.get(tag.plan).ok_or_else(|| invalid(span))?;
            let r = self
                .receipts
                .get_mut(tag.plan)
                .ok_or_else(|| invalid(span))?;
            let data = function
                .instruction(instruction)
                .ok_or_else(|| invalid(span))?;
            if r.caller != function.id()
                || r.instructions.len() != usize::from(tag.role)
                || self.blocks[tag.plan].is_some_and(|b| b != data.block)
            {
                return Err(invalid(span));
            }
            let entity = |slot: Option<Slot>| {
                slot.and_then(|s| current.get(&s).copied())
                    .ok_or_else(|| invalid(span))
            };
            for (slot, frozen) in [p.owner, p.place, p.loan].into_iter().zip(&r.entities) {
                if entity(slot)? != *frozen {
                    return Err(invalid(span));
                }
            }
            match (tag.role, &data.operation) {
                (0, Operation::RootPlace { owner })
                    if EntityId::Value(*owner) == entity(p.owner)? =>
                {
                    let [place @ EntityId::Place(_)] = data.results.as_slice() else {
                        return Err(invalid(span));
                    };
                    if *place != entity(p.place)? {
                        return Err(invalid(span));
                    }
                    if !function
                        .blocks
                        .first()
                        .is_some_and(|b| b.parameters.contains(&EntityId::Value(*owner)))
                    {
                        return Err(invalid(span));
                    }
                    r.entities.extend([EntityId::Value(*owner), *place]);
                }
                (
                    1,
                    Operation::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                ) if Some(&EntityId::Place(*place)) == r.entities.get(1) => {
                    let [loan @ EntityId::Loan(id)] = data.results.as_slice() else {
                        return Err(invalid(span));
                    };
                    if *loan != entity(p.loan)? || id.function() != function.id() {
                        return Err(invalid(span));
                    }
                    r.entities.push(*loan);
                }
                (
                    2,
                    Operation::DirectCall {
                        callee,
                        receiver,
                        arguments,
                    },
                ) if *callee == p.callee
                    && receiver.is_none()
                    && arguments.as_slice() == [entity(p.loan)?]
                    && data.results.len() == usize::from(p.returns_value)
                    && data.results.iter().all(|e| matches!(e, EntityId::Value(_)))
                    && p.numeric_result_type.is_none_or(|ty| matches!(data.results.as_slice(), [result] if function.entity(*result).is_some_and(|entity| entity.ty == crate::ssa::model::EntityType::Value(ty)))) => {}
                (3, Operation::BorrowEnd { loan })
                    if EntityId::Loan(*loan) == entity(p.loan)? && data.results.is_empty() => {}
                (4, Operation::Drop { owner })
                    if EntityId::Value(*owner) == entity(p.owner)? && data.results.is_empty() => {}
                _ => return Err(invalid(span)),
            }
            self.blocks[tag.plan] = Some(data.block);
            r.instructions.push(instruction);
            Ok(())
        }
        pub(in crate::ssa::refine) fn finish(
            self,
            plans: &Plans,
            function: &Function,
            span: Span,
        ) -> Result<(), LoweringError> {
            if self.receipts.len() != plans.entries.len()
                || self.blocks.len() != plans.entries.len()
            {
                return Err(invalid(span));
            }
            for ((r, b), p) in self.receipts.iter().zip(&self.blocks).zip(&plans.entries) {
                if r.ids != p.ids
                    || r.callable != p.callable
                    || r.call != p.call
                    || r.caller != function.id()
                    || r.instructions.len() != 5
                    || r.entities.len() != 3
                {
                    return Err(invalid(span));
                }
                let block = b
                    .and_then(|b| function.block(b))
                    .ok_or_else(|| invalid(span))?;
                if r.instructions
                    .iter()
                    .any(|id| !block.instructions.contains(id))
                {
                    return Err(invalid(span));
                }
            }
            #[cfg(test)]
            ci_tests::record(plans, function, &self.receipts);
            #[cfg(test)]
            RECEIPTS.with(|output| {
                if let Some(output) = output.borrow_mut().as_mut() {
                    output.extend(self.receipts);
                }
            });
            Ok(())
        }
    }
}

use super::body::{BlockRef, ROp, Slot};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{FunctionId, LoanKind, SsaTypeId, SsaTypeKind},
};
pub(super) use emitted::Emitted;
use lang_frontend::{
    name_resolution::UnitSymbolId,
    ownership_checking::{
        UnitDropPoint, UnitDropTarget, UnitIterationCleanupAction, UnitLoanAction,
        UnitLoanActionCoverage, UnitLoanActionId, UnitLoanFact, UnitLoanTarget,
    },
    source::Span,
    type_checking::{BuiltinType, UnitCallableTarget, UnitExpressionId, UnitItemId, UnitTypeKind},
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Tag {
    pub(super) plan: usize,
    pub(super) role: u8,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Plans {
    entries: Vec<Plan>,
}

#[derive(Clone, Debug)]
struct Plan {
    ids: Vec<UnitLoanActionId>,
    callable: UnitItemId,
    caller: FunctionId,
    call: UnitExpressionId,
    callee: FunctionId,
    fact: UnitLoanFact,
    root: UnitSymbolId,
    drop_index: usize,
    returns_value: bool,
    numeric_result_type: Option<SsaTypeId>,
    owner: Option<Slot>,
    place: Option<Slot>,
    loan: Option<Slot>,
    stage: u8,
    drop_authorized: bool,
    block: Option<BlockRef>,
}

impl Plans {
    pub(in crate::ssa::refine) fn new(
        inputs: &super::RefineInputs<'_>,
        types: &super::RefineTypes<'_>,
    ) -> Result<Self, LoweringError> {
        let mut result = Self::default();
        let Some(call) = super::subset::named_route::bounded_named_call(inputs) else {
            return Ok(result);
        };
        let item = inputs.function_item.ok_or_else(|| invalid(inputs.span))?;
        let callable = UnitItemId::new(inputs.source_unit, item);
        let fail = || error(LoweringErrorKind::MissingFact, inputs.span);
        let ty = inputs
            .concrete(inputs.typed.call(call).ok_or_else(fail)?.return_type())
            .ok_or_else(fail)?;
        let numeric =
            lang_frontend::ownership_checking::named_numeric_loan_result(inputs.typed, ty);
        let numeric_index = if numeric.is_some() {
            Some(inputs.drop_index.ok_or_else(fail)?)
        } else {
            None
        };
        let observations = inputs.owned.loan_action_observations();
        let rows: std::borrow::Cow<'_, [(usize, usize)]> = if let Some(index) = numeric_index {
            index.named_region_rows(callable, observations).into()
        } else {
            observations
                .iter()
                .enumerate()
                .flat_map(|(catalog, observation)| {
                    observation
                        .regions()
                        .iter()
                        .enumerate()
                        .filter_map(move |(ordinal, r)| {
                            (r.protocol_version() == 3
                                && r.coverage() == UnitLoanActionCoverage::Complete
                                && r.callable() == Some(callable))
                            .then_some((catalog, ordinal))
                        })
                })
                .collect::<Vec<_>>()
                .into()
        };
        for &(catalog, ordinal) in rows.iter() {
            let observation = observations.get(catalog).ok_or_else(fail)?;
            let region = observation.regions().get(ordinal).ok_or_else(fail)?;
            if observation.source() != inputs.source_unit
                || !observation.owns_region(region)
                || region.call() != call
                || !result.entries.is_empty()
            {
                return Err(fail());
            }
            let ids = region.action_ids().collect::<Vec<_>>();
            let actions = ids
                .iter()
                .map(|id| observation.action(id).ok_or_else(fail))
                .collect::<Result<Vec<_>, _>>()?;
            let [
                UnitLoanAction::Begin(begin),
                UnitLoanAction::Cleanup {
                    point: end_point,
                    action: UnitIterationCleanupAction::EndCallLoan(end),
                },
                UnitLoanAction::Cleanup {
                    point,
                    action: UnitIterationCleanupAction::Drop(drop),
                },
            ] = actions.as_slice()
            else {
                return Err(fail());
            };
            let UnitLoanTarget::Place(root) = begin.target() else {
                return Err(fail());
            };
            let missing_loan_identity = if let Some(index) = numeric_index {
                index.exact_call_loan(call, begin.argument(), inputs.owned.loans()) != Some(begin)
                    || index.call_loan_count(call, inputs.owned.loans()) != 1
                    || !matches!(index.direct_call_end_rows(*point, inputs.owned.direct_call_loan_ends()), [row] if inputs.owned.direct_call_loan_ends().get(*row).is_some_and(|fact| fact.loan() == begin && fact.point() == *point && fact.preceding_drops() == 0 && fact.preceding_call_loan_ends() == 0))
            } else {
                inputs
                    .owned
                    .loans()
                    .iter()
                    .filter(|loan| *loan == begin)
                    .count()
                    != 1
                    || inputs
                        .owned
                        .direct_call_loan_ends()
                        .iter()
                        .filter(|fact| fact.loan() == begin && fact.point() == *point)
                        .count()
                        != 1
            };
            if begin.call() != call
                || end != begin
                || missing_loan_identity
                || !root.is_root()
                || root.root().source_unit() != inputs.source_unit
                || *point != UnitDropPoint::CallReturn(call)
                || *end_point != *point
                || drop.point() != *point
                || drop.target() != UnitDropTarget::Named(root.root())
            {
                return Err(fail());
            }
            let all_contracts = inputs.owned.call_argument_contracts();
            let contracts = if let Some(index) = numeric_index {
                index
                    .argument_contract_rows(call, all_contracts)
                    .iter()
                    .map(|&row| all_contracts.get(row).ok_or_else(fail))
                    .collect::<Result<Vec<_>, _>>()?
            } else {
                all_contracts
                    .iter()
                    .filter(|c| c.call() == call)
                    .collect::<Vec<_>>()
            };
            let [contract] = contracts.as_slice() else {
                return Err(fail());
            };
            let typed_call = inputs.typed.call(call).ok_or_else(fail)?;
            let [argument] = typed_call.arguments() else {
                return Err(fail());
            };
            if begin.argument().source_unit() != inputs.source_unit
                || contract.argument() != begin.argument()
                || contract.kind()
                    != lang_frontend::ownership_checking::UnitCallArgumentOwnershipKind::SharedLoan
                || contract.parameter_index() != argument.parameter_index()
                || contract.parameter_type() != argument.parameter_type()
                || contract.category() != argument.category()
                || contract.crosses_thread()
                || argument.crosses_thread()
                || contract.argument_span() != begin.begin_span()
                || contract.loan_begin_span() != begin.begin_span()
                || contract.call_span() != begin.end_span()
                || contract.parameter_span() != begin.parameter_span()
            {
                return Err(fail());
            }
            let all_drops = inputs.owned.drops();
            let indices = if let Some(index) = numeric_index {
                index
                    .emission_rows(*point, all_drops)
                    .iter()
                    .copied()
                    .filter(|&row| all_drops.get(row) == Some(drop))
                    .collect::<Vec<_>>()
            } else {
                all_drops
                    .iter()
                    .enumerate()
                    .filter(|(_, fact)| **fact == *drop)
                    .map(|(i, _)| i)
                    .collect::<Vec<_>>()
            };
            let [drop_index] = indices.as_slice() else {
                return Err(fail());
            };
            let caller_key = inputs
                .source_plan
                .source(inputs.source_token)
                .ok_or_else(fail)?;
            let UnitCallableTarget::Declaration(id) = caller_key.target() else {
                return Err(fail());
            };
            let declaration = inputs
                .names
                .names()
                .index()
                .declarations()
                .get(id.index())
                .filter(|d| d.id() == id)
                .ok_or_else(fail)?;
            if UnitItemId::new(declaration.source_unit(), declaration.root()) != callable {
                return Err(fail());
            }
            let caller = *inputs.function_ids.get(caller_key).ok_or_else(fail)?;
            let site = inputs
                .source_plan
                .call_site(inputs.source_token, call)
                .ok_or_else(fail)?;
            if !site.delegation().is_empty() {
                return Err(fail());
            }
            let callee = *inputs
                .function_ids
                .get(site.dispatch_key().ok_or_else(fail)?)
                .ok_or_else(fail)?;
            if callee == caller {
                return Err(fail());
            }
            let numeric_result_type = if let Some(kind) = numeric {
                use lang_frontend::ownership_checking::NamedNumericLoanResult;
                let physical = *types.type_ids.get(&ty).ok_or_else(fail)?;
                let expected = match kind {
                    NamedNumericLoanResult::Long => SsaTypeKind::Integer {
                        bits: 64,
                        signed: true,
                    },
                    NamedNumericLoanResult::Float => SsaTypeKind::Float32,
                };
                if physical.module() != caller.module()
                    || physical.module() != callee.module()
                    || types.ssa_types.get(physical.index) != Some(&expected)
                {
                    return Err(fail());
                }
                Some(physical)
            } else {
                None
            };
            let returns_value = match inputs.typed.types().get(ty) {
                Some(UnitTypeKind::Builtin(BuiltinType::Int)) => true,
                Some(UnitTypeKind::Builtin(BuiltinType::Unit)) => false,
                _ if numeric_result_type.is_some() => true,
                _ => return Err(fail()),
            };
            result.entries.push(Plan {
                ids,
                callable,
                caller,
                call,
                callee,
                fact: (*begin).clone(),
                root: root.root(),
                drop_index: *drop_index,
                returns_value,
                numeric_result_type,
                owner: None,
                place: None,
                loan: None,
                stage: 0,
                drop_authorized: false,
                block: None,
            });
        }
        Ok(result)
    }

    pub(super) fn enter(
        &mut self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        owner: Slot,
        bindings: &std::collections::BTreeMap<UnitSymbolId, Slot>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(plan) = self.entries.iter_mut().find(|p| p.call == call) else {
            return Ok(());
        };
        if plan.owner.is_some() || argument != plan.fact.argument() {
            return Err(invalid(span));
        }
        if bindings.get(&plan.root).copied() != Some(owner) {
            return Err(invalid(span));
        }
        plan.owner = Some(owner);
        Ok(())
    }

    pub(super) fn drop_fact(
        &mut self,
        index: usize,
        target: UnitDropTarget,
        slot: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        for plan in &mut self.entries {
            if plan.drop_index == index {
                if plan.stage != 4
                    || plan.drop_authorized
                    || plan.owner != Some(slot)
                    || target != UnitDropTarget::Named(plan.root)
                {
                    return Err(invalid(span));
                }
                plan.drop_authorized = true;
            }
        }
        Ok(())
    }

    pub(super) fn statement(
        &mut self,
        op: &ROp,
        results: &[Slot],
        block: BlockRef,
        span: Span,
    ) -> Result<Option<Tag>, LoweringError> {
        let mut tag = None;
        for (index, plan) in self.entries.iter_mut().enumerate() {
            let Some(owner) = plan.owner else {
                continue;
            };
            let involved = match op {
                ROp::RootPlace { owner: actual } | ROp::Drop { owner: actual } => *actual == owner,
                ROp::BorrowBegin { place, .. } => Some(*place) == plan.place,
                ROp::DirectCall { arguments, .. } => {
                    plan.loan.is_some_and(|loan| arguments.contains(&loan))
                }
                ROp::BorrowEnd { loan } => Some(*loan) == plan.loan,
                _ => false,
            };
            if !involved {
                continue;
            }
            if tag.is_some() || plan.block.is_some_and(|previous| previous != block) {
                return Err(invalid(span));
            }
            let single = || match results {
                [slot] => Ok(*slot),
                _ => Err(invalid(span)),
            };
            match (plan.stage, op) {
                (0, ROp::RootPlace { .. }) => plan.place = Some(single()?),
                (
                    1,
                    ROp::BorrowBegin {
                        kind: LoanKind::Shared,
                        ..
                    },
                ) => plan.loan = Some(single()?),
                (
                    2,
                    ROp::DirectCall {
                        callee,
                        receiver,
                        arguments,
                    },
                ) if *callee == plan.callee
                    && receiver.is_none()
                    && arguments.as_slice() == [plan.loan.ok_or_else(|| invalid(span))?]
                    && results.len() == usize::from(plan.returns_value) => {}
                (3, ROp::BorrowEnd { .. }) if results.is_empty() => {}
                (4, ROp::Drop { .. }) if plan.drop_authorized && results.is_empty() => {}
                _ => return Err(invalid(span)),
            }
            plan.block = Some(block);
            tag = Some(Tag {
                plan: index,
                role: plan.stage,
            });
            plan.stage += 1;
        }
        Ok(tag)
    }

    pub(super) fn finish(
        &self,
        consumed: &std::collections::BTreeSet<usize>,
        span: Span,
    ) -> Result<(), LoweringError> {
        if self
            .entries
            .iter()
            .any(|p| p.stage != 5 || !consumed.contains(&p.drop_index))
        {
            return Err(invalid(span));
        }
        Ok(())
    }
}

fn invalid(span: Span) -> LoweringError {
    error(LoweringErrorKind::InvalidModel, span)
}

#[cfg(test)]
thread_local! {
    static RECEIPTS: std::cell::RefCell<Option<Vec<emitted::Receipt>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn observe<T>(lower: impl FnOnce() -> T) -> (T, Vec<emitted::Receipt>) {
    RECEIPTS.with(|r| {
        assert!(r.borrow().is_none());
        *r.borrow_mut() = Some(Vec::new());
    });
    let result = lower();
    (result, RECEIPTS.with(|r| r.borrow_mut().take().unwrap()))
}
