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

#[test]
fn copyable_non_scalar_local_and_param_elvis_and_signed_float_fallback() {
    for source in [
        r#"
value class Point(val x: Int, val y: Int)
fun fallback(): Point = Point(1, 2)
fun f(p: Point?): Point = p ?: fallback()
"#,
        r#"
enum class Code { Empty, Value(v: Int) }
fun fallback(): Code = Code.Value(9)
fun f(c: Code?): Code {
    val local: Code? = c
    return local ?: fallback()
}
"#,
        r#"
fun f(x: Double?): Double = x ?: -1.5
"#,
        r#"
fun f(x: Float?): Float {
    val local: Float? = x
    return local ?: -0.5f
}
"#,
    ] {
        let (program, refined) = route(source);
        assert!(
            refined,
            "expected Refine route for:
{source}"
        );
        if let Err(err) = program {
            panic!("expected SSA lowering for:\n{source}: {err:?}");
        }
    }
}

#[test]
fn nested_map_safe_member_safe_call_and_field_elvis_route_through_refine() {
    for source in [
        r#"
fun f(a: Map<Int, Int>, b: Map<Int, Int>, k: Int): Int = a[k] ?: b[k] ?: -1
"#,
        r#"
class Boxed(val score: Int) {
    fun bonus(delta: Int): Int = this.score + delta
}
fun f(a: Boxed?, b: Boxed?): Int = a?.score ?: b?.score ?: -2
"#,
        r#"
class Boxed(val score: Int) {
    fun bonus(delta: Int): Int = this.score + delta
}
fun f(a: Boxed?, b: Boxed?): Int = a?.bonus(1) ?: b?.bonus(2) ?: -3
"#,
        r#"
value class Holder(val opt: Int?)
fun f(a: Holder, b: Holder): Int = a.opt ?: b.opt ?: -4
"#,
    ] {
        let (program, refined) = route(source);
        assert!(
            refined,
            "expected Refine route for:
{source}"
        );
        if let Err(err) = program {
            panic!(
                "expected SSA lowering for:
{source}: {err:?}"
            );
        }
    }
}

#[test]
fn temporary_container_element_elvis_routes_through_refine_and_drops_on_both_edges() {
    for source in [
        r#"
fun mk(flag: Boolean): List<Int?> {
    if (flag) { return listOf(10, 42, null) }
    return listOf(10, null, 30)
}
fun fallback(): Int = 99
fun f(flag: Boolean): Int {
    val v = mk(flag)[1] ?: fallback()
    return v
}
"#,
        r#"
fun mk(flag: Boolean): Array<Int?> {
    if (flag) { return arrayOf(12, null) }
    return arrayOf(null, 34)
}
fun f(flag: Boolean): Int = mk(flag)[0] ?: 9
"#,
        r#"
fun mk(flag: Boolean): List<Int?> {
    if (flag) { return listOf(10, 17, null) }
    return listOf(10, null, 30)
}
fun f(flag: Boolean): Int {
    val v = mk(flag)[1] ?: return -1
    return v
}
"#,
    ] {
        let (program, refined) = route(source);
        assert!(refined, "expected Refine route for:\n{source}");
        let program = program.expect("temporary container element Elvis lowers to SSA");
        crate::llvm::render_verified_program(&program)
            .expect("temporary container element Elvis LLVM verifies");
    }
}

#[test]
fn copyable_elvis_allows_diverging_elvis_field_read_rhs() {
    for source in [
        r#"
class R(val id: Int)
fun f(n: Int?, own a: R?): Int = n ?: (a ?: return -1).id
"#,
        r#"
value class V(val id: Int)
fun f(n: Int?, a: V?): Int = n ?: (a ?: return -1).id
"#,
        r#"
class R(val id: Int)
fun f(n: Int?, own a: R?): Int {
    val x = n ?: (a ?: return -1).id
    return x + 1
}
"#,
    ] {
        let (program, refined) = route(source);
        assert!(refined, "expected Refine route for:\n{source}");
        let program = program.expect("copyable Elvis with diverging RHS Elvis lowers to SSA");
        crate::llvm::render_verified_program(&program)
            .expect("copyable Elvis with diverging RHS Elvis LLVM verifies");
    }
}

#[test]
fn nested_map_get_safe_member_elvis_routes_through_refine() {
    for source in [
        r#"
value class Entry(val n: Int?)
fun f(m: Map<String, Entry>, k1: String, k2: String): Int =
    m.get(k1)?.n ?: m.get(k2)?.n ?: -1
"#,
        r#"
value class Entry(val n: Int)
fun f(m: Map<Int, Entry>, k1: Int, k2: Int): Int =
    m[k1]?.n ?: m[k2]?.n ?: -1
"#,
    ] {
        let (program, refined) = route(source);
        assert!(refined, "expected Refine route for:\n{source}");
        let program = program.expect("nested Map.get safe member Elvis lowers to SSA");
        crate::llvm::render_verified_program(&program)
            .expect("nested Map.get safe member Elvis LLVM verifies");
    }
}
