//! Optional bounded protocol-1 verification. Existing producers alone emit effects.
pub(in crate::ssa::refine) mod admission {
    use super::*;
    use lang_frontend::{
        ownership_checking::{
            UnitDropPoint, UnitIterationCleanupAction, UnitLoanAction, UnitLoanTarget,
        },
        type_checking::{BuiltinType, UnitCallableTarget, UnitTypeKind},
    };
    impl Plans {
        pub(in crate::ssa::refine) fn new(
            inputs: &super::super::RefineInputs<'_>,
        ) -> Result<Self, LoweringError> {
            let mut result = Self::default();
            let Some(call) = super::super::subset::named_route::bounded_temporary_call(inputs)
            else {
                return Ok(result);
            };
            let item = inputs.function_item.ok_or_else(|| invalid(inputs.span))?;
            let callable = UnitItemId::new(inputs.source_unit, item);
            let fail = || error(LoweringErrorKind::MissingFact, inputs.span);
            let observations = inputs.owned.loan_action_observations();
            let rows: std::borrow::Cow<'_, [(usize, usize)]> = match inputs.drop_index {
                Some(index) => index.temporary_region_rows(callable, observations).into(),
                None => observations
                    .iter()
                    .enumerate()
                    .flat_map(|(catalog, observation)| {
                        observation.regions().iter().enumerate().filter_map(
                            move |(ordinal, region)| {
                                (super::super::drop_index::temporary_regions::callable_of(region)
                                    == Some(callable))
                                .then_some((catalog, ordinal))
                            },
                        )
                    })
                    .collect::<Vec<_>>()
                    .into(),
            };
            // Keep the original order and validate each row, including duplicates and foreign catalogs.
            for &(catalog, ordinal) in rows.iter() {
                #[cfg(test)]
                super::drop_lookup_work::visit_region(false);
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
                let operands = operands(inputs, call, &actions)?;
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
                let ty = inputs
                    .concrete(inputs.typed.call(call).ok_or_else(fail)?.return_type())
                    .ok_or_else(fail)?;
                let returns_value = match inputs.typed.types().get(ty) {
                    Some(UnitTypeKind::Builtin(BuiltinType::Int)) => true,
                    Some(UnitTypeKind::Builtin(BuiltinType::Unit)) => false,
                    _ => return Err(fail()),
                };
                result.entries.push(Plan {
                    ids,
                    callable,
                    caller,
                    call,
                    callee,
                    operands,
                    returns_value,
                    stage: 0,
                    block: None,
                });
            }
            Ok(result)
        }
    }

    fn operands(
        inputs: &super::super::RefineInputs<'_>,
        call: UnitExpressionId,
        actions: &[&UnitLoanAction],
    ) -> Result<Vec<Operand>, LoweringError> {
        let fail = || error(LoweringErrorKind::MissingFact, inputs.span);
        let typed = inputs.typed.call(call).ok_or_else(fail)?;
        let n = typed.arguments().len();
        instruction_count(n).ok_or_else(fail)?;
        let lang_frontend::parser::Expression::Call { arguments: raw, .. } = inputs
            .parsed
            .ast()
            .expressions()
            .get(call.expression())
            .map_err(|_| fail())?
            .payload()
        else {
            return Err(fail());
        };
        let contracts = inputs.owned.call_argument_contracts();
        let contract_rows: std::borrow::Cow<'_, [usize]> = match inputs.drop_index {
            Some(index) => index.argument_contract_rows(call, contracts).into(),
            None => contracts
                .iter()
                .enumerate()
                .filter_map(|(ordinal, row)| (row.call() == call).then_some(ordinal))
                .collect::<Vec<_>>()
                .into(),
        };
        let point = UnitDropPoint::CallReturn(call);
        let drops = inputs.owned.drops();
        let at_return: std::borrow::Cow<'_, [usize]> = match inputs.drop_index {
            Some(index) => index.emission_rows(point, drops).into(),
            None => drops
                .iter()
                .enumerate()
                .filter_map(|(ordinal, row)| (row.point() == point).then_some(ordinal))
                .collect::<Vec<_>>()
                .into(),
        };
        let loans = inputs.owned.loans();
        let loan_count = || {
            inputs.drop_index.map_or_else(
                || loans.iter().filter(|row| row.call() == call).count(),
                |index| index.call_loan_count(call, loans),
            )
        };
        let end_facts = inputs.owned.direct_call_loan_ends();
        let end_count = || {
            inputs.drop_index.map_or_else(
                || {
                    end_facts
                        .iter()
                        .filter(|row| row.loan().call() == call)
                        .count()
                },
                |index| index.direct_call_end_count(call, end_facts),
            )
        };
        if actions.len() != 3 * n
            || raw.len() != n
            || contract_rows.len() != n
            || loan_count() != n
            || end_count() != n
        {
            return Err(fail());
        }
        let mut operands = Vec::<Operand>::new();
        for (index, argument) in typed.arguments().iter().enumerate() {
            let (
                UnitLoanAction::Begin(begin),
                UnitLoanAction::Cleanup {
                    point: end_point,
                    action: UnitIterationCleanupAction::EndCallLoan(end),
                },
                UnitLoanAction::Cleanup {
                    point: drop_point,
                    action: UnitIterationCleanupAction::Drop(drop),
                },
            ) = (
                actions[index],
                actions[2 * n - 1 - index],
                actions[3 * n - 1 - index],
            )
            else {
                return Err(fail());
            };
            let id = UnitExpressionId::new(inputs.source_unit, raw[index].value);
            let mut matching = contract_rows
                .iter()
                .filter_map(|&ordinal| contracts.get(ordinal))
                .filter(|contract| {
                    #[cfg(test)]
                    super::drop_lookup_work::compare_one_contract();
                    contract.call() == call && contract.argument() == id
                });
            let contract = matching.next().ok_or_else(fail)?;
            if matching.next().is_some() {
                return Err(fail());
            }
            let actual_loan = || {
                inputs.drop_index.map_or_else(
                    || loans.iter().filter(|fact| *fact == begin).count() == 1,
                    |index| index.exact_call_loan(call, id, loans) == Some(begin),
                )
            };
            let actual_end = || {
                let matches_end =
                    |fact: &lang_frontend::ownership_checking::UnitDirectCallLoanEndFact| {
                        #[cfg(test)]
                        super::drop_lookup_work::compare_one_end();
                        fact.loan() == begin && fact.point() == point
                    };
                inputs.drop_index.map_or_else(
                    || end_facts.iter().filter(|fact| matches_end(fact)).count() == 1,
                    |index| {
                        index
                            .direct_call_end_rows(point, end_facts)
                            .iter()
                            .filter_map(|&ordinal| end_facts.get(ordinal))
                            .filter(|fact| matches_end(fact))
                            .count()
                            == 1
                    },
                )
            };
            if begin.call() != call
                || begin.argument() != id
                || begin.target() != &UnitLoanTarget::Temporary(id)
                || end != begin
                || argument.argument_index() != index
                || argument.parameter_index() >= n
                || operands
                    .iter()
                    .any(|a| a.parameter_index == argument.parameter_index())
                || !actual_loan()
                || !actual_end()
                || *end_point != point
                || *drop_point != point
                || drop.point() != point
                || drop.target() != UnitDropTarget::Temporary(id)
                || drop.value_origin() != begin.begin_span()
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
            let mut matching = at_return.iter().copied().filter(|&ordinal| {
                #[cfg(test)]
                super::drop_lookup_work::visit();
                drops.get(ordinal) == Some(drop)
            });
            let drop_index = matching.next().ok_or_else(fail)?;
            if matching.next().is_some() {
                return Err(fail());
            }
            if operands
                .iter()
                .any(|a| a.fact.argument() == id || a.drop_index == drop_index)
            {
                return Err(fail());
            }
            operands.push(Operand {
                fact: begin.clone(),
                parameter_index: argument.parameter_index(),
                literal: None,
                borrowed: false,
                drop_index,
                owner: None,
                place: None,
                loan: None,
                drop_authorized: false,
            });
        }
        if !at_return
            .iter()
            .copied()
            .eq(operands.iter().rev().map(|a| a.drop_index))
        {
            return Err(fail());
        }
        Ok(operands)
    }
}
pub(in crate::ssa::refine) mod emitted {
    use super::*;
    use crate::ssa::model::{BlockId, EntityId, Function, InstructionId};
    use crate::ssa::protocol1_operation::{self, Expected};
    #[cfg(test)]
    use crate::ssa::refine::temporary_ci_tests as ci_tests;
    use std::collections::BTreeMap;
    #[derive(Clone, Debug)]
    pub(crate) struct Receipt {
        pub(crate) ids: Vec<UnitLoanActionId>,
        pub(crate) callable: UnitItemId,
        pub(crate) caller: FunctionId,
        pub(crate) call: UnitExpressionId,
        pub(crate) instructions: Vec<InstructionId>,
        /// Source-order triples: formed owner, root place, caller-local argument loan.
        pub(crate) entities: Vec<EntityId>,
    }
    pub(in crate::ssa::refine) struct Emitted {
        pub(in crate::ssa::refine) receipts: Vec<Receipt>,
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
                if instruction_count(p.operands.len()) != Some(p.stage) || p.caller != function.id()
                {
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
                || r.instructions.len() != tag.role
                || self.blocks[tag.plan].is_some_and(|b| b != data.block)
            {
                return Err(invalid(span));
            }
            let entity = |slot: Option<Slot>| {
                slot.and_then(|s| current.get(&s).copied())
                    .ok_or_else(|| invalid(span))
            };
            for (slot, frozen) in p.slots().zip(&r.entities) {
                if entity(slot)? != *frozen {
                    return Err(invalid(span));
                }
            }
            let step = p.step(tag.role).ok_or_else(|| invalid(span))?;
            // Keep source admission, stage and frozen Slot identity here. The shared helper
            // only matches an actual SSA operation against independently established identities.
            let arguments;
            let expected = match step {
                Step::Literal(i) => {
                    if r.entities.len() != 3 * i {
                        return Err(invalid(span));
                    }
                    Expected::Literal {
                        bytes: p.operands[i]
                            .literal
                            .as_deref()
                            .ok_or_else(|| invalid(span))?,
                        owner: entity(p.operands[i].owner)?,
                    }
                }
                Step::Root(i) => {
                    if r.entities.len() != 3 * i + 1 {
                        return Err(invalid(span));
                    }
                    Expected::Root {
                        owner: *r.entities.get(3 * i).ok_or_else(|| invalid(span))?,
                        place: entity(p.operands[i].place)?,
                    }
                }
                Step::Begin(i) => {
                    if r.entities.len() != 3 * i + 2 {
                        return Err(invalid(span));
                    }
                    Expected::Begin {
                        place: *r.entities.get(3 * i + 1).ok_or_else(|| invalid(span))?,
                        loan: entity(p.operands[i].loan)?,
                        caller: function.id(),
                    }
                }
                Step::Call => {
                    arguments = p
                        .parameter_loans(span)?
                        .into_iter()
                        .map(|slot| entity(Some(slot)))
                        .collect::<Result<Vec<_>, _>>()?;
                    Expected::Call {
                        callee: p.callee,
                        arguments: &arguments,
                        returns_value: p.returns_value,
                    }
                }
                Step::End(i) => Expected::End {
                    loan: entity(p.operands[i].loan)?,
                },
                Step::Drop(i) => Expected::Drop {
                    owner: entity(p.operands[i].owner)?,
                },
            };
            let produced =
                protocol1_operation::validate(expected, data).ok_or_else(|| invalid(span))?;
            if let Some(e) = produced {
                if r.entities.contains(&e) {
                    return Err(invalid(span));
                }
                r.entities.push(e);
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
                    || instruction_count(p.operands.len()) != Some(r.instructions.len())
                    || r.entities.len() != 3 * p.operands.len()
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
            #[cfg(feature = "d10-catalog-experiment")]
            crate::d10_project_audit::record_temporary(&self.receipts, function);
            #[cfg(test)]
            ci_tests::record(plans, function, &self.receipts);
            #[cfg(test)]
            RECEIPTS.with(|out| {
                if let Some(out) = out.borrow_mut().as_mut() {
                    out.extend(self.receipts);
                }
            });
            Ok(())
        }
    }
}
use super::body::{BlockRef, ROp, Slot};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{FunctionId, LoanKind},
};
pub(in crate::ssa::refine) use emitted::Emitted;
#[cfg(feature = "d10-catalog-experiment")]
pub(crate) use emitted::Receipt as TemporaryReceipt;
use lang_frontend::{
    ownership_checking::{UnitDropTarget, UnitLoanActionId, UnitLoanFact},
    source::Span,
    type_checking::{UnitExpressionId, UnitItemId},
};
#[derive(Clone, Copy, Debug)]
pub(in crate::ssa::refine) struct Tag {
    pub(in crate::ssa::refine) plan: usize,
    pub(in crate::ssa::refine) role: usize,
}
#[derive(Clone, Debug, Default)]
pub(in crate::ssa::refine) struct Plans {
    pub(in crate::ssa::refine) entries: Vec<Plan>,
}
#[derive(Clone, Debug)]
pub(in crate::ssa::refine) struct Plan {
    pub(in crate::ssa::refine) ids: Vec<UnitLoanActionId>,
    pub(in crate::ssa::refine) callable: UnitItemId,
    pub(in crate::ssa::refine) caller: FunctionId,
    pub(in crate::ssa::refine) call: UnitExpressionId,
    pub(in crate::ssa::refine) callee: FunctionId,
    pub(in crate::ssa::refine) returns_value: bool,
    pub(in crate::ssa::refine) operands: Vec<Operand>,
    pub(in crate::ssa::refine) stage: usize,
    pub(in crate::ssa::refine) block: Option<BlockRef>,
}
#[derive(Clone, Debug)]
pub(in crate::ssa::refine) struct Operand {
    pub(in crate::ssa::refine) fact: UnitLoanFact,
    pub(in crate::ssa::refine) parameter_index: usize,
    pub(in crate::ssa::refine) literal: Option<Vec<u8>>,
    pub(in crate::ssa::refine) borrowed: bool,
    pub(in crate::ssa::refine) drop_index: usize,
    pub(in crate::ssa::refine) owner: Option<Slot>,
    pub(in crate::ssa::refine) place: Option<Slot>,
    pub(in crate::ssa::refine) loan: Option<Slot>,
    pub(in crate::ssa::refine) drop_authorized: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Literal(usize),
    Root(usize),
    Begin(usize),
    Call,
    End(usize),
    Drop(usize),
}
// This single budget also bounds every 2N/3N/4N and 3i+2 index below.
// It is an internal representation check, not a caller routing condition.
pub(in crate::ssa::refine) fn instruction_count(n: usize) -> Option<usize> {
    if n == 0 {
        return None;
    }
    n.checked_mul(5)?.checked_add(1)
}
impl Plan {
    fn step(&self, stage: usize) -> Option<Step> {
        let n = self.operands.len();
        instruction_count(n)?;
        if stage < 3 * n {
            return Some(match stage % 3 {
                0 => Step::Literal(stage / 3),
                1 => Step::Root(stage / 3),
                _ => Step::Begin(stage / 3),
            });
        }
        if stage == 3 * n {
            Some(Step::Call)
        } else if stage <= 4 * n {
            Some(Step::End(4 * n - stage))
        } else if stage <= 5 * n {
            Some(Step::Drop(5 * n - stage))
        } else {
            None
        }
    }
    pub(in crate::ssa::refine) fn slots(&self) -> impl Iterator<Item = Option<Slot>> + '_ {
        self.operands
            .iter()
            .flat_map(|a| [a.owner, a.place, a.loan])
    }
    fn parameter_loans(&self, span: Span) -> Result<Vec<Slot>, LoweringError> {
        let mut slots = vec![None; self.operands.len()];
        for operand in &self.operands {
            let slot = slots
                .get_mut(operand.parameter_index)
                .ok_or_else(|| invalid(span))?;
            let loan = operand.loan.ok_or_else(|| invalid(span))?;
            if slot.replace(loan).is_some() {
                return Err(invalid(span));
            }
        }
        slots
            .into_iter()
            .map(|slot| slot.ok_or_else(|| invalid(span)))
            .collect()
    }
}
impl Plans {
    pub(in crate::ssa::refine) fn form(
        &mut self,
        argument: UnitExpressionId,
        bytes: &[u8],
        span: Span,
    ) -> Result<(), LoweringError> {
        for p in &mut self.entries {
            let Some(i) = p
                .operands
                .iter()
                .position(|a| a.fact.argument() == argument)
            else {
                continue;
            };
            if p.step(p.stage) != Some(Step::Literal(i)) || p.operands[i].literal.is_some() {
                return Err(invalid(span));
            }
            p.operands[i].literal = Some(bytes.to_vec());
        }
        Ok(())
    }
    pub(in crate::ssa::refine) fn enter(
        &mut self,
        call: UnitExpressionId,
        argument: UnitExpressionId,
        owner: Slot,
        temporaries: &std::collections::BTreeMap<UnitExpressionId, Slot>,
        span: Span,
    ) -> Result<(), LoweringError> {
        let Some(p) = self.entries.iter_mut().find(|p| p.call == call) else {
            return Ok(());
        };
        let i = p
            .operands
            .iter()
            .position(|a| a.fact.argument() == argument)
            .ok_or_else(|| invalid(span))?;
        if p.step(p.stage) != Some(Step::Root(i)) {
            return Err(invalid(span));
        }
        let a = &mut p.operands[i];
        if a.borrowed
            || a.owner != Some(owner)
            || temporaries.get(&argument).copied() != Some(owner)
        {
            return Err(invalid(span));
        }
        a.borrowed = true;
        Ok(())
    }
    pub(in crate::ssa::refine) fn drop_fact(
        &mut self,
        index: usize,
        target: UnitDropTarget,
        slot: Slot,
        span: Span,
    ) -> Result<(), LoweringError> {
        for p in &mut self.entries {
            let Some(i) = p.operands.iter().position(|a| a.drop_index == index) else {
                continue;
            };
            if p.step(p.stage) != Some(Step::Drop(i)) {
                return Err(invalid(span));
            }
            let a = &mut p.operands[i];
            if a.drop_authorized
                || a.owner != Some(slot)
                || target != UnitDropTarget::Temporary(a.fact.argument())
            {
                return Err(invalid(span));
            }
            a.drop_authorized = true;
        }
        Ok(())
    }
    pub(in crate::ssa::refine) fn statement(
        &mut self,
        op: &ROp,
        results: &[Slot],
        block: BlockRef,
        span: Span,
    ) -> Result<Option<Tag>, LoweringError> {
        let mut tag = None;
        for (index, p) in self.entries.iter_mut().enumerate() {
            let involved = p.operands.iter().any(|a| {
                if a.literal.is_some() && a.owner.is_none() {
                    return true;
                }
                match op {
                    ROp::RootPlace { owner } | ROp::Drop { owner } => Some(*owner) == a.owner,
                    ROp::BorrowBegin { place, .. } => Some(*place) == a.place,
                    ROp::DirectCall { arguments, .. } => {
                        a.loan.is_some_and(|loan| arguments.contains(&loan))
                    }
                    ROp::BorrowEnd { loan } => Some(*loan) == a.loan,
                    _ => false,
                }
            });
            if !involved {
                continue;
            }
            if tag.is_some() || p.block.is_some_and(|b| b != block) {
                return Err(invalid(span));
            }
            let single = || match results {
                [slot] => Ok(*slot),
                _ => Err(invalid(span)),
            };
            let step = p.step(p.stage).ok_or_else(|| invalid(span))?;
            if matches!(step, Step::Literal(_) | Step::Root(_) | Step::Begin(_))
                && p.slots().flatten().any(|s| results.contains(&s))
            {
                return Err(invalid(span));
            }
            match (step, op) {
                (Step::Literal(i), ROp::StringLiteral { bytes, .. })
                    if Some(bytes) == p.operands[i].literal.as_ref() =>
                {
                    p.operands[i].owner = Some(single()?)
                }
                (Step::Root(i), ROp::RootPlace { owner })
                    if p.operands[i].borrowed && Some(*owner) == p.operands[i].owner =>
                {
                    p.operands[i].place = Some(single()?)
                }
                (
                    Step::Begin(i),
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                ) if Some(*place) == p.operands[i].place => p.operands[i].loan = Some(single()?),
                (
                    Step::Call,
                    ROp::DirectCall {
                        callee,
                        receiver,
                        arguments,
                    },
                ) if *callee == p.callee
                    && receiver.is_none()
                    && *arguments == p.parameter_loans(span)?
                    && results.len() == usize::from(p.returns_value) => {}
                (Step::End(i), ROp::BorrowEnd { loan })
                    if Some(*loan) == p.operands[i].loan && results.is_empty() => {}
                (Step::Drop(i), ROp::Drop { owner })
                    if p.operands[i].drop_authorized
                        && Some(*owner) == p.operands[i].owner
                        && results.is_empty() => {}
                _ => return Err(invalid(span)),
            }
            p.block = Some(block);
            tag = Some(Tag {
                plan: index,
                role: p.stage,
            });
            p.stage += 1;
        }
        Ok(tag)
    }
    pub(in crate::ssa::refine) fn finish(
        &self,
        consumed: &std::collections::BTreeSet<usize>,
        span: Span,
    ) -> Result<(), LoweringError> {
        if self.entries.iter().any(|p| {
            instruction_count(p.operands.len()) != Some(p.stage)
                || p.operands
                    .iter()
                    .any(|a| !a.drop_authorized || !consumed.contains(&a.drop_index))
        }) {
            return Err(invalid(span));
        }
        Ok(())
    }
}
fn invalid(span: Span) -> LoweringError {
    error(LoweringErrorKind::InvalidModel, span)
}
#[cfg(test)]
thread_local! {static RECEIPTS:std::cell::RefCell<Option<Vec<emitted::Receipt>>>=const{std::cell::RefCell::new(None)};}
#[cfg(test)]
pub(crate) fn observe<T>(lower: impl FnOnce() -> T) -> (T, Vec<emitted::Receipt>) {
    RECEIPTS.with(|r| {
        assert!(r.borrow().is_none());
        *r.borrow_mut() = Some(Vec::new());
    });
    let result = lower();
    (result, RECEIPTS.with(|r| r.borrow_mut().take().unwrap()))
}

