//! Independent source-qualified complete physical certificate for one bounded
//! writer-wrapper. The module verifier consumes only its exact formation and
//! held-loan identity; the generic ownership and escape checks still run.
use super::{AssignmentOperator, SourcePlan};
use crate::ssa::model::{
    AbortReason, Block, CaptureSlot, CheckedArithmeticOperator, ClosureCaptureMode,
    ClosureCaptureOperand, Definition, Edge, EntityId, EntityType, Function, FunctionId,
    Instruction, InstructionId, LoanId, LoanKind, Module, Operation, Origin, PlaceAccess,
    ScalarConstant, SsaTypeId, SsaTypeKind, TerminatorKind, ValueId,
};
use lang_frontend::source::Span;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct Physical {
    pub(in crate::ssa) host: FunctionId,
    pub(in crate::ssa) writer_thunk: FunctionId,
    pub(in crate::ssa) wrapper_thunk: FunctionId,
    pub(in crate::ssa) root: LoanId,
    pub(in crate::ssa) initial: ValueId,
    pub(in crate::ssa) held: LoanId,
    pub(in crate::ssa) writer: ValueId,
    pub(in crate::ssa) wrapper: ValueId,
    pub(in crate::ssa) view: LoanId,
    pub(in crate::ssa) parent: LoanId,
}

/// Source-only projection into physical verification. The SSA model carries
/// physical IDs and immutable source spans/literals, never Unit symbol/expression
/// IDs or a raw frontend fact provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SourceTape {
    host_span: Span,
    root_initializer_span: Span,
    root_initializer_literal: i128,
    root_statement_span: Span,
    writer_binding_span: Span,
    writer_span: Span,
    writer_assignment_span: Span,
    writer_assignment_target_span: Span,
    writer_assignment_value_span: Span,
    writer_assignment_literal: i128,
    shape: WriteShape,
    wrapper_binding_span: Span,
    wrapper_span: Span,
    ingress_span: Span,
    calls: Vec<Span>,
    call_refs: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum WriteShape {
    Assign,
    AddPrint(PrintTape),
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct PrintTape {
    argument_span: Span,
    interpolation_span: Span,
    span: Span,
}

impl SourceTape {
    pub(super) fn from_plan(p: &SourcePlan) -> Option<Self> {
        let shape = match (p.writer_assignment_operator, &p.writer_print) {
            (AssignmentOperator::Assign, None) => WriteShape::Assign,
            (AssignmentOperator::AddAssign, Some(print)) => WriteShape::AddPrint(PrintTape {
                argument_span: print.argument_span,
                interpolation_span: print.interpolation_span,
                span: print.span,
            }),
            _ => return None,
        };
        Some(Self {
            host_span: p.host_span,
            root_initializer_span: p.root_initializer_span,
            root_initializer_literal: p.root_initializer_literal,
            root_statement_span: p.root_statement_span,
            writer_binding_span: p.writer_binding_span,
            writer_span: p.writer_span,
            writer_assignment_span: p.writer_assignment_span,
            writer_assignment_target_span: p.writer_assignment_target_span,
            writer_assignment_value_span: p.writer_assignment_value_span,
            writer_assignment_literal: p.writer_assignment_literal,
            shape,
            wrapper_binding_span: p.wrapper_binding_span,
            wrapper_span: p.wrapper_span,
            ingress_span: p.ingress_span,
            calls: p.calls.iter().map(|(_, span)| *span).collect(),
            call_refs: p.call_refs.clone(),
        })
    }
}

/// Source-authenticated receipt, paired with actual model identities by the emitter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::ssa) struct Receipt {
    source: SourceTape,
    ids: Physical,
}
impl Receipt {
    pub(in crate::ssa) fn new(source: &SourcePlan, ids: Physical) -> Option<Self> {
        Some(Self {
            source: SourceTape::from_plan(source)?,
            ids,
        })
    }
    #[cfg(test)]
    pub(super) fn test_parts(&self) -> (&SourceTape, Physical) {
        (&self.source, self.ids)
    }
}

fn function(functions: &[Function], id: FunctionId) -> Option<&Function> {
    let f = functions.get(id.index())?;
    (f.id == id).then_some(f)
}

fn source(row: &Instruction, span: Span) -> bool {
    row.origin == Origin::Source(span)
}

