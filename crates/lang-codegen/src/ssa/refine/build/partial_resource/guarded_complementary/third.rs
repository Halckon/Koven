//! Dedicated physical third guarded column. No generic carrier expansion.
//! The dedicated source route and host permit require this full third
//! receipt; existing pair inputs have None.
use super::*;
use crate::ssa::refine::{PartialResourceInput, RefineBody};
use lang_frontend::{
    name_resolution::{SymbolKind, UnitReferenceTarget},
    ownership_checking::{
        ConstructionDeliveryKind, ConstructionRootKind, PreparedGuardedComplementaryResource,
        PreparedGuardedThirdSibling, UnitCallArgumentOwnershipKind, UnitValueDeliveryKind,
    },
    parser::{Item, NameMarker, Statement, VariableKind},
    type_checking::{
        CallableResultSource, ExpressionCategory, UnitCallTarget, UnitCallableTarget,
        UnitConstructionTarget, UnitTypeKind,
    },
};

#[derive(Clone, Copy)]
pub(super) struct ThirdPhysical {
    pub(super) root: UnitSymbolId,
    edge: ThirdMove,
}
#[derive(Clone, Copy)]
struct ThirdMove {
    owner: Slot,
    callee: FunctionId,
    call_span: Span,
}

struct ThirdBirth {
    bytes: Vec<u8>,
    literal: Span,
    formation: Span,
    types: [SsaTypeId; 3],
}

impl ThirdBirth {
    fn checked(
        builder: &Builder<'_, '_>,
        resource: lang_frontend::type_checking::UnitTypeId,
        formation: UnitExpressionId,
        inner: SsaTypeId,
        span: Span,
    ) -> Result<Self, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let inputs = builder.inputs;
        let ast = inputs.parsed.ast();
        let node = ast
            .expressions()
            .get(formation.expression())
            .map_err(|_| invalid())?;
        let Expression::Call {
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return Err(invalid());
        };
        let [arg] = arguments.as_slice() else {
            return Err(invalid());
        };
        let literal = ast.expressions().get(arg.value).map_err(|_| invalid())?;
        let argument = UnitExpressionId::new(inputs.source_unit, arg.value);
        let string = inputs
            .typed
            .types()
            .builtin(BuiltinType::String)
            .ok_or_else(invalid)?;
        let Some(UnitTypeKind::Nominal {
            declaration,
            arguments: types,
        }) = inputs.typed.types().get(resource)
        else {
            return Err(invalid());
        };
        let signature = inputs
            .typed
            .signatures()
            .declaration(*declaration)
            .and_then(|row| row.nominal())
            .ok_or_else(invalid)?;
        let [field] = signature.fields() else {
            return Err(invalid());
        };
        // Reuse the actual source-qualified indexed planner construction
        // receipt. No second Unit-wide typed construction lookup.
        let plan = inputs
            .unique_construction_plan(formation)
            .ok_or_else(invalid)?;
        let [delivery] = plan.deliveries() else {
            return Err(invalid());
        };
        let root = plan.root_obligation().ok_or_else(invalid)?;
        if formation.source_unit() != inputs.source_unit
            || !type_arguments.is_empty()
            || !types.is_empty()
            || arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || inputs.typed.expression_type(formation) != Some(resource)
            || inputs.typed.expression_type(argument) != Some(string)
            || inputs.typed.expression_category(argument) != Some(ExpressionCategory::Temporary)
            || field.ty() != string
            || plan.construction() != formation
            || plan.target() != UnitConstructionTarget::Nominal(*declaration)
            || plan.terminating_operand().is_some()
            || root.construction() != formation
            || root.result_type() != resource
            || root.kind() != ConstructionRootKind::HeapOwner
            || delivery.construction() != formation
            || delivery.argument() != argument
            || delivery.parameter_index() != 0
            || delivery.evaluation_index() != 0
            || delivery.parameter_symbol() != Some(field.symbol())
            || delivery.kind() != ConstructionDeliveryKind::DeliverTemporary
        {
            return Err(invalid());
        }
        let text = inputs
            .sources
            .source_text(inputs.parsed.source_id())
            .map_err(|_| invalid())?;
        let bytes = crate::ssa::lowering_support::string_literal::decode_plain(
            inputs.parsed,
            text,
            arg.value,
        )?
        .ok_or_else(invalid)?;
        let string = builder.ssa_type(string, span)?;
        let payload = builder
            .types
            .heap_payloads
            .get(&inner)
            .copied()
            .ok_or_else(invalid)?;
        Ok(Self {
            bytes,
            literal: literal.span(),
            formation: node.span(),
            types: [string, payload, inner],
        })
    }

    fn matches(
        &self,
        block: &[RStmt],
        slots: &[EntityType],
        previous: usize,
        binding: usize,
        owner: Slot,
        peers: [Slot; 3],
    ) -> bool {
        let Some([lit, agg, alloc, alias]) = block.get(previous + 1..=binding) else {
            return false;
        };
        let [Some(value), Some(payload), Some(allocated), Some(bound)] = [lit, agg, alloc, alias]
            .map(|row| {
                if let [slot] = row.results.as_slice() {
                    Some(*slot)
                } else {
                    None
                }
            })
        else {
            return false;
        };
        let created = [value, payload, allocated, bound];
        let [string, aggregate, inner] = self.types;
        if bound != owner
            || created
                .iter()
                .enumerate()
                .any(|(i, slot)| peers.contains(slot) || created[..i].contains(slot))
            || !created
                .into_iter()
                .zip([string, aggregate, inner, inner])
                .all(|(slot, ty)| slots.get(slot.0) == Some(&EntityType::Value(ty)))
            || lit.span != self.literal
            || !matches!(&lit.op,ROp::StringLiteral{string:ty,bytes} if *ty==string && bytes==&self.bytes)
            || agg.span != self.formation
            || !matches!(&agg.op,ROp::AggregateConstruct{aggregate:ty,fields} if *ty==aggregate && fields==&[value])
            || alloc.span != self.formation
            || !matches!(alloc.op,ROp::HeapAllocate{owner:ty,payload:actual} if ty==inner && actual==payload)
            || !matches!(alias.op,ROp::Alias{source} if source==allocated)
        {
            return false;
        }
        // At this physical entry all three intermediate slots are formed
        // and consumed exactly once; no later unrelated instruction can
        // reuse an already delivered payload or act on C before the outer
        // split. This is one bounded block pass.
        let mut defs = [0; 4];
        let mut uses = [0; 4];
        for row in block {
            for result in &row.results {
                if let Some(i) = created.iter().position(|slot| slot == result) {
                    defs[i] += 1;
                }
            }
            for operand in row.op.operands() {
                if let Some(i) = created.iter().position(|slot| *slot == operand) {
                    uses[i] += 1;
                }
            }
        }
        defs == [1; 4] && uses == [1, 1, 1, 0]
    }
}

