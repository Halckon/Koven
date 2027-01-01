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
    for (source, has_fallback_call) in [
        (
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
            true,
        ),
        (
            r#"
fun mk(flag: Boolean): Array<Int?> {
    if (flag) { return arrayOf(12, null) }
    return arrayOf(null, 34)
}
fun f(flag: Boolean): Int = mk(flag)[0] ?: 9
"#,
            false,
        ),
        (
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
            false,
        ),
    ] {
        let (program, refined) = route(source);
        assert!(refined, "expected Refine route for:\n{source}");
        let program = program.expect("temporary container element Elvis lowers to SSA");
        let module = &program.modules[0];
        let function = module
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.f.d"))
            .expect("caller f");
        let mk = module
            .functions
            .iter()
            .find(|function| function.name.starts_with("koven.p.mk.d"))
            .expect("mk helper");
        let mk_calls: Vec<_> = function
            .instructions
            .iter()
            .filter(
                |i| matches!(i.operation, Operation::DirectCall { callee, .. } if callee == mk.id),
            )
            .collect();
        let [mk_call] = mk_calls.as_slice() else {
            panic!("expected exactly one mk call in:\n{source}");
        };
        let [container] = mk_call.results.as_slice() else {
            panic!("mk returns one container value");
        };
        let container_drops: Vec<_> = function
            .instructions
            .iter()
            .filter(|i| {
                matches!(
                    i.operation,
                    Operation::Drop { owner }
                        if from_same_producer(function, EntityId::Value(owner), *container)
                )
            })
            .collect();
        assert!(
            !container_drops.is_empty(),
            "temporary container must be dropped in:\n{source}"
        );
        let element_places: Vec<_> = function
            .instructions
            .iter()
            .filter_map(|i| match i.operation {
                Operation::ContainerElementPlace { owner, .. } => Some((i, owner)),
                _ => None,
            })
            .collect();
        let [(_, place_owner)] = element_places.as_slice() else {
            panic!("expected exactly one ContainerElementPlace in:\n{source}");
        };
        assert!(
            from_same_producer(function, *place_owner, *container),
            "element place must borrow the temporary container in:\n{source}"
        );
        // Every terminating CFG path starting from mk's block must drop the container
        // exactly once, and every BorrowEnd on a loan derived from the container must
        // execute before that drop.
        let mut paths = Vec::new();
        let mut stack = vec![(mk_call.block, Vec::new(), Vec::new())];
        while let Some((block, mut drops, mut loan_ends)) = stack.pop() {
            let block_data = &function.blocks[block.index()];
            for &inst_id in &block_data.instructions {
                let inst = &function.instructions[inst_id.index()];
                match inst.operation {
                    Operation::Drop { owner }
                        if from_same_producer(function, EntityId::Value(owner), *container) =>
                    {
                        drops.push(inst_id);
                    }
                    Operation::BorrowEnd { loan } => {
                        if let crate::ssa::model::Definition::InstructionResult {
                            instruction, ..
                        } = function.entity(EntityId::Loan(loan)).unwrap().definition
                            && let Operation::BorrowBegin { place, .. } =
                                function.instructions[instruction.index()].operation
                            && let crate::ssa::model::Definition::InstructionResult {
                                instruction: place_inst,
                                ..
                            } = function.entity(EntityId::Place(place)).unwrap().definition
                            && let Operation::ContainerElementPlace { owner, .. } =
                                function.instructions[place_inst.index()].operation
                            && from_same_producer(function, owner, *container)
                        {
                            loan_ends.push((drops.len(), inst_id));
                        }
                    }
                    _ => {}
                }
            }
            match &block_data.terminator.as_ref().unwrap().kind {
                TerminatorKind::Return { .. } => paths.push((drops, loan_ends)),
                other => {
                    for target in other.targets() {
                        stack.push((target, drops.clone(), loan_ends.clone()));
                    }
                }
            }
        }
        assert!(
            paths.len() >= 2,
            "expected at least two exit paths (present and absent) in:\n{source}"
        );
        for (drops, loan_ends) in paths {
            assert_eq!(
                drops.len(),
                1,
                "each exit path must drop temporary container exactly once in:\n{source}"
            );
            for (drops_before_end, _) in loan_ends {
                assert_eq!(
                    drops_before_end, 0,
                    "container BorrowEnd must precede Drop in:\n{source}"
                );
            }
        }
        if has_fallback_call {
            let fallback = module
                .functions
                .iter()
                .find(|function| function.name.starts_with("koven.p.fallback.d"))
                .expect("fallback helper");
            let fallback_calls: Vec<_> = function
                .instructions
                .iter()
                .filter(|i| {
                    matches!(i.operation, Operation::DirectCall { callee, .. } if callee == fallback.id)
                })
                .collect();
            assert_eq!(fallback_calls.len(), 1, "fallback called once on miss edge");
        }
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