fn loan(row: &Instruction) -> Option<LoanId> {
    let [EntityId::Loan(id)] = row.results.as_slice() else {
        return None;
    };
    Some(*id)
}
fn value(row: &Instruction) -> Option<ValueId> {
    let [EntityId::Value(id)] = row.results.as_slice() else {
        return None;
    };
    Some(*id)
}
fn place(row: &Instruction) -> Option<crate::ssa::model::PlaceId> {
    let [EntityId::Place(id)] = row.results.as_slice() else {
        return None;
    };
    Some(*id)
}
fn definition(f: &Function, id: EntityId) -> Option<&Instruction> {
    let Definition::InstructionResult {
        instruction,
        index: 0,
    } = f.entity(id)?.definition
    else {
        return None;
    };
    let row = f.instruction(instruction)?;
    (row.results == [id]).then_some(row)
}

/// A complete, nonduplicated block/instruction topology, not a subsequence.
fn topology(f: &Function) -> Option<()> {
    let mut seen = BTreeSet::new();
    for (index, b) in f.blocks.iter().enumerate() {
        if b.id.index() != index || f.block(b.id)? != b || b.terminator.is_none() {
            return None;
        }
        for &id in &b.instructions {
            let row = f.instruction(id)?;
            if row.id != id || row.block != b.id || !seen.insert(id) {
                return None;
            }
        }
    }
    (seen.len() == f.instructions.len()).then_some(())
}

fn tape<'f>(f: &'f Function, block: &Block) -> Option<Vec<&'f Instruction>> {
    block
        .instructions
        .iter()
        .map(|&id| f.instruction(id))
        .collect()
}

fn unit(f: &Function, expected: Span) -> bool {
    f.origin == Origin::Source(expected)
        && f.receiver.is_none()
        && f.borrow_return.is_none()
        && f.carrier_return.is_none()
        && !f.never_returns
        && f.return_types.is_empty()
}
fn normal_return(block: &Block, span: Span) -> bool {
    block.terminator.as_ref().is_some_and(|t| {
        t.origin == Origin::Source(span)
            && t.abort.is_none()
            && matches!(&t.kind, TerminatorKind::Return{values} if values.is_empty())
    })
}

fn unit_layout(
    module: &Module,
    closure: SsaTypeId,
    mode: ClosureCaptureMode,
) -> Option<(SsaTypeId, SsaTypeId)> {
    let SsaTypeKind::ConcreteClosure {
        signature,
        environment,
        captures,
        ..
    } = module.type_kind(closure)?
    else {
        return None;
    };
    let [capture] = captures.as_slice() else {
        return None;
    };
    if !signature.parameters.is_empty()
        || !signature.returns.is_empty()
        || signature.never_returns
        || capture.mode != mode
    {
        return None;
    }
    Some((*environment, capture.ty))
}
fn env(f: &Function, ty: SsaTypeId) -> Option<LoanId> {
    let [EntityId::Loan(e)] = f.blocks.first()?.parameters.as_slice() else {
        return None;
    };
    (f.entity(EntityId::Loan(*e))?.ty
        == EntityType::Loan {
            kind: LoanKind::Shared,
            target: ty,
        })
    .then_some(*e)
}

#[derive(Default)]
struct Entries(BTreeMap<FunctionId, Option<InstructionId>>);
impl Entries {
    /// One module-wide scan, including every bare/direct source of function identity.
    fn new(functions: &[Function]) -> Self {
        let mut entries = Self::default();
        for row in functions.iter().flat_map(|f| &f.instructions) {
            let (id, formation) = match row.operation {
                Operation::ClosureConstruct { thunk, .. } => (thunk, Some(row.id)),
                Operation::DirectCall { callee, .. }
                | Operation::BorrowCall { callee, .. }
                | Operation::RangeCall { callee, .. }
                | Operation::FunctionAddress { target: callee }
                | Operation::ContainerGenerate {
                    initializer: callee,
                    ..
                } => (callee, None),
                _ => continue,
            };
            entries
                .0
                .entry(id)
                .and_modify(|entry| *entry = None)
                .or_insert(formation);
        }
        entries
    }
    fn one(&self, id: FunctionId, formation: InstructionId) -> bool {
        self.0.get(&id) == Some(&Some(formation))
    }
}