#[cfg(test)]
pub(in crate::ssa) mod drop_lookup_work {
    use std::cell::Cell;

    thread_local! {
        static ROWS: Cell<Option<usize>> = const { Cell::new(None) };
        static ENDS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
        static CONTRACTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
        static REGIONS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
    }

    pub(in crate::ssa::refine) fn visit_region(indexing: bool) {
        if let Some((indexed, checked)) = REGIONS.get() {
            REGIONS.set(Some((
                indexed + usize::from(indexing),
                checked + usize::from(!indexing),
            )));
        }
    }

    pub(in crate::ssa) fn observe_region_index<T>(
        lower: impl FnOnce() -> T,
    ) -> (T, (usize, usize)) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                REGIONS.set(None);
            }
        }
        assert!(REGIONS.replace(Some((0, 0))).is_none());
        let _reset = Reset;
        let result = lower();
        (result, REGIONS.take().unwrap())
    }

    pub(in crate::ssa::refine) fn index_one_contract() {
        if let Some((indexed, compared)) = CONTRACTS.get() {
            CONTRACTS.set(Some((indexed + 1, compared)));
        }
    }

    pub(super) fn compare_one_contract() {
        if let Some((indexed, compared)) = CONTRACTS.get() {
            CONTRACTS.set(Some((indexed, compared + 1)));
        }
    }

    pub(in crate::ssa) fn observe_contract_index<T>(
        lower: impl FnOnce() -> T,
    ) -> (T, (usize, usize)) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                CONTRACTS.set(None);
            }
        }
        assert!(CONTRACTS.replace(Some((0, 0))).is_none());
        let _reset = Reset;
        let result = lower();
        (result, CONTRACTS.take().unwrap())
    }

    pub(in crate::ssa::refine) fn index_one_end() {
        ENDS.with(|counts| {
            if let Some((indexed, compared)) = counts.get() {
                counts.set(Some((indexed + 1, compared)));
            }
        });
    }

    pub(super) fn compare_one_end() {
        ENDS.with(|counts| {
            if let Some((indexed, compared)) = counts.get() {
                counts.set(Some((indexed, compared + 1)));
            }
        });
    }

    pub(in crate::ssa) fn observe_end_index<T>(lower: impl FnOnce() -> T) -> (T, (usize, usize)) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                ENDS.with(|counts| counts.set(None));
            }
        }
        ENDS.with(|counts| assert!(counts.replace(Some((0, 0))).is_none()));
        let _reset = Reset;
        let result = lower();
        (result, ENDS.with(|counts| counts.take().unwrap()))
    }

    pub(super) fn visit() {
        ROWS.with(|rows| {
            if let Some(count) = rows.get() {
                rows.set(Some(count + 1));
            }
        });
    }

    pub(in crate::ssa) fn observe_loan_index<T>(lower: impl FnOnce() -> T) -> (T, usize, usize) {
        let (result, counts) = super::super::receiver_receipt::work_count::observe(lower);
        (
            result,
            counts.exact_call_loan_index_rows,
            counts.exact_call_loan_queries,
        )
    }

    pub(in crate::ssa) fn observe<T>(lower: impl FnOnce() -> T) -> (T, usize) {
        ROWS.with(|rows| assert_eq!(rows.replace(Some(0)), None));
        let result = lower();
        (result, ROWS.with(|rows| rows.replace(None).unwrap()))
    }
}
