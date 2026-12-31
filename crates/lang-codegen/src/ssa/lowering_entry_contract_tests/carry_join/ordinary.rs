//! Actual ordinary Refine uses distinct arm transport columns even when
//! their Copyable values have the same authentic entry seed. The historical
//! forced per-family raw-column oracle is retired for this migrated test only.
use super::*;
use crate::ssa::model::{Instruction, Module};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub(super) struct JoinContext<'a> {
    pub(super) sources: &'a SourceMap,
    pub(super) parsed: &'a ParsedFile,
    pub(super) same: bool,
}

pub(super) fn assert_lineage(
    JoinContext {
        sources,
        parsed,
        same,
    }: JoinContext<'_>,
    module: &Module,
    graph: &Graph<'_>,
    [when_true, when_false]: [BlockId; 2],
    calls: &[&Instruction],
    arguments: &[&Vec<EntityId>],
) {
    let function = graph.function;
    let entry = graph_entry(function);
    let seed = entry.parameters[0];
    let merge = calls[0].block;
    let [(if_node, then_body, else_body)] = parsed
        .ast()
        .expressions()
        .iter()
        .filter_map(|(_, node)| match *node.payload() {
            Expression::If {
                then_branch,
                else_branch: Some(else_branch),
                ..
            } => Some((node, then_branch, else_branch)),
            _ => None,
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("one exact authored If")
    };
    assert_eq!(graph.blocks.len(), 4);
    assert_eq!(graph.edges.len(), 4);
    assert!(entry.instructions.is_empty());
    assert_eq!(
        graph.block(merge).unwrap().origin,
        Origin::Source(if_node.span())
    );
    let merge_ops = graph.ops(merge).unwrap();
    assert_eq!(
        merge_ops.as_slice(),
        calls,
        "actual calls occur once, in order, at the merge"
    );
    assert_eq!(
        graph.block(merge).unwrap().parameters.len(),
        if same { 3 } else { 2 }
    );
    let pending = column(graph, merge, arguments[0][0]);
    let selected = column(graph, merge, arguments[0][1]);
    assert_ne!(arguments[0][0], arguments[0][1]);
    let named = same.then(|| {
        let named = arguments[1][0];
        assert_ne!(named, arguments[0][0]);
        assert_ne!(named, arguments[0][1]);
        column(graph, merge, named)
    });
    for (arm, statement, true_arm) in [(when_true, then_body, true), (when_false, else_body, false)]
    {
        graph.incoming_from(arm, &[entry.id]).unwrap();
        let span = parsed.ast().statements().get(statement).unwrap().span();
        let block = graph.block(arm).unwrap();
        assert_eq!(
            block.origin,
            Origin::Source(span),
            "authored branch polarity"
        );
        let term = block.terminator.as_ref().unwrap();
        assert_eq!(term.origin, Origin::Source(if_node.span()));
        let TerminatorKind::Branch(edge) = &term.kind else {
            panic!("unique arm exit")
        };
        assert_eq!(edge.target, merge);
        let incoming = |column: &[(BlockId, EntityId)]| {
            one(
                column
                    .iter()
                    .filter_map(|(from, entity)| (*from == arm).then_some(*entity)),
                "one exact arm operand",
            )
            .unwrap()
        };
        let prior = incoming(&pending);
        let chosen = incoming(&selected);
        let arm_transport = |value| {
            let data = function.entity(value).unwrap();
            let Definition::BlockParameter { block, index } = data.definition else {
                panic!("authentic arm transport")
            };
            assert_eq!(block, arm);
            assert_eq!(
                graph.block(arm).unwrap().parameters.get(index),
                Some(&value)
            );
            assert_eq!(data.origin, Origin::Source(span));
            graph.anchored(value, &[seed]).unwrap();
        };
        arm_transport(prior);
        if true_arm || same {
            assert!(block.instructions.is_empty());
            arm_transport(chosen);
        } else {
            let zero = graph.definition(chosen).unwrap();
            assert_eq!(block.instructions, [zero.id]);
            assert_eq!(zero.block, arm);
            assert_eq!(
                zero.operation,
                Operation::Constant(ScalarConstant::Integer(0))
            );
            let zero_origin = one(
                parsed.ast().expressions().iter().filter_map(|(_, node)| {
                    let at = node.span();
                    (at.source_id() == span.source_id()
                        && span.start() <= at.start()
                        && at.end() <= span.end()
                        && sources.slice(at) == Ok("0"))
                    .then_some(at)
                }),
                "exact authored false-arm zero",
            )
            .unwrap();
            assert_eq!(zero.origin, Origin::Source(zero_origin));
            assert_ne!(prior, chosen);
        }
        if let Some(named) = &named {
            arm_transport(incoming(named));
        }
    }
    // Confirm the callee really returns its first input, not merely that its
    // name and invocation match. The caller Return identity is checked above.
    for call in calls {
        let Operation::DirectCall { callee, .. } = call.operation else {
            unreachable!()
        };
        let take = module.function(callee).unwrap();
        let [body] = take.blocks.as_slice() else {
            panic!("one actual take body")
        };
        assert!(take.instructions.is_empty());
        let [EntityId::Value(first), EntityId::Value(_)] = body.parameters.as_slice() else {
            panic!("actual take parameters")
        };
        let term = body.terminator.as_ref().unwrap();
        assert_eq!(
            term.kind,
            TerminatorKind::Return {
                values: vec![*first]
            }
        );
        assert_eq!(term.origin, take.origin);
    }
}

pub(super) fn reject_mutations(
    sources: &SourceMap,
    parsed: &ParsedFile,
    program: &mut Program,
    entry: FunctionId,
    modes: Option<&[ParameterMode]>,
    same: bool,
) {
    let original = program
        .module(entry.module())
        .unwrap()
        .function(entry)
        .unwrap()
        .clone();
    // Mutations retain actual program ownership and all real entity IDs; the
    // verifier runs on the same program with only the selected function changed.
    let mut wrong = original.clone();
    if same {
        let last = wrong
            .instructions
            .iter_mut()
            .filter(|row| matches!(row.operation, Operation::DirectCall { .. }))
            .last()
            .unwrap();
        let Operation::DirectCall { arguments, .. } = &mut last.operation else {
            unreachable!()
        };
        assert_ne!(arguments[0], arguments[1]);
        arguments[1] = arguments[0];
    } else {
        let call = wrong
            .instructions
            .iter()
            .find(|row| matches!(row.operation, Operation::DirectCall { .. }))
            .unwrap();
        let Operation::DirectCall { arguments, .. } = &call.operation else {
            unreachable!()
        };
        let slot = |value| match wrong.entity(value).unwrap().definition {
            Definition::BlockParameter { block, index } => {
                assert_eq!(block, call.block);
                index
            }
            _ => panic!("actual call merge column"),
        };
        let (pending, selected) = (slot(arguments[0]), slot(arguments[1]));
        let header = graph_entry(&wrong).terminator.as_ref().unwrap();
        let TerminatorKind::Conditional { when_false, .. } = &header.kind else {
            unreachable!()
        };
        let arm = when_false.target;
        let TerminatorKind::Branch(edge) =
            &mut wrong.blocks[arm.index()].terminator.as_mut().unwrap().kind
        else {
            unreachable!()
        };
        assert_ne!(edge.arguments[pending], edge.arguments[selected]);
        edge.arguments[selected] = edge.arguments[pending];
    }
    check_mutation(
        JoinContext {
            sources,
            parsed,
            same,
        },
        program,
        entry,
        modes,
        &original,
        wrong,
        "wrong actual operand",
    );
    let mut wrong = original.clone();
    let header = wrong.entry_block().unwrap();
    let TerminatorKind::Conditional {
        when_true,
        when_false,
        ..
    } = &mut wrong.blocks[header.index()]
        .terminator
        .as_mut()
        .unwrap()
        .kind
    else {
        unreachable!()
    };
    std::mem::swap(when_true, when_false);
    check_mutation(
        JoinContext {
            sources,
            parsed,
            same,
        },
        program,
        entry,
        modes,
        &original,
        wrong,
        "wrong actual branch polarity",
    );
}

fn check_mutation(
    JoinContext {
        sources,
        parsed,
        same,
    }: JoinContext<'_>,
    program: &mut Program,
    entry: FunctionId,
    modes: Option<&[ParameterMode]>,
    original: &Function,
    wrong: Function,
    label: &str,
) {
    *program
        .module_mut(entry.module())
        .unwrap()
        .function_mut(entry)
        .unwrap() = wrong;
    let verified = crate::ssa::verify::verify_program(program);
    let rejected = catch_unwind(AssertUnwindSafe(|| {
        scalar_join(sources, parsed, program, entry, modes, same)
    }))
    .is_err();
    *program
        .module_mut(entry.module())
        .unwrap()
        .function_mut(entry)
        .unwrap() = original.clone();
    verified.expect("actual negative stays verifier-valid");
    assert!(rejected, "ordinary source/edge oracle accepted {label}");
}

// Diagnostic only: preserve the actual emitted program and original entity
// definitions when the strict ordinary oracle rejects a physical product.
pub(super) fn report_failed(
    label: &str,
    sources: &SourceMap,
    source: lang_frontend::source::SourceId,
    text: &str,
    program: &Program,
) {
    eprintln!(
        "{label} actual source {source:?} {:?}: {text:?}",
        sources.source_name(source)
    );
    eprintln!(
        "{label} actual SSA:\n{}",
        crate::ssa::render_program(program)
    );
    for function in program.modules.iter().flat_map(|module| &module.functions) {
        for block in &function.blocks {
            for parameter in &block.parameters {
                eprintln!(
                    "{label} actual parameter function={:?} block={:?} entity={parameter:?} data={:?}",
                    function.id(),
                    block.id,
                    function.entity(*parameter)
                );
            }
        }
    }
}