fn transported(f: &Function, edge: &Edge, source: EntityId) -> Option<EntityId> {
    let target = f.block(edge.target)?;
    let mut rows = edge
        .arguments
        .iter()
        .zip(&target.parameters)
        .filter_map(|(&arg, &param)| (arg == source).then_some(param));
    let only = rows.next()?;
    (rows.next().is_none() && f.entity(only)?.ty == f.entity(source)?.ty).then_some(only)
}

fn writer(f: &Function, plan: &SourceTape, environment: LoanId, int: SsaTypeId) -> Option<()> {
    let entry = f.blocks.first()?;
    let rows = tape(f, entry)?;
    let project = *rows.first()?;
    let root = loan(project)?;
    if !source(project, plan.writer_assignment_target_span)
        || project.operation
            != Operation::CaptureSlot(CaptureSlot::Project {
                environment,
                field: 0,
            })
        || f.entity(EntityId::Loan(root))?.ty
            != (EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: int,
            })
    {
        return None;
    }
    let constant = |row: &Instruction| {
        if !source(row, plan.writer_assignment_value_span)
            || row.operation
                != Operation::Constant(ScalarConstant::Integer(plan.writer_assignment_literal))
        {
            return None;
        }
        let id = value(row)?;
        (f.entity(EntityId::Value(id))?.ty == EntityType::Value(int)).then_some(id)
    };
    let assignment = plan.writer_assignment_span;
    match &plan.shape {
        WriteShape::Assign => {
            let [_, rhs, mutate, end] = rows.as_slice() else {
                return None;
            };
            let rhs = constant(rhs)?;
            if f.blocks.len() != 1
                || !source(mutate, assignment)
                || mutate.operation
                    != (Operation::LoanMutate {
                        loan: root,
                        value: rhs,
                    })
                || !source(end, plan.writer_span)
                || end.operation != (Operation::BorrowEnd { loan: root })
                || !normal_return(entry, plan.writer_span)
            {
                return None;
            }
        }
        WriteShape::AddPrint(print) => {
            let [_, read, rhs, checked] = rows.as_slice() else {
                return None;
            };
            let before = value(read)?;
            let rhs = constant(rhs)?;
            if !source(read, assignment)
                || read.operation
                    != (Operation::Read {
                        source: PlaceAccess::Loan(root),
                    })
                || !source(checked, assignment)
                || checked.operation
                    != (Operation::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Add,
                        left: before,
                        right: rhs,
                    })
            {
                return None;
            }
            let [EntityId::Value(updated), EntityId::Value(failed)] = checked.results.as_slice()
            else {
                return None;
            };
            let term = entry.terminator.as_ref()?;
            let TerminatorKind::Conditional {
                condition,
                when_true,
                when_false,
            } = &term.kind
            else {
                return None;
            };
            if *condition != *failed
                || term.origin != Origin::Source(assignment)
                || term.abort.is_some()
                || f.blocks.len() != 3
                || when_true.target == entry.id
                || when_false.target == entry.id
                || when_true.target == when_false.target
            {
                return None;
            }
            // Actual emitter transports the exact projected slot and checked result
            // to both targets; the failure edge never writes or prints.
            if when_true.arguments != [EntityId::Loan(root), EntityId::Value(*updated)]
                || when_false.arguments != when_true.arguments
            {
                return None;
            }
            let abort = f.block(when_true.target)?;
            let [EntityId::Loan(fail_root), EntityId::Value(fail_result)] =
                abort.parameters.as_slice()
            else {
                return None;
            };
            if transported(f, when_true, EntityId::Loan(root))? != EntityId::Loan(*fail_root)
                || transported(f, when_true, EntityId::Value(*updated))?
                    != EntityId::Value(*fail_result)
                || !abort.instructions.is_empty()
            {
                return None;
            }
            let abort_term = abort.terminator.as_ref()?;
            if abort_term.kind != TerminatorKind::Abort
                || abort_term.origin != Origin::Source(assignment)
                || abort_term.abort
                    != Some(AbortReason::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Add,
                        divisor: rhs,
                    })
            {
                return None;
            }
            let normal = f.block(when_false.target)?;
            let [EntityId::Loan(live), EntityId::Value(new_value)] = normal.parameters.as_slice()
            else {
                return None;
            };
            if transported(f, when_false, EntityId::Loan(root))? != EntityId::Loan(*live)
                || transported(f, when_false, EntityId::Value(*updated))?
                    != EntityId::Value(*new_value)
            {
                return None;
            }
            let tape = tape(f, normal)?;
            let [
                mutate,
                read,
                format,
                empty,
                append,
                part_drop,
                base,
                borrow,
                printed,
                print_end,
                acc_drop,
                end,
            ] = tape.as_slice()
            else {
                return None;
            };
            let current = value(read)?;
            let part = value(format)?;
            let empty_value = value(empty)?;
            let accumulator = value(append)?;
            let print_place = place(base)?;
            let print_loan = loan(borrow)?;
            if !source(append, print.interpolation_span)
                || !source(part_drop, print.interpolation_span)
                || !source(base, print.argument_span)
                || !source(borrow, print.argument_span)
                || !source(print_end, print.span)
                || !source(acc_drop, print.argument_span)
                || !source(end, plan.writer_span)
            {
                return None;
            }
            if !source(mutate, assignment)
                || mutate.operation
                    != (Operation::LoanMutate {
                        loan: *live,
                        value: *new_value,
                    })
                || !source(read, print.interpolation_span)
                || read.operation
                    != (Operation::Read {
                        source: PlaceAccess::Loan(*live),
                    })
                || !source(format, print.interpolation_span)
                || format.operation != (Operation::StringFromScalar { scalar: current })
                || !source(empty, print.argument_span)
                || !matches!(&empty.operation,Operation::StringLiteral{bytes,..} if bytes.is_empty())
                || append.operation
                    != (Operation::StringAppend {
                        owner: empty_value,
                        fragment: EntityId::Value(part),
                    })
                || part_drop.operation != (Operation::Drop { owner: part })
                || base.operation != (Operation::RootPlace { owner: accumulator })
                || borrow.operation
                    != (Operation::BorrowBegin {
                        place: print_place,
                        kind: LoanKind::Shared,
                    })
                || !source(printed, print.span)
                || printed.operation != (Operation::PrintString { value: print_loan })
                || print_end.operation != (Operation::BorrowEnd { loan: print_loan })
                || acc_drop.operation != (Operation::Drop { owner: accumulator })
                || end.operation != (Operation::BorrowEnd { loan: *live })
                || !normal_return(normal, plan.writer_span)
            {
                return None;
            }
        }
        _ => return None,
    }
    Some(())
}