impl ThirdPhysical {
    pub(super) fn checked(
        builder: &Builder<'_, '_>,
        physical: PartialResourceInput<'_>,
        guard: &PreparedGuardedComplementaryResource,
        column: &PreparedGuardedThirdSibling,
        entry: BlockRef,
        owners: [Slot; 3],
        span: Span,
    ) -> Result<Self, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        let inputs = builder.inputs;
        let (root, formation, origin) = column.birth();
        let (arm, call, argument, target, sibling) = column.delivery();
        let UnitCallableTarget::Declaration(target_id) = target else {
            return Err(invalid());
        };
        let (_, proof) = physical.guarded.ok_or_else(invalid)?;
        let secondary = proof.additional_column().ok_or_else(invalid)?;
        let UnitCallableTarget::Declaration(owner_decl) = inputs
            .source_plan
            .source(inputs.source_token)
            .ok_or_else(invalid)?
            .target()
        else {
            return Err(invalid());
        };
        let source = inputs.source_unit;
        let index = inputs.names.names().index();
        let record = index
            .declarations()
            .get(target_id.index())
            .ok_or_else(invalid)?;
        let sibling_source = index
            .source_units()
            .get(sibling.index())
            .ok_or_else(invalid)?;
        let caller = index
            .source_units()
            .get(source.index())
            .ok_or_else(invalid)?;
        let sink_source = |callee| {
            let UnitCallableTarget::Declaration(id) = callee else {
                return None;
            };
            let row = index.declarations().get(id.index())?;
            (row.id() == id && row.kind() == SymbolKind::Function).then_some(row.source_unit())
        };
        let sources = [
            source,
            sink_source(proof.callee()).ok_or_else(invalid)?,
            sink_source(secondary.callee()).ok_or_else(invalid)?,
            sibling,
        ];
        let source_ids = sources.map(|unit| {
            index
                .source_units()
                .get(unit.index())
                .filter(|row| row.id() == unit)
                .map(|row| row.source_id())
        });
        if source_ids
            .iter()
            .enumerate()
            .any(|(i, id)| id.is_none() || source_ids[..i].contains(id))
            || column.rank() != 3
            || guard.false_arm() != Some(arm)
            || guard.false_local().is_some()
            || root.source_unit() != source
            || guard.roots().contains(&root)
            || guard.selectors().contains(&root)
            || origin.source_id() != caller.source_id()
            || origin.source_id() != inputs.parsed.source_id()
            || guard.origins()[2].end() > origin.start()
            || [formation, call, argument]
                .iter()
                .enumerate()
                .any(|(i, id)| {
                    id.source_unit() != source || [formation, call, argument][..i].contains(id)
                })
            || arm.source_unit() != source
            || record.id() != target_id
            || record.kind() != SymbolKind::Function
            || record.source_unit() != sibling
            || sibling_source.id() != sibling
            || sibling_source.source_id() != record.name_span().source_id()
            || inputs.typed.symbol_type(root) != Some(physical.resource)
            || inputs.typed.expression_type(argument) != Some(physical.resource)
        {
            return Err(invalid());
        }
        let ast = inputs.parsed.ast();
        let RefineBody::Block(body) = inputs.body else {
            return Err(invalid());
        };
        let Statement::Block { elements } =
            ast.statements().get(body).map_err(|_| invalid())?.payload()
        else {
            return Err(invalid());
        };
        let [_, _, _, fourth, outer, _, _] = elements.as_slice() else {
            return Err(invalid());
        };
        let Statement::LocalVariable { declaration } = ast
            .statements()
            .get(*fourth)
            .map_err(|_| invalid())?
            .payload()
        else {
            return Err(invalid());
        };
        let Item::Variable {
            name: NameMarker::Present(at),
            kind: VariableKind::Val,
            initializer,
            ..
        } = ast
            .items()
            .get(*declaration)
            .map_err(|_| invalid())?
            .payload()
        else {
            return Err(invalid());
        };
        let resolution = inputs
            .names
            .names()
            .source_units()
            .get(source.index())
            .ok_or_else(invalid)?
            .resolution();
        let symbol = resolution
            .symbols()
            .get(root.symbol().index())
            .ok_or_else(invalid)?;
        let Statement::Expression {
            expression: outer_expr,
        } = ast
            .statements()
            .get(*outer)
            .map_err(|_| invalid())?
            .payload()
        else {
            return Err(invalid());
        };
        let Expression::If {
            else_branch: Some(false_arm),
            ..
        } = ast
            .expressions()
            .get(*outer_expr)
            .map_err(|_| invalid())?
            .payload()
        else {
            return Err(invalid());
        };
        let Statement::ControlBody { elements } = ast
            .statements()
            .get(*false_arm)
            .map_err(|_| invalid())?
            .payload()
        else {
            return Err(invalid());
        };
        let [statement] = elements.as_slice() else {
            return Err(invalid());
        };
        let Statement::Expression {
            expression: actual_call,
        } = ast
            .statements()
            .get(*statement)
            .map_err(|_| invalid())?
            .payload()
        else {
            return Err(invalid());
        };
        if *at != origin
            || *initializer != formation.expression()
            || symbol.id() != root.symbol()
            || symbol.kind() != SymbolKind::Variable
            || symbol.is_synthetic()
            || symbol.span() != origin
            || *outer_expr != guard.outer().expression()
            || *false_arm != arm.statement()
            || *actual_call != call.expression()
        {
            return Err(invalid());
        }
        let node = ast
            .expressions()
            .get(call.expression())
            .map_err(|_| invalid())?;
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = node.payload()
        else {
            return Err(invalid());
        };
        let [arg] = arguments.as_slice() else {
            return Err(invalid());
        };
        let arg_node = ast.expressions().get(arg.value).map_err(|_| invalid())?;
        let callee_node = ast.expressions().get(*callee).map_err(|_| invalid())?;
        let names = inputs.names.names();
        let desc = inputs.typed.call(call).ok_or_else(invalid)?;
        let [mapped] = desc.arguments() else {
            return Err(invalid());
        };
        let sig = inputs
            .typed
            .signatures()
            .declaration(target_id)
            .and_then(|row| row.callable())
            .ok_or_else(invalid)?;
        let [formal] = sig.parameters() else {
            return Err(invalid());
        };
        let void = inputs
            .typed
            .types()
            .builtin(BuiltinType::Unit)
            .ok_or_else(invalid)?;
        if arg.value != argument.expression()
            || arg.mode_marker.is_some()
            || arg.named_prefix.is_some()
            || !type_arguments.is_empty()
            || !matches!(arg_node.payload(), Expression::Name)
            || !matches!(callee_node.payload(), Expression::Name)
            || !matches!(names.references_at(source,arg_node.span()),[row] if row.target()==&UnitReferenceTarget::Symbol(root))
            || !matches!(names.references_at(source,callee_node.span()),[row] if row.target()==&UnitReferenceTarget::Declaration(target_id))
            || desc.expression() != call
            || desc.target() != UnitCallTarget::Declaration(target_id)
            || desc.receiver().is_some()
            || desc.aborts()
            || desc.return_type() != void
            || desc.result_source() != CallableResultSource::Owned
            || desc.borrow_return().is_some()
            || !desc.instance().type_arguments().is_empty()
            || mapped.argument_index() != 0
            || mapped.parameter_index() != 0
            || mapped.mode() != ParameterMode::Value
            || mapped.category() != ExpressionCategory::Place
            || mapped.parameter_type() != physical.resource
            || mapped.crosses_thread()
            || sig.target() != target
            || !sig.has_body()
            || sig.receiver().is_some()
            || !sig.type_parameters().is_empty()
            || sig.return_type() != void
            || sig.result_source() != CallableResultSource::Owned
            || formal.mode() != ParameterMode::Value
            || formal.ty() != physical.resource
            || !inputs.owned.call_site_was_entered(call)
            || inputs.owned.call_may_dispatch(call) != Some(true)
            || !inputs.owned.call_argument_completed(argument)
        {
            return Err(invalid());
        }
        let facts = inputs.owned.value_deliveries();
        let contracts = inputs.owned.call_argument_contracts();
        let drop_index = inputs.drop_index.ok_or_else(invalid)?;
        let [delivery] = drop_index.value_delivery_rows(call, facts) else {
            return Err(invalid());
        };
        let [contract] = drop_index.argument_contract_rows(call, contracts) else {
            return Err(invalid());
        };
        let delivery = facts.get(*delivery).ok_or_else(invalid)?;
        let contract = contracts.get(*contract).ok_or_else(invalid)?;
        if delivery.call() != call
            || delivery.argument() != argument
            || delivery.kind() != UnitValueDeliveryKind::Move
            || !delivery
                .place()
                .is_some_and(|place| place.is_root() && place.root() == root)
            || contract.call() != call
            || contract.argument() != argument
            || contract.parameter_index() != 0
            || contract.kind() != UnitCallArgumentOwnershipKind::Value
            || contract.category() != ExpressionCategory::Place
            || contract.parameter_type() != physical.resource
            || contract.crosses_thread()
            || contract.argument_span() != arg_node.span()
            || contract.call_span() != node.span()
            || contract.parameter_span() != Some(formal.span())
            || drop_index.call_loan_count(call, inputs.owned.loans()) != 0
            || drop_index.direct_call_end_count(call, inputs.owned.direct_call_loan_ends()) != 0
            || !drop_index
                .emission_rows(UnitDropPoint::CallReturn(call), inputs.owned.drops())
                .is_empty()
        {
            return Err(invalid());
        }
        let token = inputs
            .source_plan
            .checked_registered_direct_source(owner_decl, inputs.source_token, call, target_id)
            .ok_or_else(invalid)?;
        let key = inputs.source_plan.source(token).ok_or_else(invalid)?;
        let callee = *inputs.function_ids.get(key).ok_or_else(invalid)?;
        let owner = *builder.bindings.get(&root).ok_or_else(invalid)?;
        let inner = builder.ssa_type(physical.resource, span)?;
        if owners.contains(&owner)
            || callee == physical.edge.callee
            || physical
                .additional
                .is_some_and(|(_, secondary)| secondary.callee == callee)
            || builder.body.slots.get(owner.0) != Some(&EntityType::Value(inner))
            || !matches!(
                builder.types.ssa_types.get(inner.index()),
                Some(SsaTypeKind::HeapOwner { .. })
            )
        {
            return Err(invalid());
        }
        let block = builder.body.blocks.get(entry.0).ok_or_else(invalid)?;
        let [binding] = block
            .statements
            .iter()
            .enumerate()
            .filter(|(_, stmt)| stmt.results == [owner])
            .collect::<Vec<_>>()[..]
        else {
            return Err(invalid());
        };
        let [previous] = block
            .statements
            .iter()
            .enumerate()
            .filter(|(_, stmt)| stmt.results == [owners[2]])
            .collect::<Vec<_>>()[..]
        else {
            return Err(invalid());
        };
        // The actual C slot must derive from its own authored String
        // constructor, not a same-layout payload formed for another root.
        let birth = ThirdBirth::checked(builder, physical.resource, formation, inner, span)?;
        if !birth.matches(
            &block.statements,
            &builder.body.slots,
            previous.0,
            binding.0,
            owner,
            owners,
        ) {
            return Err(invalid());
        }
        Ok(Self {
            root,
            edge: ThirdMove {
                owner,
                callee,
                call_span: node.span(),
            },
        })
    }

    pub(super) fn owner(self) -> Slot {
        self.edge.owner
    }
    pub(super) fn matches_move(self, body: &[RStmt]) -> bool {
        self.edge.matches_move(body)
    }
    pub(super) fn materialize(
        self,
        body: &mut RefinedBody,
        types: &[SsaTypeKind],
        exits: [BlockRef; 2],
        join: BlockRef,
        nullable: SsaTypeId,
        span: Span,
    ) -> Result<ThirdRetirement, LoweringError> {
        self.edge
            .materialize(body, types, exits, join, nullable, span)
    }
}
// This identity is created only by actual predecessor materialization, not
// by looking up a nullable type or slot at the eventual return.
#[derive(Clone, Copy)]
pub(in crate::ssa::refine::build) struct ThirdRetirement {
    slot: Slot,
    retained: BlockRef,
    consumed: BlockRef,
    join: BlockRef,
    nullable: SsaTypeId,
    span: Span,
}

