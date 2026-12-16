//! By-value `?` extracts a concrete class only by consuming the whole Result.
use super::*;
use crate::ssa::model::EntityId;

#[test]
fn owned_result_class_propagation_refines_with_tagged_take_and_explode() {
    const SOURCE: &str = r#"
package p
class Token(val value: Int)
fun make(ok: Boolean): Result<Token, String> {
    if (ok) { return Ok(Token(7)) }
    return Err("failed")
}
fun f(ok: Boolean): Result<Int, String> {
    val carrier = make(ok)
    val t = carrier?
    return Ok(t.value)
}
"#;
    assert_owned_result_refine(SOURCE);
}

#[test]
fn owned_result_value_class_success_refines_both_move_only_payloads() {
    const SOURCE: &str = r#"
package p
class Guard(val code: Int)
class Failure(val code: Int)
fun done(): Unit {}
value class Lease(private val guard: Guard) {
    own fun finish(): Result<Unit, Failure> { return Ok(done()) }
}
fun f(own carrier: Result<Lease, Failure>): Result<Unit, Failure> {
    val lease = carrier?
    return lease.finish()
}
"#;
    assert_owned_result_refine(SOURCE);
}

/// SPEC-0947：frontend 不为无状态 `object` 接收者临时值规划 drop；Refine 也不得把它
/// 登记为待清理临时值，否则同一函数里的 `?` 会被失败边保守门误拒为 UnsupportedNode。
#[test]
fn object_member_call_and_propagation_share_the_refine_route() {
    for body in [
        "val t = Gate.read(1)?\n    return Ok(t + 1)",
        "val x = Gate.read(1)\n    val t = x?\n    return Ok(t)",
        "val y = Gate.read(1)\n    val t = plain()?\n    return Ok(t)",
    ] {
        let source = format!(
            "package p\nobject Gate {{ fun read(v: Int): Result<Int, Int> = Ok(v) }}\nfun plain(): Result<Int, Int> = Err(2)\nfun f(): Result<Int, Int> {{\n    {body}\n}}\n"
        );
        lower_owned_result_refine(&source);
    }
}

fn assert_owned_result_refine(source: &str) {
    let function = lower_owned_result_refine(source);
    let taken: Vec<_> = function
        .instructions
        .iter()
        .filter(|i| matches!(i.operation, Operation::TaggedTake { .. }))
        .collect();
    assert_eq!(
        taken.len(),
        2,
        "both distinct active cases take the carrier"
    );
    for take in taken {
        let [EntityId::Value(payload)] = take.results.as_slice() else {
            panic!("tagged take must produce the active aggregate");
        };
        assert!(function.instructions.iter().any(|i| {
            matches!(i.operation, Operation::AggregateExplode { aggregate } if aggregate == *payload)
        }));
    }
}

/// 走普通 Unit → Refine 路由，校验 SSA 与 LLVM，返回入口函数 `f`。
fn lower_owned_result_refine(source: &str) -> crate::ssa::model::Function {
    let mut sources = SourceMap::new();
    let (result_id, std_result) = parsed(
        &mut sources,
        "result.ko",
        include_str!("../../../../lang-std/koven/core/result.ko"),
    );
    let (source_id, file) = parsed(&mut sources, "p/main.ko", source);
    let inputs = [
        SourceUnitInput::new("std", "koven/core/result.ko", result_id, &std_result),
        SourceUnitInput::new("root", "p/main.ko", source_id, &file),
    ];
    let (mut name_environment, type_environment) = standard_environments();
    name_environment
        .authorize_builtin_source(&sources, result_id)
        .unwrap();
    let (names, typed, owned) = analyze(&sources, &inputs, &name_environment, &type_environment);
    let entry = declaration(&names, "p", "f");
    let (result, routed) = observe_routing(|| {
        lower_scalar_unit_with_entry(
            &sources,
            &inputs,
            &names,
            &type_environment,
            &typed,
            &owned,
            entry,
        )
    });
    let is_entry = |name: &str| name.starts_with("koven.p.f.d");
    assert!(
        routed.iter().any(|name| is_entry(name)),
        "{routed:?} {:?}",
        result.as_ref().err()
    );
    let (program, _) = result.expect("lowering must succeed");
    crate::ssa::verify::verify_program(&program).expect("tagged ownership verifies");
    crate::llvm::render_verified_program(&program).expect("program lowers to LLVM");
    program.modules[0]
        .functions
        .iter()
        .find(|f| is_entry(&f.name))
        .expect("entry")
        .clone()
}
