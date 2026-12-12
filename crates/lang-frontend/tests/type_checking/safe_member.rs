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
