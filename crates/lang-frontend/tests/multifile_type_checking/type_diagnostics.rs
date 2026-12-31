//! SPEC-1335：用户诊断只引用源码写法，不泄漏内部身份，也不把缺成员变成内部错误。

use super::*;

pub(super) type Reported = (String, String, String, Vec<String>);

/// 按 `(逻辑路径, 源码)` 建立 unit，返回每条诊断的 `(code, message, primary 源码, labels)`。
pub(super) fn report(files: &[(&str, &str)]) -> Vec<Reported> {
    let mut sources = SourceMap::new();
    let parsed_files = files
        .iter()
        .map(|(path, text)| parsed(&mut sources, path, text))
        .collect::<Vec<_>>();
    let inputs = files
        .iter()
        .zip(&parsed_files)
        .map(|((path, _), (source, file))| SourceUnitInput::new("root", path, *source, file))
        .collect::<Vec<_>>();
    let (name_environment, type_environment) = standard_environments();
    let names = validated_names(&sources, &inputs, &name_environment);
    let typed = check_compilation_unit_types(&sources, &inputs, &names, &type_environment)
        .unwrap_or_else(|error| panic!("{files:?}: internal error: {error}"));
    typed
        .diagnostics()
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.code().to_string(),
                diagnostic.message().to_owned(),
                sources.slice(diagnostic.primary_span()).unwrap().to_owned(),
                diagnostic
                    .details()
                    .iter()
                    .filter_map(|detail| match detail {
                        DiagnosticDetail::Label(label) => Some(label.message().to_owned()),
                        DiagnosticDetail::Note(_) | DiagnosticDetail::Help(_) => None,
                    })
                    .collect(),
            )
        })
        .collect()
}

/// 单个 L0084 的唯一 label。
fn mismatch_label(files: &[(&str, &str)]) -> String {
    let reported = report(files);
    let [(code, _, _, labels)] = reported.as_slice() else {
        panic!("one type mismatch: {reported:?}");
    };
    assert_eq!(code, "L0084", "{reported:?}");
    let [label] = labels.as_slice() else {
        panic!("one expected/found label: {reported:?}");
    };
    label.clone()
}

#[test]
fn missing_associated_members_of_builtin_types_report_the_member_name() {
    for (statement, member) in [
        ("val m = Int.MAX_VALUE", "MAX_VALUE"),
        ("val m = Int.MAX.next(1)", "MAX"),
        ("val m = Int?.zero", "zero"),
        ("Int.zero = 1", "zero"),
        ("val m = List.EMPTY", "EMPTY"),
        ("val m = List.of(1)", "of"),
        ("val m = List.of<Int>(1)", "of"),
        ("val m = Map.of(1)", "of"),
        ("val m = Box.of(1)", "of"),
        ("val m = String.valueOf(1)", "valueOf"),
        ("val m = \"${Int.zero}\"", "zero"),
        ("while (Int.zero < 3) { Int.one }", "zero"),
        ("val m = T.of(1)", "of"),
        ("val m = T.EMPTY", "EMPTY"),
    ] {
        let text = format!("package app\nfun <T> f(value: T): Unit {{ {statement} }}");
        let reported = report(&[("app/main.ko", &text)]);
        let mut expected = vec![(
            "L0080".to_owned(),
            "unresolved qualified name".to_owned(),
            member.to_owned(),
            Vec::new(),
        )];
        if statement.starts_with("while") {
            expected.push(("L0080".into(), expected[0].1.clone(), "one".into(), vec![]));
        }
        assert_eq!(reported, expected, "{statement}");
    }
}

#[test]
fn mismatch_labels_spell_types_as_written_in_source() {
    for (declared, initializer, expected) in [
        ("X", "3", "expected X, found Int"),
        ("X?", "3", "expected X?, found Int"),
        ("Cell<X>", "3", "expected Cell<X>, found Int"),
        (
            "List<Cell<Int?>>",
            "3",
            "expected List<Cell<Int?>>, found Int",
        ),
        ("Map<String, X>", "3", "expected Map<String, X>, found Int"),
        ("T", "3", "expected T, found Int"),
        (
            "(own X, inout Int, T) -> Unit",
            "3",
            "expected (own X, inout Int, T) -> Unit, found Int",
        ),
    ] {
        let text = format!(
            "package app\nclass X(val v: Int)\nclass Cell<T>(val v: T)\n\
             fun <T> f(): Unit {{ val a: {declared} = {initializer} }}"
        );
        assert_eq!(mismatch_label(&[("app/main.ko", &text)]), expected);
    }
}

