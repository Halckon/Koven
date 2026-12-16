//! SPEC-0945：owned 局部 `Result` 的活动 `String?` 载荷判空走普通 Unit → Refine 路由。
use super::*;

/// 判空必须借用活动 case 的载荷字段（`TaggedPayloadPlace` → 借用）再读 presence，
/// 不得移出载荷，也不得退回 Compatibility 路由。
#[test]
fn owned_result_nullable_string_payload_presence_borrows_the_active_case_field() {
    for (carrier, case, field, test) in [
        ("Result<String?, String>", "Ok", "success", "== null"),
        ("Result<String?, String>", "Ok", "success", "!= null"),
        ("Result<Int, String?>", "Err", "error", "== null"),
    ] {
        let source = format!(
            "package p\nfun make(): {carrier} = {case}(null)\nfun f(): Unit {{ val r = make(); when (r) {{ is {case} -> {{ if (r.{field} {test}) {{ println(\"a\") }} else {{ println(\"b\") }} }}; else -> println(\"c\") }} }}\n"
        );
        let mut sources = SourceMap::new();
        let (result_id, std_result) = parsed(
            &mut sources,
            "result.ko",
            include_str!("../../../../lang-std/koven/core/result.ko"),
        );
        let (source_id, file) = parsed(&mut sources, "p/main.ko", &source);
        let inputs = [
            SourceUnitInput::new("std", "koven/core/result.ko", result_id, &std_result),
            SourceUnitInput::new("root", "p/main.ko", source_id, &file),
        ];
        let (mut name_environment, type_environment) = standard_environments();
        name_environment
            .authorize_builtin_source(&sources, result_id)
            .unwrap();
        let (names, typed, owned) =
            analyze(&sources, &inputs, &name_environment, &type_environment);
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
            "ordinary Unit must route through Refine: {source}"
        );
        let (program, _) = result.expect("nullable String payload presence lowers");
        crate::ssa::verify::verify_program(&program).expect("complete SSA verification");
        let function = program.modules[0]
            .functions
            .iter()
            .find(|function| is_entry(&function.name))
            .expect("entry");
        let operations = function
            .instructions
            .iter()
            .map(|instruction| &instruction.operation)
            .collect::<Vec<_>>();
        let place = operations
            .iter()
            .position(|operation| matches!(operation, Operation::TaggedPayloadPlace { .. }))
            .expect("borrow the active case payload place");
        let presence = operations
            .iter()
            .position(|operation| matches!(operation, Operation::NullableLoanIsNull { .. }))
            .expect("read presence through the payload loan");
        assert!(place < presence, "{source}");
        assert!(
            !operations
                .iter()
                .any(|operation| matches!(operation, Operation::NullableTake { .. })),
            "presence test must not move the payload: {source}"
        );
    }
}
