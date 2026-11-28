//! Actual steady replacement edges supersede the legacy owner/snapshot replay.
use super::*;
use crate::ssa::model::{ClosureCaptureOperand, EntityId, Operation, TerminatorKind};

#[test]
fn exact_legacy_two_round_replacement_drops_only_the_incoming_holder_after_formation() {
    const SOURCE: &str = "fun read(xs: List<Int>) {}
fun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) { var f: () -> Unit = {}
for (flag in flags) { f = if (flag) ({ read(xs) }) else ({ read(ys) }) }
val used = f() }";
    assert_eq!(SOURCE.len(), 209);
    exact_route(SOURCE, |program, run, _| {
        let function = program.module(run.module()).unwrap().function(run).unwrap();
        assert_selected_carrier(SOURCE, function);
        assert_actual_replacements(function);
    });
}

fn assert_actual_replacements(function: &Function) {
    let mut headers = std::collections::BTreeMap::new();
    let mut formations = Vec::new();
    for instruction in &function.instructions {
        let Operation::ClosureConstruct { ref captures, .. } = instruction.operation else {
            continue;
        };
        let [ClosureCaptureOperand::Shared(child)] = captures.as_slice() else {
            panic!("one real child")
        };
        let [holder] = instruction.results.as_slice() else {
            panic!("one real holder")
        };
        let block = function.block(instruction.block).unwrap();
        let TerminatorKind::Branch(edge) = &block.terminator.as_ref().unwrap().kind else {
            panic!("replacement backedge")
        };
        let column = |entity| {
            edge.arguments
                .iter()
                .position(|candidate| *candidate == entity)
                .unwrap()
        };
        let pair = [column(*holder), column(EntityId::Loan(*child))];
        if let Some(previous) = headers.insert(edge.target, pair) {
            assert_eq!(previous, pair);
        }
        formations.push((instruction, block, edge, *holder, *child));
    }
    assert_eq!(headers.len(), 2);
    let mut pairs = std::collections::BTreeSet::new();
    for (formation, block, edge, fresh, child) in formations {
        let operations = block
            .instructions
            .iter()
            .map(|id| function.instruction(*id).unwrap())
            .collect::<Vec<_>>();
        let at = operations
            .iter()
            .position(|inst| inst.id == formation.id)
            .unwrap();
        let drops = operations
            .iter()
            .enumerate()
            .filter_map(|(index, inst)| match inst.operation {
                Operation::Drop { owner } => Some((index, EntityId::Value(owner))),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [(drop_at, old)] = drops.as_slice() else {
            panic!("only the previous holder is retired at replacement");
        };
        let old = *old;
        assert!(
            at < *drop_at,
            "form the genuine new child and holder before retirement"
        );
        assert_ne!(old, fresh);
        let begin = operations[..at]
            .iter()
            .find(|inst| inst.results == [EntityId::Loan(child)])
            .unwrap();
        let Operation::BorrowBegin { place, .. } = begin.operation else {
            panic!("fresh child formation")
        };
        let root = operations[..at]
            .iter()
            .find(|inst| inst.results == [EntityId::Place(place)])
            .unwrap();
        let Operation::RootPlace { owner } = root.operation else {
            panic!("actual backing root")
        };
        let backing = EntityId::Value(owner);
        let ty = function.entity(backing).unwrap().ty;
        let roots = edge
            .arguments
            .iter()
            .filter(|value| function.entity(**value).unwrap().ty == ty)
            .collect::<Vec<_>>();
        assert_eq!(
            roots.len(),
            2,
            "both backed roots remain owned on every role backedge"
        );
        assert!(roots.contains(&&backing));
        assert!(!roots.contains(&&old));
        let predecessor = preceding_holder(function, &headers, block.id, old);
        assert!(pairs.insert((predecessor, edge.target)));
    }
    assert_eq!(
        pairs.len(),
        6,
        "two initial and all four current-to-fresh role edges"
    );
    assert_eq!(
        pairs
            .iter()
            .filter(|(incoming, _)| incoming.is_none())
            .count(),
        2
    );
}

/// Follow only the actual parameters of unique predecessor blocks until a
/// known steady header, or the original thin function address.
fn preceding_holder(
    function: &Function,
    headers: &std::collections::BTreeMap<BlockId, [usize; 2]>,
    mut at: BlockId,
    mut holder: EntityId,
) -> Option<BlockId> {
    let mut seen = std::collections::BTreeSet::new();
    while seen.insert(at) {
        let block = function.block(at).unwrap();
        if let Some([column, _]) = headers.get(&at) {
            assert_eq!(block.parameters[*column], holder);
            return Some(at);
        }
        if block.instructions.iter().any(|id| {
            let inst = function.instruction(*id).unwrap();
            matches!(inst.operation, Operation::FunctionAddress { .. }) && inst.results == [holder]
        }) {
            return None;
        }
        let column = block
            .parameters
            .iter()
            .position(|value| *value == holder)
            .expect("carried previous holder");
        let incoming = function
            .blocks
            .iter()
            .filter_map(|pred| {
                let term = &pred.terminator.as_ref()?.kind;
                let edge = match term {
                    TerminatorKind::Branch(edge) if edge.target == at => edge,
                    TerminatorKind::Conditional {
                        when_true,
                        when_false,
                        ..
                    } => match (when_true.target == at, when_false.target == at) {
                        (true, false) => when_true,
                        (false, true) => when_false,
                        _ => return None,
                    },
                    _ => return None,
                };
                Some((pred.id, edge.arguments[column]))
            })
            .collect::<Vec<_>>();
        let [(pred, value)] = incoming.as_slice() else {
            panic!("one actual predecessor before header")
        };
        at = *pred;
        holder = *value;
    }
    panic!("owner path cycled before a known header");
}