impl ThirdRetirement {
    pub(super) fn slot(self) -> Slot {
        self.slot
    }
    fn matches(
        self,
        movement: ThirdMove,
        peers: [Slot; 3],
        body: &RefinedBody,
        join: BlockRef,
    ) -> bool {
        if self.join != join
            || peers.contains(&self.slot)
            || body.slots.get(self.slot.0) != Some(&EntityType::Value(self.nullable))
            || body.slots.get(peers[0].0) != Some(&EntityType::Value(self.nullable))
            || !exact_join(body, [self.retained, self.consumed], join)
        {
            return false;
        }
        let Some((kept, kept_tail)) = body.blocks[self.retained.0].statements.split_first() else {
            return false;
        };
        let [call, empty, consumed_tail @ ..] = body.blocks[self.consumed.0].statements.as_slice()
        else {
            return false;
        };
        if !movement.matches_move(std::slice::from_ref(call))
            || kept.span != self.span
            || empty.span != self.span
            || kept.results != [self.slot]
            || empty.results != [self.slot]
            || !matches!(kept.op,ROp::NullableWrap{nullable,owner} if nullable==self.nullable && owner==movement.owner)
            || !matches!(empty.op,ROp::NullableNull{nullable} if nullable==self.nullable)
        {
            return false;
        }
        // Pair transport appends its own slots on these two edges. It may
        // neither redefine nor use the independently materialized C slot or
        // take the original C owner a second time.
        !kept_tail.iter().chain(consumed_tail).any(|row| {
            row.results.contains(&self.slot)
                || row.results.contains(&movement.owner)
                || row
                    .op
                    .operands()
                    .iter()
                    .any(|slot| *slot == self.slot || *slot == movement.owner)
        })
    }
}