fn wrapper(f: &Function, plan: &SourceTape, environment: LoanId, view_ty: SsaTypeId) -> Option<()> {
    let [block] = f.blocks.as_slice() else {
        return None;
    };
    let rows = tape(f, block)?;
    if !(1..=2).contains(&plan.calls.len())
        || rows.len() != plan.calls.len() + 4
        || !normal_return(block, plan.wrapper_span)
    {
        return None;
    }
    let field = loan(rows[0])?;
    let view = loan(rows[1])?;
    if plan.call_refs.len() != plan.calls.len()
        || !source(rows[0], *plan.call_refs.first()?)
        || !source(rows[1], *plan.call_refs.first()?)
        || !source(rows[rows.len() - 2], plan.wrapper_span)
        || !source(rows[rows.len() - 1], plan.wrapper_span)
    {
        return None;
    }

    if rows[0].operation
        != (Operation::SharedFieldLoan {
            base: environment,
            field: 0,
        })
        || rows[1].operation != (Operation::SharedReferenceFollow { source: field })
        || f.entity(EntityId::Loan(view))?.ty
            != (EntityType::Loan {
                kind: LoanKind::Shared,
                target: view_ty,
            })
    {
        return None;
    }
    for (row, span) in rows[2..rows.len() - 2].iter().zip(&plan.calls) {
        if !source(row, *span)
            || row.operation
                != (Operation::CallableInvokeView {
                    view,
                    arguments: vec![],
                })
        {
            return None;
        }
    }
    if rows[rows.len() - 2].operation != (Operation::BorrowEnd { loan: view })
        || rows[rows.len() - 1].operation != (Operation::BorrowEnd { loan: field })
    {
        return None;
    }
    Some(())
}

