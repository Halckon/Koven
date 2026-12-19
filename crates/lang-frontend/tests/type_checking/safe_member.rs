//! SPEC-0931：安全调用 `r?.field`（Guide 09 安全调用）的定型。
use lang_frontend::type_checking::{BuiltinType, UnitTypeKind};

use super::{codes, unit_entries::checked_entries};

/// Copyable 字段得到可空结果并记录事实；字段本身可空时结果不叠加为 `T??`。
/// receiver 只按一次求值记录，不退化为最终准入的 L0165。
#[test]
fn safe_member_reads_copyable_fields_as_nullable_in_both_unit_entries() {
    let text = "class User(val name: String, val age: Int, val nick: Int?)
                fun age(user: User?): Int? = user?.age
                fun nick(user: User?): Int? = user?.nick";
    let (_, _, entries) = checked_entries(text);
    for (_, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let facts = typed.safe_members();
        assert_eq!(facts.len(), 2);
        for fact in facts {
            let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(fact.result_type()) else {
                panic!("safe member result must be nullable");
            };
            assert_eq!(
                typed.types().get(*inner),
                Some(&UnitTypeKind::Builtin(BuiltinType::Int))
            );
            assert!(matches!(
                typed.types().get(fact.receiver_type()),
                Some(UnitTypeKind::Nullable(_))
            ));
        }
    }
}

/// MoveOnly 字段需要条件借用结果，v1 未启用：报 L0175，不记录事实，也不再报 L0165。
#[test]
fn safe_member_of_a_move_only_field_reports_l0175_in_both_unit_entries() {
    let text = "class User(val name: String, val age: Int)
                fun name(user: User?): Int {
                    val n = user?.name
                    return 0
                }";
    let (_, _, entries) = checked_entries(text);
    for (_, typed) in entries {
        assert_eq!(codes(typed.diagnostics()), ["L0175"]);
        assert!(typed.safe_members().is_empty());
    }
}

/// 用户决定（2026-12-12）按 Kotlin 准入不可空 receiver：`u?.age` 与 `u.age` 读取同一字段，
/// 结果仍为可空；事实以 receiver 类型即 inner 类型标出不可空形态，不再报 L0165。
#[test]
fn safe_member_accepts_a_non_null_receiver_in_both_unit_entries() {
    let text = "class User(val name: String, val age: Int)
                fun age(user: User): Int? = user?.age";
    let (_, _, entries) = checked_entries(text);
    for (_, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
        let [fact] = typed.safe_members() else {
            panic!("expected one safe member fact");
        };
        assert_eq!(fact.receiver_type(), fact.inner_type());
        let Some(UnitTypeKind::Nullable(inner)) = typed.types().get(fact.result_type()) else {
            panic!("safe member result must be nullable");
        };
        assert_eq!(
            typed.types().get(*inner),
            Some(&UnitTypeKind::Builtin(BuiltinType::Int))
        );
    }
}

/// 安全方法调用：`r?.method(args)` 接受 Copyable / MoveOnly / 已有可空 / Unit 返回值与不可空 receiver，
/// 已有可空返回值不叠加 `T??`，且链式 `a?.next()?.age` 定型为 `Int?`。
#[test]
fn safe_method_calls_and_chaining_typecheck_in_both_unit_entries() {
    let text = r#"
class Node(val age: Int) {
    fun score(bonus: Int): Int = this.age + bonus
    fun label(): String = "node"
    fun maybeAge(): Int? = this.age
    fun ping(): Unit {}
    fun next(): Node? = null
}
fun useAll(n: Node?, solid: Node): Int? {
    val a: Int? = n?.score(1)
    val b: String? = n?.label()
    val c: Int? = n?.maybeAge()
    val d: Unit? = n?.ping()
    val e: Int? = solid?.score(2)
    return n?.next()?.age
}
"#;
    let (_, _, entries) = checked_entries(text);
    for (_, typed) in entries {
        assert!(typed.diagnostics().is_empty(), "{:?}", typed.diagnostics());
    }
}

/// 安全方法调用拒绝 `inout` / `own` receiver（L0122）与 borrow-return 方法（L0164）。
#[test]
fn safe_method_calls_reject_inout_own_and_borrow_return_in_both_unit_entries() {
    let inout_src = r#"
class Box(var n: Int) {
    inout fun bump(): Unit { this.n = this.n + 1 }
}
fun f(b: Box?): Unit { b?.bump() }
"#;
    for (_, typed) in checked_entries(inout_src).2 {
        assert_eq!(codes(typed.diagnostics()), ["L0122"]);
    }

    let own_src = r#"
class Box(val n: Int) {
    own fun unwrap(): Int = this.n
}
fun f(b: Box?): Int? = b?.unwrap()
"#;
    for (_, typed) in checked_entries(own_src).2 {
        assert_eq!(codes(typed.diagnostics()), ["L0122"]);
    }

    let borrow_ret_src = r#"
class Box(val s: String) {
    fun view(): borrow String from this = this.s
}
fun f(b: Box?): Unit { b?.view() }
"#;
    for (_, typed) in checked_entries(borrow_ret_src).2 {
        assert_eq!(codes(typed.diagnostics()), ["L0164"]);
    }
}
