//! Evidence for already verified, but route-unclassified, final SSA instances.
//! Role links are not route labels. Use exact FunctionId operands and source
//! expressions; never infer a lowering route from an emitted function name.
use crate::ssa::{
    model::{Definition, FunctionId, Operation, Origin, Program},
    verify_operation::verify_operation,
};
use lang_frontend::parser::{Expression, ParsedFile};
use std::collections::{BTreeMap, BTreeSet};

fn target(operation: &Operation) -> Option<(FunctionId, &'static str)> {
    match operation {
        Operation::ClosureConstruct { thunk, .. } => Some((*thunk, "closure-thunk")),
        Operation::FunctionAddress { target } => Some((*target, "function-address")),
        Operation::ContainerGenerate { initializer, .. } => {
            Some((*initializer, "container-initializer"))
        }
        Operation::DirectCall { callee, .. } => Some((*callee, "direct-call")),
        Operation::BorrowCall { callee, .. } => Some((*callee, "borrow-call")),
        Operation::RangeCall { callee, .. } => Some((*callee, "range-call")),
        _ => None,
    }
}

/// Called only after the actual complete program verifier succeeded. This
/// qualifies incoming instruction operands independently, not observer events.
pub(super) fn report(
    relative: &str,
    layout: &str,
    program: &Program,
    parsed: &[ParsedFile],
    unclassified: &BTreeSet<FunctionId>,
    generated: &[super::generated_routes::Completed],
) {
    if unclassified.is_empty() {
        assert!(
            generated.is_empty(),
            "generated records must correspond to previously unclassified final identities"
        );
        return;
    }
    let mut verified_generated = BTreeSet::new();
    let mut event_by_id = BTreeMap::new();
    for event in generated {
        assert!(
            event_by_id.insert(event.id, event).is_none(),
            "duplicate actual generated completion: {event:?}"
        );
        assert!(
            unclassified.contains(&event.id),
            "actual generated record is not a previously unclassified final identity: {event:?}"
        );
    }
    let mut incoming: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for module in &program.modules {
        for caller in &module.functions {
            for instruction in &caller.instructions {
                let Some((id, role)) = target(&instruction.operation) else {
                    continue;
                };
                if unclassified.contains(&id) {
                    incoming
                        .entry(id)
                        .or_default()
                        .push((module, caller, instruction, role));
                }
            }
        }
    }
    for &id in unclassified {
        let function = program
            .module(id.module())
            .and_then(|module| module.function(id))
            .unwrap();
        let span = function.origin.span();
        // A synthetic anchor is not an authored lambda identity. Match only
        // the actual retained parsed source and unique expression span.
        let lambdas: Vec<_> = if matches!(&function.origin, Origin::Source(_)) {
            parsed
                .iter()
                .filter(|file| file.source_id() == span.source_id())
                .flat_map(|file| file.ast().expressions().iter())
                .filter_map(|(id, expr)| {
                    (expr.span() == span && matches!(expr.payload(), Expression::Lambda { .. }))
                        .then_some(id)
                })
                .collect()
        } else {
            Vec::new()
        };
        let lambda = match lambdas.as_slice() {
            [id] => Some(*id),
            _ => None,
        };
        let formals: Vec<_> = function
            .entry_block()
            .and_then(|b| function.block(b))
            .into_iter()
            .flat_map(|b| &b.parameters)
            .map(|&entity| (entity, function.entity(entity).map(|data| data.ty)))
            .collect();
        let mut roles = BTreeSet::new();
        for &(module, caller, instruction, role) in incoming.get(&id).into_iter().flatten() {
            // Recheck the original verified instruction's type contract only.
            // Full SSA ownership/dominance already ran with the final program.
            let mut errors = Vec::new();
            verify_operation(module, caller, instruction, &mut errors);
            let in_block = instruction.id.function() == caller.id()
                && caller.instruction(instruction.id) == Some(instruction)
                && caller
                    .block(instruction.block)
                    .is_some_and(|block| block.instructions.contains(&instruction.id));
            let operands: Vec<_> = instruction
                .operation
                .entities()
                .into_iter()
                .map(|id| (id, caller.entity(id).map(|data| (data.ty, data.definition))))
                .collect();
            let results: Vec<_> = instruction
                .results
                .iter()
                .copied()
                .enumerate()
                .map(|(index, id)| {
                    let data = caller.entity(id);
                    let exact = data.is_some_and(|data| {
                        data.definition
                            == Definition::InstructionResult {
                                instruction: instruction.id,
                                index,
                            }
                    });
                    (id, data.map(|data| data.ty), exact)
                })
                .collect();
            let verified = in_block
                && errors.is_empty()
                && operands
                    .iter()
                    .all(|(entity, ty)| entity.function() == caller.id() && ty.is_some())
                && results.iter().all(|(entity, ty, exact)| {
                    entity.function() == caller.id() && ty.is_some() && *exact
                });
            if verified {
                roles.insert(role);
            }
            println!(
                "unclassified-incoming\t{relative}\t{layout}\t{id:?}\tcaller={:?}\tinstruction={:?}\tblock={:?}\torigin={:?}\trole={role}\toperation={:?}\tcontract-verified={verified}\toperands={operands:?}\tresults={results:?}\terrors={errors:?}",
                caller.id(),
                instruction.id,
                instruction.block,
                instruction.origin,
                instruction.operation,
            );
        }
        let role = if lambda.is_some()
            && roles.iter().any(|role| {
                matches!(
                    *role,
                    "closure-thunk" | "function-address" | "container-initializer"
                )
            }) {
            "verified-lambda-target"
        } else if !roles.is_empty() {
            "verified-role-linked"
        } else {
            "unresolved"
        };
        if let Some(event) = event_by_id.get(&id) {
            assert_eq!(event.name, function.name);
            assert_eq!(event.origin, function.origin);
            let source = parsed
                .get(event.source_unit.index())
                .expect("actual canonical SourceUnitId");
            assert_eq!(source.source_id(), event.lowering_span.source_id());
            let evidence = &event.source_evidence;
            let (owner_item, _, owner_span) =
                crate::ssa::unit_lower::unwrap_modified(source, evidence.owner_root).unwrap();
            assert_eq!(owner_item, evidence.owner_item);
            assert_eq!(owner_span, evidence.owner_span);
            let owner = source.ast().items().get(evidence.owner_item).unwrap();
            assert_eq!(owner.span(), evidence.owner_span);
            if let Some((expression, span)) = evidence.lambda {
                assert_eq!(expression.source_unit(), event.source_unit);
                let node = source
                    .ast()
                    .expressions()
                    .get(expression.expression())
                    .unwrap();
                assert_eq!(node.span(), span);
                assert!(matches!(node.payload(), Expression::Lambda { .. }));
            }

            assert!(
                lambda.is_some() && !roles.is_empty(),
                "generated completion needs independently verified authored source and incoming operation: {event:?}"
            );
            assert!(verified_generated.insert(id));
            println!(
                "generated-route-verified\t{relative}\t{layout}\t{id:?}\tkind={:?}\torigin={:?}\tlowering-span={:?}\tsource-unit={:?}\tsource-token={:?}\tactual-lowering-owner={:?}\tauthored-root={:?}\tfunction-item={:?}\tactual-lowering-lambda={:?}\tincoming-roles={roles:?}\troute=refine",
                event.kind,
                event.origin,
                event.lowering_span,
                event.source_unit,
                event.source_token,
                evidence.owner,
                evidence.owner_root,
                evidence.owner_item,
                evidence.lambda
            );
        }
        println!(
            "unclassified-role\t{relative}\t{layout}\t{id:?}\torigin={:?}\texact-lambda={lambda:?}\trole-evidence={role}\tincoming-roles={roles:?}\tformals={formals:?}\treturn-types={:?}\troute=unclassified",
            function.origin, function.return_types,
        );
    }
    assert_eq!(
        verified_generated,
        event_by_id.keys().copied().collect::<BTreeSet<_>>()
    );
    println!(
        "generated-route-summary\t{relative}\t{layout}\tverified-refine={}\tremaining-unknown={}\toriginal-unclassified={}",
        verified_generated.len(),
        unclassified.len() - verified_generated.len(),
        unclassified.len()
    );
}
