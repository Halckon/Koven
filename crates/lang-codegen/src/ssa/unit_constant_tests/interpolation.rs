//! Constant-owner materialization through the ordinary interpolation route.
use super::*;

#[test]
fn constant_native_lowering_interpolation_uses_string_conversions_and_exits() {
    for literal in [
        r#""${p.TEXT}""#,
        r#""${"${p.TEXT}"}""#,
        r#""${if (flag) { return p.TEXT } else { p.TEXT }}""#,
    ] {
        let consumer = format!("fun entry(own flag: Boolean): String = {literal}");
        let program = lower_short_circuit_fixture(&consumer);
        assert!(
            program.modules[0].functions.iter().any(|function| {
                function.instructions.iter().any(|instruction| {
                    matches!(instruction.operation, Operation::StringAppend { .. })
                })
            }),
            "{literal}"
        );
        crate::llvm::render_verified_program(&program).unwrap();
    }
    let program = lower_short_circuit_fixture(r#"fun entry(): String = "${error(p.TEXT)}""#);
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn constant_native_lowering_interpolation_converts_cross_file_boolean() {
    let program = lower_short_circuit_fixture(r#"fun entry(): String = "${p.TRUE}|${p.FALSE}""#);
    for spelling in [b"true".as_slice(), b"false"] {
        assert!(program.modules[0].functions.iter().any(|function| {
            function.instructions.iter().any(|instruction| {
                matches!(&instruction.operation, Operation::StringLiteral { bytes, .. } if bytes == spelling)
            })
        }));
    }
    crate::llvm::render_verified_program(&program).unwrap();
}

#[test]
fn constant_native_lowering_interpolation_converts_float() {
    // SPEC-0877 起浮点插值经 StringFromScalar 降级，原拒绝见证改为接受对照。
    let consumer = r#"fun entry(own flag: Boolean): String = "prefix ${1.0} suffix""#;
    for _ in 0..2 {
        let program = try_lower_constant_fixture(consumer)
            .expect("Float interpolation lowers in the constant fixture");
        crate::llvm::render_verified_program(&program).unwrap();
    }
}
