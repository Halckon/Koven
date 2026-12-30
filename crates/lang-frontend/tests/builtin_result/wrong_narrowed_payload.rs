use super::*;

#[test]
fn wrong_narrowed_result_payload_is_diagnostic_not_a_projection() {
    use lang_frontend::{parser::Expression, type_checking::UnitExpressionId};
    for (text, case_name, member, field) in [
        (
            "fun rejected(probe: Result<Int, Int>): Boolean = probe is Err || probe.error != 1",
            "Ok",
            "probe.error",
            "error",
        ),
        (
            "fun rejected(probe: Result<Int, Int>): Boolean = probe is Ok && probe.error != 1",
            "Ok",
            "probe.error",
            "error",
        ),
        (
            "fun rejected(probe: Result<Int, Int>): Int { if (probe is Ok) return probe.error; return 0 }",
            "Ok",
            "probe.error",
            "error",
        ),
        (
            "fun rejected(probe: Result<Int, Int>): Int { if (probe is Err) return probe.success; return 0 }",
            "Err",
            "probe.success",
            "success",
        ),
    ] {
        for (path, prefix) in [("Main.ko", ""), ("app/Main.ko", "package app\n")] {
            let text = format!("{prefix}{text}");
            let fixture = Fixture::new(&[(path, &text)]);
            let names = fixture.resolve().validate().expect("authorized names");
            let inputs = fixture.inputs();
            let typed =
                check_compilation_unit_types(&fixture.sources, &inputs, &names, &fixture.types)
                    .expect("unit types");
            assert_eq!(codes(typed.diagnostics()), ["L0113"], "{text}");
            assert_eq!(
                fixture.sources.slice(typed.diagnostics()[0].primary_span()),
                Ok(field)
            );
            let (_, source, parsed) = &fixture.files[0];
            let unit = names
                .names()
                .index()
                .source_units()
                .iter()
                .find(|row| row.source_id() == *source)
                .unwrap()
                .id();
            let [(id, node)] = parsed
                .ast()
                .expressions()
                .iter()
                .filter(|(_, node)| fixture.sources.slice(node.span()) == Ok(member))
                .collect::<Vec<_>>()[..]
            else {
                panic!("one authored wrong member")
            };
            let Expression::Member { receiver, .. } = node.payload() else {
                panic!("actual member access")
            };
            let member_id = UnitExpressionId::new(unit, id);
            let receiver_id = UnitExpressionId::new(unit, *receiver);
            let Some(UnitTypeKind::EnumCase { root, case }) = typed
                .expression_type(receiver_id)
                .and_then(|ty| typed.types().get(ty))
            else {
                panic!("actual narrowed receiver")
            };
            let Some(UnitTypeKind::Nominal { declaration, .. }) = typed.types().get(*root) else {
                panic!("actual Result root")
            };
            assert_eq!(Some(*declaration), names.builtin_result_declaration());
            let nominal = typed
                .signatures()
                .declaration(*declaration)
                .unwrap()
                .nominal()
                .unwrap();
            assert_eq!(
                Some(*case),
                nominal
                    .enum_cases()
                    .iter()
                    .find(|row| row.name() == case_name)
                    .map(|row| row.type_symbol())
            );
            assert_eq!(
                typed
                    .expression_type(member_id)
                    .and_then(|ty| typed.types().get(ty)),
                Some(&UnitTypeKind::Error)
            );
            assert!(
                !typed
                    .aggregate_projections()
                    .iter()
                    .any(|row| row.expression() == member_id)
            );
        }
    }
}