// Validate the dedicated slot before final cleanup; the generic carrier
// still contains only A and B. The caller emits this exact C drop first.
pub(super) fn valid_retirement(
    expected: Option<ThirdPhysical>,
    third: Option<ThirdRetirement>,
    peers: [Slot; 3],
    body: &RefinedBody,
    join: BlockRef,
) -> bool {
    match (expected, third) {
        (None, None) => true,
        (Some(column), Some(retirement)) => retirement.matches(column.edge, peers, body, join),
        _ => false,
    }
}

impl ThirdMove {
    fn matches_move(self, body: &[RStmt]) -> bool {
        matches!(body,[stmt] if stmt.span==self.call_span && stmt.results.is_empty()
            && matches!(&stmt.op, ROp::DirectCall{callee, receiver:None, arguments}
                if *callee==self.callee && arguments==&[self.owner]))
    }
    // The existing outer guarded phase has already authenticated predecessor
    // identity and completeness; repeat the exact move on the actual false
    // edge and use the existing checked owner materializer, not the inner
    // split helper (which expects the retained edge to be an arm entry).
    fn materialize(
        self,
        body: &mut RefinedBody,
        types: &[SsaTypeKind],
        [retained, consumed]: [BlockRef; 2],
        join: BlockRef,
        nullable: SsaTypeId,
        span: Span,
    ) -> Result<ThirdRetirement, LoweringError> {
        let invalid = || error(LoweringErrorKind::InvalidModel, span);
        if !exact_join(body, [retained, consumed], join)
            || !body
                .blocks
                .get(retained.0)
                .is_some_and(|block| block.statements.is_empty())
            || !self.matches_move(&body.blocks.get(consumed.0).ok_or_else(invalid)?.statements)
        {
            return Err(invalid());
        }
        let slot = super::super::optional_owner::OwnerPredecessors { consumed, retained }
            .materialize(body, types, self.owner, nullable, join, span)?;
        Ok(ThirdRetirement {
            slot,
            retained,
            consumed,
            join,
            nullable,
            span,
        })
    }
}

