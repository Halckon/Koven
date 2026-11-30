//! Actual steady replacement edges supersede the legacy owner/snapshot replay.
use super::*;
use crate::ssa::model::{ClosureCaptureOperand, Edge, EntityId, Operation, Origin, TerminatorKind};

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
        assert_actual_replacements(SOURCE, function);
    });
}

fn assert_actual_replacements(source: &str, function: &Function) {
    let entry = function.block(function.entry_block().unwrap()).unwrap();
    let [
        xs @ EntityId::Value(_),
        ys @ EntityId::Value(_),
        EntityId::Loan(_),
    ] = entry.parameters.as_slice()
    else {
        panic!("exact source ABI: xs, ys, flags")
    };
    let source_roots = [*xs, *ys];
    let origin = |value| entry_root_mask(function, source_roots, value);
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
    let mut header_roles = std::collections::BTreeMap::new();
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
        let Origin::Source(span) = formation.origin else {
            panic!("real source lambda")
        };
        let side = match &source[span.start()..span.end()] {
            "{ read(xs) }" => 0,
            "{ read(ys) }" => 1,
            other => panic!("unexpected source formation {other}"),
        };
        let backing = EntityId::Value(owner);
        assert_eq!(
            origin(backing),
            1 << side,
            "wrong original backing for source arm {side}"
        );
        if let Some(prior) = header_roles.insert(edge.target, side) {
            assert_eq!(prior, side, "same header must have exactly one source role");
        }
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
        let mut root_origins = roots.iter().map(|root| origin(**root)).collect::<Vec<_>>();
        root_origins.sort_unstable();
        assert_eq!(root_origins, [1, 2], "both distinct original roots");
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
    assert_eq!(header_roles.len(), 2);
    for (header, side) in header_roles {
        let header = function.block(header).unwrap();
        let TerminatorKind::Conditional { when_false, .. } =
            &header.terminator.as_ref().unwrap().kind
        else {
            panic!("role-specific exhaustion")
        };
        let tail = function.block(when_false.target).unwrap();
        let drops = tail
            .instructions
            .iter()
            .filter_map(|id| match function.instruction(*id).unwrap().operation {
                Operation::Drop { owner } => Some(EntityId::Value(owner)),
                _ => None,
            })
            .collect::<Vec<_>>();
        let [early, _, late] = drops.as_slice() else {
            panic!("unselected, holder, selected")
        };
        assert_eq!(
            origin(*early),
            1 << (1 - side),
            "only unselected source retires early"
        );
        assert_eq!(
            origin(*late),
            1 << side,
            "final Drop must retire actual selected source"
        );
    }
}

/// Find the original owner through *every* actual argument at each matching
/// block parameter ordinal. Loops revisit SSA values, so visit each value once.
fn entry_root_mask(function: &Function, roots: [EntityId; 2], start: EntityId) -> u8 {
    let mut pending = vec![start];
    let mut seen = std::collections::BTreeSet::new();
    let mut mask = 0;
    while let Some(value) = pending.pop() {
        if !seen.insert(value) {
            continue;
        }
        if let Some(role) = roots.iter().position(|root| *root == value) {
            mask |= 1 << role;
            continue;
        }
        let (block, column) = function
            .blocks
            .iter()
            .find_map(|block| {
                block
                    .parameters
                    .iter()
                    .position(|p| *p == value)
                    .map(|column| (block.id, column))
            })
            .expect("transported backing must remain an original entry owner");
        let before = pending.len();
        pending.extend(incoming_edges(function, block).map(|(_, edge)| edge.arguments[column]));
        assert!(
            pending.len() > before,
            "backing path has no real predecessor"
        );
    }
    mask
}

fn incoming_edges(function: &Function, target: BlockId) -> impl Iterator<Item = (BlockId, &Edge)> {
    function.blocks.iter().flat_map(move |block| {
        let edges = match block.terminator.as_ref().map(|term| &term.kind) {
            Some(TerminatorKind::Branch(edge)) => [Some(edge), None],
            Some(TerminatorKind::Conditional {
                when_true,
                when_false,
                ..
            }) => [Some(when_true), Some(when_false)],
            _ => [None, None],
        };
        edges
            .into_iter()
            .flatten()
            .filter(move |edge| edge.target == target)
            .map(move |edge| (block.id, edge))
    })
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
        let incoming = incoming_edges(function, at)
            .map(|(pred, edge)| (pred, edge.arguments[column]))
            .collect::<Vec<_>>();
        let [(pred, value)] = incoming.as_slice() else {
            panic!("one actual predecessor before header")
        };
        at = *pred;
        holder = *value;
    }
    panic!("owner path cycled before a known header");
}
