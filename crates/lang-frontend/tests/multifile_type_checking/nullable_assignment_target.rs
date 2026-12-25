use super::*;

/// 右侧重新赋值会终止目标根的非空证明，写入不能沿用它；右侧提前离开时不影响正常路径。
#[test]
fn assigning_the_target_root_in_the_value_ends_its_non_null_proof() {
    for (body, rejected) in [
        ("p.n = (if (p.n == 0) { p = null; 3 } else { 4 })", true),
        ("p.n += (if (p.n == 0) { p = null; 3 } else { 4 })", true),
        ("p.n = clear(&p)", true),
        ("xs[0] = (if (k) { xs = null; 3 } else { 4 })", true),
        ("m[\"a\"] = (if (k) { m = null; 3 } else { 4 })", true),
        ("p.n = (if (k) { p = null; return } else { 4 })", false),
        ("p.n = (if (k) { xs = null; 3 } else { 4 })", false),
        ("p.n += p.n; xs[0] = p.n; m[\"a\"] = xs[0]", false),
    ] {
        let source = format!(
            "class P(var n: Int)\n\
             fun clear(inout p: P?): Int {{ p = null; return 3 }}\n\
             fun f(k: Boolean, own a: P?, own b: MutableList<Int>?, own c: MutableMap<String, Int>?): Unit {{\n\
                 var p = a\n var xs = b\n var m = c\n\
                 if (p == null) {{ return }}\n\
                 if (xs == null) {{ return }}\n\
                 if (m == null) {{ return }}\n\
                 {body}\n\
             }}"
        );
        let mut sources = SourceMap::new();
        let (id, file) = parsed(&mut sources, "target-root.ko", &source);
        let inputs = [SourceUnitInput::new("root", "target-root.ko", id, &file)];
        let (name_environment, type_environment) = standard_environments();
        let names = validated_names(&sources, &inputs, &name_environment);
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
            .expect("assignment diagnostics remain in the typed product");
        let codes = typed
            .body_diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>();
        let expected: &[&str] = if rejected { &["L0165"] } else { &[] };
        assert_eq!(codes, expected, "{body}");
    }
}