fn certify_indexed(
    module: &Module,
    functions: &[Function],
    plan: &SourceTape,
    ids: Physical,
    entries: &Entries,
) -> Option<InstructionId> {
    let host = function(functions, ids.host)?;
    let w = function(functions, ids.writer_thunk)?;
    let wrap = function(functions, ids.wrapper_thunk)?;
    if ids.host == ids.writer_thunk
        || ids.host == ids.wrapper_thunk
        || ids.writer_thunk == ids.wrapper_thunk
        || !unit(host, plan.host_span)
        || !unit(w, plan.writer_span)
        || !unit(wrap, plan.wrapper_span)
    {
        return None;
    }
    for f in [host, w, wrap] {
        topology(f)?;
    }
    let [block] = host.blocks.as_slice() else {
        return None;
    };
    if !block.parameters.is_empty() || !normal_return(block, plan.host_span) {
        return None;
    }
    let rows = tape(host, block)?;
    let [
        init,
        open,
        reborrow,
        formed,
        base,
        parent,
        view,
        wrapped,
        invoke,
        wrap_drop,
        end,
        writer_drop,
    ] = rows.as_slice()
    else {
        return None;
    };
    for (entity, row) in [
        (EntityId::Value(ids.initial), *init),
        (EntityId::Loan(ids.root), *open),
        (EntityId::Loan(ids.held), *reborrow),
        (EntityId::Value(ids.writer), *formed),
        (EntityId::Loan(ids.parent), *parent),
        (EntityId::Loan(ids.view), *view),
        (EntityId::Value(ids.wrapper), *wrapped),
    ] {
        if definition(host, entity)? != row {
            return None;
        }
    }
    let Operation::ClosureConstruct {
        closure: writer_ty,
        thunk: writer_id,
        captures: ref wc,
    } = formed.operation
    else {
        return None;
    };
    let Operation::ClosureConstruct {
        closure: wrapper_ty,
        thunk: wrapper_id,
        captures: ref xc,
    } = wrapped.operation
    else {
        return None;
    };
    if !source(open, plan.root_statement_span)
        || !source(reborrow, plan.writer_span)
        || !source(base, plan.wrapper_span)
        || !source(parent, plan.wrapper_span)
        || !source(view, plan.wrapper_span)
        || !source(wrap_drop, plan.wrapper_binding_span)
        || !source(end, plan.wrapper_binding_span)
        || !source(writer_drop, plan.writer_binding_span)
    {
        return None;
    }
    let (writer_env, int) = unit_layout(module, writer_ty, ClosureCaptureMode::Exclusive)?;
    let (wrapper_env, view_ty) = unit_layout(module, wrapper_ty, ClosureCaptureMode::Shared)?;
    let sig = module.callable_view_signature(view_ty)?;
    if writer_id != ids.writer_thunk
        || wrapper_id != ids.wrapper_thunk
        || wc.as_slice() != [ClosureCaptureOperand::Exclusive(ids.held)]
        || xc.as_slice() != [ClosureCaptureOperand::Shared(ids.view)]
        || module.type_kind(int)
            != Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true,
            })
        || !sig.parameters.is_empty()
        || !sig.returns.is_empty()
        || sig.never_returns
        || !source(init, plan.root_initializer_span)
        || init.operation
            != Operation::Constant(ScalarConstant::Integer(plan.root_initializer_literal))
        || !source(formed, plan.writer_span)
        || !source(wrapped, plan.wrapper_span)
        || open.operation != (Operation::CaptureSlot(CaptureSlot::Open { value: ids.initial }))
        || reborrow.operation != (Operation::ExclusiveRootReborrow { source: ids.root })
        || base.operation != (Operation::RootPlace { owner: ids.writer })
        || parent.operation
            != (Operation::BorrowBegin {
                place: place(base)?,
                kind: LoanKind::Shared,
            })
        || view.operation != (Operation::CallableViewOf { source: ids.parent })
        || !source(invoke, plan.ingress_span)
        || invoke.operation
            != (Operation::CallableInvoke {
                callable: ids.wrapper,
                arguments: vec![],
            })
        || wrap_drop.operation != (Operation::Drop { owner: ids.wrapper })
        || end.operation != (Operation::BorrowEnd { loan: ids.parent })
        || writer_drop.operation != (Operation::Drop { owner: ids.writer })
    {
        return None;
    }
    for id in [ids.root, ids.held] {
        if host.entity(EntityId::Loan(id))?.ty
            != (EntityType::Loan {
                kind: LoanKind::Exclusive,
                target: int,
            })
        {
            return None;
        }
    }
    if host.entity(EntityId::Value(ids.initial))?.ty != EntityType::Value(int)
        || host.entity(EntityId::Value(ids.writer))?.ty != EntityType::Value(writer_ty)
        || host.entity(EntityId::Value(ids.wrapper))?.ty != EntityType::Value(wrapper_ty)
        || host.entity(EntityId::Loan(ids.parent))?.ty
            != (EntityType::Loan {
                kind: LoanKind::Shared,
                target: writer_ty,
            })
        || host.entity(EntityId::Loan(ids.view))?.ty
            != (EntityType::Loan {
                kind: LoanKind::Shared,
                target: view_ty,
            })
    {
        return None;
    }
    // The Copyable slot is opened in the function frame. Wrapper drop, parent
    // end, writer drop precede normal return, with no additional uses/escape.
    // Existing normal-exit machinery reclaims only Copyable roots with no active descendants;
    // the exact full tape never changes that verifier rule.
    writer(w, plan, env(w, writer_env)?, int)?;
    wrapper(wrap, plan, env(wrap, wrapper_env)?, view_ty)?;
    if !entries.one(ids.writer_thunk, formed.id)
        || !entries.one(ids.wrapper_thunk, wrapped.id)
        || entries.0.contains_key(&ids.host)
    {
        return None;
    }
    Some(wrapped.id)
}

