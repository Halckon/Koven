use super::{EntityId, Operation, TerminatorKind, from_same_producer, route};

#[test]
fn copyable_map_elvis_branches_on_the_original_query_and_calls_fallback_only_on_miss() {
    assert_map_elvis_edges(
        r#"
fun fallback(): Int = 7
fun f(items: Map<Int, Int>, key: Int): Int = items[key] ?: fallback()
"#,
    );
    assert_map_elvis_edges(
        r#"
fun fallback(): IntRange = 1..<3
fun f(items: Map<Int, IntRange>, key: Int): IntRange = items.get(key) ?: fallback()
"#,
    );
    assert_map_elvis_edges(
        r#"
value class Point(val x: Int, val marked: Boolean)
fun fallback(): Point = Point(-1, true)
fun f(items: Map<Int, Point>, key: Int): Point = items[key] ?: fallback()
"#,
    );
    assert_map_elvis_edges(
        r#"
enum class Code { Empty, Number(value: Int) }
fun fallback(): Code = Code.Number(7)
fun f(items: Map<Int, Code>, key: Int): Code = items.get(key) ?: fallback()
"#,
    );
}

fn assert_map_elvis_edges(source: &str) {
    let (program, refined) = route(source);
    assert!(refined, "direct query uses the Refine route");
    let program = program.expect("the Copyable Map result can flow into Elvis");
    let function = program.modules[0]
        .functions
        .iter()
        .find(|function| function.name.starts_with("koven.p.f.d"))
        .expect("the caller");
    let mut reads = function
        .instructions
        .iter()
        .filter(|instruction| matches!(instruction.operation, Operation::MapGet { .. }));
    let read = reads.next().expect("one Map query");
    let [EntityId::Value(result)] = read.results.as_slice() else {
        panic!("the Map query returns one nullable result");
    };
    assert!(reads.next().is_none(), "the Map query runs once");
    let TerminatorKind::NullableBranch {
        owner,
        when_null,
        when_non_null,
        ..
    } = &function.blocks[read.block.index()]
        .terminator
        .as_ref()
        .expect("the query block terminates in the Elvis branch")
        .kind
    else {
        panic!("the Elvis branch tests presence");
    };
    assert_eq!(owner, result);
    let mut calls = function
        .instructions
        .iter()
        .filter(|instruction| matches!(instruction.operation, Operation::DirectCall { .. }));
    assert_eq!(calls.next().expect("fallback call").block, when_null.target);
    assert!(calls.next().is_none());
    let (block, owner) = function
        .instructions
        .iter()
        .find_map(|instruction| match instruction.operation {
            Operation::NullableTake { owner, .. } => Some((instruction.block, owner)),
            _ => None,
        })
        .expect("the present edge extracts the payload");
    assert_eq!(block, when_non_null.target);
    assert!(from_same_producer(
        function,
        EntityId::Value(owner),
        EntityId::Value(*result),
    ));
    crate::llvm::render_verified_program(&program).expect("the Map Elvis LLVM verifies");
}