#[cfg(test)]
mod birth_tests;

// Pure physical mutation controls. They do not fabricate a sealed FE
// receipt, authorize a route, or stand in for the real Project gate.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssa::model::Program;
    use lang_frontend::source::SourceMap;

    #[test]
    fn third_move_and_checked_predecessors_reject_identity_polarity_and_retirement_errors() {
        let mut sources = SourceMap::new();
        let source = sources.add_source("cf-third.ko", "guarded call").unwrap();
        let other = sources.add_source("wrong.ko", "guarded call").unwrap();
        let span = sources.span(source, 0, 7).unwrap();
        let call = sources.span(source, 8, 12).unwrap();
        let wrong_span = sources.span(other, 8, 12).unwrap();
        let mut program = Program::default();
        let module = program.add_module("cf-third");
        let m = program.module_mut(module).unwrap();
        let inner = m.declare_heap_owner("Guard").unwrap();
        let nullable = m.add_nullable_handle_type(inner).unwrap();
        let callee = FunctionId { module, index: 0 };
        let wrong_callee = FunctionId { module, index: 1 };
        let mut body = RefinedBody::default();
        let owner = body.slot(EntityType::Value(inner));
        let wrong_owner = body.slot(EntityType::Value(inner));
        let [a, b, p] = [
            body.slot(EntityType::Value(nullable)),
            body.slot(EntityType::Value(nullable)),
            body.slot(EntityType::Value(inner)),
        ];
        let [yes, no, join, extra] = std::array::from_fn(|_| body.block());
        body.blocks[yes.0].terminator = Some((RTerm::Goto(join), span));
        body.blocks[no.0].terminator = Some((RTerm::Goto(join), span));
        let movement = ThirdMove {
            owner,
            callee,
            call_span: call,
        };
        let direct = |target, argument, at| RStmt {
            op: ROp::DirectCall {
                callee: target,
                receiver: None,
                arguments: vec![argument],
            },
            results: vec![],
            span: at,
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
        };
        let valid = direct(callee, owner, call);
        // An extra complete String output, not a fictitious refined opcode
        // or an ill-typed extra operand. The false arm must contain only
        // the sealed sink call.
        let string = m.add_string_owner_type();
        let message = body.slot(EntityType::Value(string));
        let place = body.slot(EntityType::Place(string));
        let loan = body.slot(EntityType::Loan {
            kind: LoanKind::Shared,
            target: string,
        });
        let row = |op, result: Option<Slot>| RStmt {
            op,
            results: result.into_iter().collect(),
            span: call,
            loop_tag: None,
            fresh_loop_tag: None,
            loan_tag: None,
        };
        let mut with_extra_output = vec![valid.clone()];
        with_extra_output.extend([
            row(
                ROp::StringLiteral {
                    string,
                    bytes: b"bad".to_vec(),
                },
                Some(message),
            ),
            row(ROp::RootPlace { owner: message }, Some(place)),
            row(
                ROp::BorrowBegin {
                    place,
                    kind: LoanKind::Shared,
                },
                Some(loan),
            ),
            row(ROp::PrintString { value: loan }, None),
            row(ROp::BorrowEnd { loan }, None),
            row(ROp::Drop { owner: message }, None),
        ]);
        let original_slots = body.slots.len();
        for rows in [
            vec![],
            vec![direct(wrong_callee, owner, call)],
            vec![direct(callee, wrong_owner, call)],
            vec![direct(callee, owner, wrong_span)],
            with_extra_output,
        ] {
            body.blocks[no.0].statements = rows;
            assert!(
                movement
                    .materialize(&mut body, &m.types, [yes, no], join, nullable, span)
                    .is_err()
            );
            assert_eq!(body.slots.len(), original_slots);
            assert!(body.blocks[yes.0].statements.is_empty());
        }
        body.blocks[no.0].statements = vec![valid];
        assert!(
            movement
                .materialize(&mut body, &m.types, [no, yes], join, nullable, span)
                .is_err()
        );
        body.blocks[extra.0].terminator = Some((RTerm::Goto(join), span));
        assert!(
            movement
                .materialize(&mut body, &m.types, [yes, no], join, nullable, span)
                .is_err()
        );
        body.blocks[extra.0].terminator = None;
        assert_eq!(body.slots.len(), original_slots);
        let retirement = movement
            .materialize(&mut body, &m.types, [yes, no], join, nullable, span)
            .unwrap();
        let result = retirement.slot();
        assert!(
            matches!(body.blocks[yes.0].statements.as_slice(),[RStmt{op:ROp::NullableWrap{nullable:actual,owner:source},results,..}]
            if *actual==nullable && *source==owner && results.as_slice()==[result])
        );
        assert!(
            matches!(body.blocks[no.0].statements.as_slice(),[_,RStmt{op:ROp::NullableNull{nullable:actual},results,..}]
            if *actual==nullable && results.as_slice()==[result])
        );
        assert!(retirement.matches(movement, [a, b, p], &body, join));
        let unrelated_nullable = body.slot(EntityType::Value(nullable));
        // Give the unrelated handle real definitions on both predecessors.
        // Its type and join are valid, but it is not C's Wrap/Null receipt.
        for edge in [yes, no] {
            body.assign_partial_resource_edge(
                edge,
                ROp::NullableNull { nullable },
                unrelated_nullable,
                span,
            );
        }

        let mut wrong = retirement;
        wrong.slot = unrelated_nullable;
        assert!(!wrong.matches(movement, [a, b, p], &body, join));
        let mut wrong = retirement;
        wrong.slot = a;
        assert!(!wrong.matches(movement, [a, b, p], &body, join));
        let mut wrong = retirement;
        wrong.slot = wrong_owner;
        assert!(!wrong.matches(movement, [a, b, p], &body, join));
        let mut wrong = retirement;
        wrong.retained = no;
        wrong.consumed = yes;
        assert!(!wrong.matches(movement, [a, b, p], &body, join));
        // A later mutation replacing the actual retained operand also fails
        // even if the retirement slot and nullable layout stay unchanged.
        body.blocks[yes.0].statements[0].op = ROp::NullableWrap {
            nullable,
            owner: wrong_owner,
        };
        assert!(!retirement.matches(movement, [a, b, p], &body, join));
        body.blocks[yes.0].statements.clear();
        assert!(!retirement.matches(movement, [a, b, p], &body, join));
        assert!(valid_retirement(None, None, [a, b, p], &body, join));
        assert!(!valid_retirement(
            None,
            Some(retirement),
            [a, b, p],
            &body,
            join
        ));
    }
}