/// The certificate is independently recomputed once per module, only when a
/// source receipt exists. Multiple receipts cannot authorize one formation.
pub(in crate::ssa) fn verified_formations(
    module: &Module,
    errors: &mut Vec<crate::ssa::verify::VerifyError>,
) -> BTreeMap<FunctionId, (InstructionId, LoanId)> {
    use crate::ssa::verify::{VerifyError, VerifyErrorKind, VerifyLocation};
    let mut accepted = BTreeMap::new();
    let mut candidates = module
        .functions
        .iter()
        .filter_map(|f| f.narrow_writer.as_ref().map(|receipt| (f, receipt)));
    let Some((function, receipt)) = candidates.next() else {
        return accepted;
    };
    let invalid = || VerifyError {
        kind: VerifyErrorKind::OperationContract {
            reason: "nested writer requires an exact source and complete synchronous capture certificate",
        },
        location: VerifyLocation::Function(function.id),
        origin: Some(function.origin.clone()),
    };
    if candidates.next().is_some() || receipt.ids.host != function.id {
        errors.push(invalid());
        return accepted;
    }
    let entries = Entries::new(&module.functions);
    if let Some(id) = certify_indexed(
        module,
        &module.functions,
        &receipt.source,
        receipt.ids,
        &entries,
    ) {
        accepted.insert(function.id, (id, receipt.ids.held));
    } else {
        errors.push(invalid());
    }
    accepted
}

#[cfg(test)]
fn certify(
    module: &Module,
    functions: &[Function],
    plan: &SourceTape,
    ids: Physical,
) -> Option<InstructionId> {
    let entries = Entries::new(functions);
    certify_indexed(module, functions, plan, ids, &entries)
}