/// 枚举 case 收窄类型按 `Root.Case<...>` 拼写，否则 `expected`/`found` 会看不出差别。
#[test]
fn narrowed_enum_case_keeps_its_case_name() {
    let text = "package app\nenum class Maybe<T> { Some(item: T), None }\n\
                fun f(value: Maybe<Int>): Unit {\n\
                    when (value) { is Maybe.Some -> { val n: Int = value }; is Maybe.None -> {} }\n\
                }";
    assert_eq!(
        mismatch_label(&[("app/main.ko", text)]),
        "expected Int, found Maybe.Some<Int>"
    );
}

/// 只有同一条诊断里真的重名时才加包名，且结果与无关源码无关。
#[test]
fn same_named_types_are_qualified_by_package_only_when_ambiguous() {
    let main = (
        "app/main.ko",
        "package app\nclass X(val v: Int)\nfun f(): Unit { val a: X = lib.X(1) }",
    );
    let library = ("lib/x.ko", "package lib\nclass X(val v: Int)");
    let unrelated = ("aaa/pad.ko", "package aaa\nclass X()\nclass Pad()");
    let expected = "expected app.X, found lib.X";
    assert_eq!(mismatch_label(&[main, library]), expected);
    assert_eq!(mismatch_label(&[unrelated, library, main]), expected);

    let nested = (
        "app/main.ko",
        "package app\nclass X(val v: Int)\n\
         fun f(own x: List<lib.X>): Unit { val a: List<X> = x }",
    );
    assert_eq!(
        mismatch_label(&[nested, library]),
        "expected List<app.X>, found List<lib.X>"
    );

    let unambiguous = (
        "app/main.ko",
        "package app\nclass X(val v: Int)\nfun f(): Unit { val a: Int = lib.X(1) }",
    );
    assert_eq!(
        mismatch_label(&[unambiguous, library]),
        "expected Int, found X"
    );

    // 用户类型可以遮蔽内建类型名；默认包没有可加的包名，由内建一侧说明自己。
    for (path, header, expected) in [
        (
            "app/main.ko",
            "package app\n",
            "expected app.String, found built-in String",
        ),
        ("main.ko", "", "expected String, found built-in String"),
    ] {
        let text =
            format!("{header}class String(val v: Int)\nfun f(): Unit {{ val a: String = \"x\" }}");
        assert_eq!(mismatch_label(&[(path, &text)]), expected);
    }
}

/// SPEC-1338：同包同名的 `private` 类型只能靠所在文件区分，否则 `expected`/`found` 完全相同。
#[test]
fn same_package_private_types_are_told_apart_by_file() {
    let library = (
        "app/b.ko",
        "package app\nprivate class X(val v: Int)\ninternal fun other(): X = X(1)\n\
         internal fun others(): List<X> = listOf(X(1))",
    );
    for (statement, expected) in [
        (
            "val a: X = other()",
            "expected app.X (app/a.ko), found app.X (app/b.ko)",
        ),
        (
            "val a: List<X> = others()",
            "expected List<app.X (app/a.ko)>, found List<app.X (app/b.ko)>",
        ),
        ("val a: Int = other()", "expected Int, found X"),
    ] {
        let main =
            format!("package app\nprivate class X(val v: Int)\nfun f(): Unit {{ {statement} }}");
        let main = ("app/a.ko", main.as_str());
        assert_eq!(mismatch_label(&[main, library]), expected);
        assert_eq!(mismatch_label(&[library, main]), expected);
    }

    // 默认包没有包名可加，路径仍须区分。
    let label = mismatch_label(&[
        (
            "a.ko",
            "private class X(val v: Int)\nfun f(): Unit { val a: X = other() }",
        ),
        (
            "b.ko",
            "private class X(val v: Int)\ninternal fun other(): X = X(1)",
        ),
    ]);
    assert_eq!(label, "expected X (a.ko), found X (b.ko)");
}

#[test]
fn operand_and_branch_labels_use_source_types() {
    let text = "package app\nclass X(val v: Int)\n\
                fun f(x: X): Unit { val a = x + lib.X(1) }\n\
                fun g(flag: Boolean): Unit { val b = if (flag) X(1) else lib.X(1) }";
    let labels = report(&[
        ("app/main.ko", text),
        ("lib/x.ko", "package lib\nclass X(val v: Int)"),
    ])
    .into_iter()
    .flat_map(|(_, _, _, labels)| labels)
    .collect::<Vec<_>>();
    assert_eq!(
        labels,
        [
            "left operand has type app.X",
            "right operand has type lib.X",
            "first branch has type app.X",
        ]
    );
}

#[test]
fn inline_layout_cycle_labels_name_the_value_classes() {
    for (second, edge) in [("B", "A -> B"), ("A", "x.A -> y.A")] {
        let first = format!("package x\nvalue class A(val b: y.{second})");
        let other = format!("package y\nvalue class {second}(val a: x.A)");
        let reported = report(&[("x/a.ko", &first), ("y/b.ko", &other)]);
        let [(code, _, _, labels)] = reported.as_slice() else {
            panic!("one layout cycle: {reported:?}");
        };
        assert_eq!(code, "L0116");
        assert_eq!(labels, &[format!("inline edge {edge}")]);
    }
}

/// 类型表按结构共享；完整展开会随嵌套指数增长，label 必须有上限。
#[test]
fn deeply_shared_generic_types_have_bounded_labels() {
    let mut text = String::from(
        "package app\nclass P<A, B>(val a: A, val b: B)\n\
         fun <T> twice(value: T): P<T, T>? = null\nfun f(): Unit {\n val v0 = twice(1)\n",
    );
    for level in 1..40 {
        text += &format!(" val v{level} = twice(v{})\n", level - 1);
    }
    text += " val bad: Int = v39\n}";
    let label = mismatch_label(&[("app/main.ko", &text)]);
    assert!(label.starts_with("expected Int, found P<P<"), "{label}");
    assert!(label.contains("...") && label.len() < 1024, "{label}");
}

/// SPEC-1335 G8c：同包不同文件的同名 `private interface` 在 L0093 诊断中须附逻辑路径区分。
#[test]
fn same_package_private_interface_bound_l0093_distinguishes_files() {
    let a = (
        "app/a.ko",
        "package app\n\
         private interface Tag\n\
         class Box<T : Tag>(val x: T)\n\
         fun <T : Tag> useTag(x: T): Unit {}",
    );
    let b = (
        "app/b.ko",
        "package app\n\
         private interface Tag\n\
         class B : Tag\n\
         fun f(b: B): Unit {\n\
             useTag(b)\n\
             val c: Box<B> = Box(b)\n\
         }\n\
         fun g(x: Box<B>): Unit {}",
    );
    let forward = report(&[a, b]);
    let reversed = report(&[b, a]);
    assert_eq!(forward, reversed);
    let l0093_messages: Vec<_> = forward
        .iter()
        .filter(|(code, ..)| code == "L0093")
        .map(|(_, message, ..)| message.as_str())
        .collect();
    assert!(
        l0093_messages.len() >= 3,
        "expected call/type-ref/signature L0093 diagnostics: {forward:?}"
    );
    for msg in &l0093_messages {
        assert!(
            msg.contains("app.Tag (app/a.ko)"),
            "expected L0093 to disambiguate private interface file, got: {msg}"
        );
    }

    // 默认包没有包名可加，路径仍须区分。
    let default_pkg = report(&[
        (
            "a.ko",
            "private interface Tag\nfun <T : Tag> useTag(x: T): Unit {}",
        ),
        (
            "b.ko",
            "private interface Tag\nclass B : Tag\nfun f(b: B): Unit { useTag(b) }",
        ),
    ]);
    let [(code, msg, ..)] = default_pkg.as_slice() else {
        panic!("expected one L0093: {default_pkg:?}");
    };
    assert_eq!(code, "L0093");
    assert_eq!(
        msg,
        "type argument B does not satisfy interface bound Tag (a.ko)"
    );

    // 无同名冲突时（即便无关文件存在同名 private interface），诊断保持简洁不附路径。
    let unambiguous = report(&[
        a,
        (
            "app/b.ko",
            "package app\nclass B\nfun f(b: B): Unit { useTag(b) }",
        ),
        ("app/c.ko", "package app\nprivate interface Tag"),
    ]);
    let [(code, msg, ..)] = unambiguous.as_slice() else {
        panic!("expected one L0093: {unambiguous:?}");
    };
    assert_eq!(code, "L0093");
    assert_eq!(msg, "type argument B does not satisfy interface bound Tag");
}