#[cfg(test)]
pub(super) fn check_real_candidate_and_mutations(
    module: &Module,
    plan: &SourceTape,
    ids: Physical,
) {
    assert!(
        certify(module, &module.functions, plan, ids).is_some(),
        "actual full independent wrapper certificate"
    );
    // These clones preserve source/model identities and mutate actual emitted
    // instructions only. They are checked by the certificate directly; the
    // separate actual ordinary tests also exercise the final verifier.
    let negative = |name: &str, mutate: fn(&mut [Function], Physical)| {
        let mut functions = module.functions.clone();
        mutate(&mut functions, ids);
        assert!(
            certify(module, &functions, plan, ids).is_none(),
            "accepted actual mutation {name}"
        );
    };
    negative("wrong same-type initial integer", |fs, p| {
        let row = &mut fs[p.host.index()].instructions[0];
        let Operation::Constant(ScalarConstant::Integer(v)) = &mut row.operation else {
            panic!("initial")
        };
        *v = v.wrapping_add(1);
    });
    negative("whole writer substitution", |fs, p| {
        let row = &mut fs[p.host.index()].instructions[3];
        let Operation::ClosureConstruct { thunk, .. } = &mut row.operation else {
            panic!("writer")
        };
        *thunk = p.wrapper_thunk;
    });
    negative("wrong wrapper source", |fs, p| {
        fs[p.host.index()].instructions[7].operation = Operation::ClosureConstruct {
            closure: match fs[p.host.index()].instructions[7].operation {
                Operation::ClosureConstruct { closure, .. } => closure,
                _ => panic!("wrapper"),
            },
            thunk: p.wrapper_thunk,
            captures: vec![ClosureCaptureOperand::Shared(p.parent)],
        };
    });
    negative("parent remains active while writer dropped", |fs, p| {
        fs[p.host.index()].blocks[0].instructions.swap(10, 11);
    });
    negative("missing final writer drop", |fs, p| {
        fs[p.host.index()].instructions.pop();
        fs[p.host.index()].blocks[0].instructions.pop();
    });
    negative("wrapper calls foreign view", |fs, p| {
        let f = &mut fs[p.wrapper_thunk.index()];
        let [EntityId::Loan(e)] = f.blocks[0].parameters.as_slice() else {
            panic!("env")
        };
        f.instructions[2].operation = Operation::CallableInvokeView {
            view: *e,
            arguments: vec![],
        };
    });
    negative("wrapper keeps field loan", |fs, p| {
        let f = &mut fs[p.wrapper_thunk.index()];
        f.instructions.pop();
        f.blocks[0].instructions.pop();
    });
    negative("writer projection wrong capture field", |fs, p| {
        let first = &mut fs[p.writer_thunk.index()].instructions[0];
        let Operation::CaptureSlot(CaptureSlot::Project { field, .. }) = &mut first.operation
        else {
            panic!("project")
        };
        *field = 1;
    });
    negative("writer RHS wrong same-type literal", |fs, p| {
        let f = &mut fs[p.writer_thunk.index()];
        let row = f
            .instructions
            .iter_mut()
            .find(|r| {
                matches!(
                    &r.operation,
                    Operation::Constant(ScalarConstant::Integer(_))
                )
            })
            .unwrap();
        let Operation::Constant(ScalarConstant::Integer(v)) = &mut row.operation else {
            unreachable!()
        };
        *v = v.wrapping_add(1);
    });
    // Repeated module formation and an independent bare ingress are tested
    // directly against the single-pass index too, not merely the host tape.
    let mut extra = module.functions.clone();
    extra.push(module.functions[ids.host.index()].clone());
    assert!(
        certify(module, &extra, plan, ids).is_none(),
        "duplicate actual module formation"
    );
    let mut extra = module.functions.clone();
    let mut outsider = module.functions[ids.host.index()].clone();
    outsider.instructions.truncate(1);
    outsider.instructions[0].operation = Operation::FunctionAddress {
        target: ids.writer_thunk,
    };
    extra.push(outsider);
    let index = Entries::new(&extra);
    assert_eq!(index.0.get(&ids.writer_thunk), Some(&None));
    assert!(matches!(index.0.get(&ids.wrapper_thunk), Some(Some(_))));
    assert!(
        certify(module, &extra, plan, ids).is_none(),
        "actual module bare ingress"
    );
    if matches!(plan.shape, WriteShape::AddPrint(_)) {
        negative("reversed checked overflow branches", |fs, p| {
            let term = fs[p.writer_thunk.index()].blocks[0]
                .terminator
                .as_mut()
                .unwrap();
            let TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            } = &mut term.kind
            else {
                panic!("checked split")
            };
            std::mem::swap(when_true, when_false);
        });
        negative("print from stale Copyable read", |fs, p| {
            let f = &mut fs[p.writer_thunk.index()];
            let old = value(&f.instructions[1]).unwrap();
            let fmt = f
                .instructions
                .iter_mut()
                .find(|r| matches!(r.operation, Operation::StringFromScalar { .. }))
                .unwrap();
            fmt.operation = Operation::StringFromScalar { scalar: old };
        });
    }
    // These are independent source receipts, not values inferred from capture operands.
    let mut wrong = ids;
    wrong.held = ids.root;
    assert!(
        certify(module, &module.functions, plan, wrong).is_none(),
        "wrong source-held identity"
    );
    let mut wrong = ids;
    wrong.writer = ids.wrapper;
    assert!(
        certify(module, &module.functions, plan, wrong).is_none(),
        "wrong source owner identity"
    );
    eprintln!(
        "complete physical certificate and actual-model mutations accepted only original source/SSA candidate"
    );
}
