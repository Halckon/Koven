//! SPEC-1332（Guide 05 扩展查找）：按成员名收集可见扩展，再按 receiver 类型筛选。
//!
//! 同名 local、参数、顶层声明与 receiver 不匹配的其他 package 扩展都不能挡住匹配的扩展；
//! 可见性、普通名称查询与成员优先保持不变。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::SourceMap,
    type_checking::{UnitCallTarget, check_compilation_unit_types, standard_environments},
};

/// 用户源的诊断码，以及按源码顺序选中的扩展 `package.name`。
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    codes: Vec<String>,
    extensions: Vec<String>,
}

fn selected(extensions: &[&str]) -> Outcome {
    Outcome {
        codes: Vec::new(),
        extensions: extensions.iter().map(|name| (*name).to_owned()).collect(),
    }
}

/// `packages` 中每项 `(package, 声明)` 是一个可信标准源；`application` 位于 package `app`。
fn check(packages: &[(&str, &str)], application: &str) -> Outcome {
    let mut sources = SourceMap::new();
    let (environment, mut types) = standard_environments();
    let mut units = Vec::new();
    for (package, text) in packages {
        let path = format!("{package}/Loaded.ko");
        let id = sources
            .add_source(&path, format!("package {package}\n{text}"))
            .unwrap();
        types.authorize_text_source(&sources, id).unwrap();
        units.push(("std", path, id));
    }
    let app = sources
        .add_source("app.ko", format!("package app\n{application}"))
        .unwrap();
    units.push(("app", "app/Main.ko".to_owned(), app));
    let parsed = units
        .iter()
        .map(|(_, _, id)| parse_file(&sources, &lex(&sources, *id).unwrap()).unwrap())
        .collect::<Vec<_>>();
    for file in &parsed {
        assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    }
    let inputs = units
        .iter()
        .zip(&parsed)
        .map(|((root, path, id), file)| SourceUnitInput::new(root, path, *id, file))
        .collect::<Vec<_>>();
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment).unwrap();
    let Ok(names) = names.clone().validate() else {
        return Outcome {
            codes: names
                .diagnostics()
                .iter()
                .map(|d| d.code().to_string())
                .collect(),
            extensions: Vec::new(),
        };
    };
    let unit = check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap();
    let app_unit = names
        .names()
        .index()
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == app)
        .unwrap()
        .id();
    let mut calls = unit
        .calls()
        .iter()
        .filter(|call| call.expression().source_unit() == app_unit)
        .filter_map(|call| {
            let UnitCallTarget::Declaration(id) = call.target() else {
                return None;
            };
            let callable = unit.signatures().declaration(id)?.callable()?;
            callable.trusted_extension()?;
            assert!(call.receiver().is_some());
            let package = names.names().index().declarations()[id.index()].package();
            let package = names.names().index().packages()[package.index()]
                .name()
                .unwrap()
                .segments()
                .join(".");
            Some((call.expression(), format!("{package}.{}", callable.name())))
        })
        .collect::<Vec<_>>();
    calls.sort();
    Outcome {
        codes: unit
            .diagnostics()
            .iter()
            .map(|d| d.code().to_string())
            .collect(),
        extensions: calls.into_iter().map(|(_, name)| name).collect(),
    }
}

const TEXT: (&str, &str) = (
    "text",
    "borrow fun String.trim(): String = this.clone()\n\
     borrow fun String.contains(needle: String): Boolean = true\n\
     val String.width: Int get() = 1",
);
const LISTS: (&str, &str) = (
    "lists",
    "borrow fun <T> List<T>.contains(element: T): Boolean = true\n\
     val <T> List<T>.width: Int get() = 2",
);

#[test]
fn same_named_ordinary_bindings_do_not_shadow_extensions() {
    for application in [
        "fun run(a: String): String { val trim = a.trim(); return a.trim() }",
        "fun run(a: String, trim: Int): String { val n = trim + 1; return a.trim().trim() }",
        "fun run(a: String): String { val b = a.trim(); val f: (Int) -> String = { trim -> a.trim() }; return f(1) }",
        "fun run(a: String): String { val trim = 1; val b = a.trim(); val f = { a.trim() }; return f() }",
    ] {
        let application = format!("import text.trim\n{application}");
        assert_eq!(
            check(&[TEXT], &application),
            selected(&["text.trim", "text.trim"]),
            "{application}"
        );
    }
    // exact import 与同名顶层声明本身是 L0150，因此顶层同名只与 wildcard 共存。
    assert_eq!(
        check(
            &[TEXT],
            "import text.*\nfun trim(n: Int): Int = n\nconst val width: Int = 3\n\
             fun run(a: String): Int { val b = a.trim(); return trim(1) + width + a.width }",
        ),
        selected(&["text.trim", "text.width"])
    );
}

#[test]
fn safe_calls_and_properties_follow_the_same_lookup() {
    assert_eq!(
        check(
            &[TEXT, LISTS],
            "import text.*\nimport lists.*\n\
             fun run(a: String?, xs: List<Int>?): Unit {\n\
                 val trim = a?.trim()\n\
                 val contains = a?.trim()\n\
                 val width = a?.width\n\
                 val x = xs?.width\n\
                 val y = xs?.contains(1)\n\
             }",
        ),
        selected(&[
            "text.trim",
            "text.trim",
            "text.width",
            "lists.width",
            "lists.contains"
        ])
    );
}

/// receiver 不匹配的 package 不参与歧义；结果与 import 书写顺序无关。
#[test]
fn wildcard_sources_are_filtered_by_receiver_before_ambiguity() {
    for imports in [
        "import text.*\nimport lists.*",
        "import lists.*\nimport text.*",
        "import text.*\nimport lists.contains\nimport lists.width",
        "import lists.*\nimport text.contains\nimport text.width",
    ] {
        let application = format!(
            "{imports}\nfun run(a: String, xs: List<Int>): Unit {{\n\
                 val p = a.contains(\"x\")\n\
                 val q = xs.contains(3)\n\
                 val r = a.width\n\
                 val s = xs.width\n\
             }}"
        );
        assert_eq!(
            check(&[TEXT, LISTS], &application),
            selected(&[
                "text.contains",
                "lists.contains",
                "text.width",
                "lists.width"
            ]),
            "{imports}"
        );
    }
}

/// receiver 匹配的 exact 来源压过 wildcard；多个 wildcard 同时匹配时是普通重载歧义。
#[test]
fn a_matching_exact_import_wins_and_matching_wildcards_stay_ambiguous() {
    let other = (
        "other",
        "borrow fun String.trim(): String = this.clone()\n\
         borrow fun String.contains(needle: Int): Boolean = true\n\
         val String.width: Int get() = 9",
    );
    let run = "fun run(a: String): Unit { val b = a.trim(); val c = a.width }";
    assert_eq!(
        check(
            &[TEXT, other],
            &format!("import other.trim\nimport other.width\nimport text.*\n{run}")
        ),
        selected(&["other.trim", "other.width"])
    );
    assert_eq!(
        check(
            &[TEXT, other],
            &format!("import other.*\nimport text.*\n{run}")
        ),
        Outcome {
            codes: vec!["L0124".to_owned(), "L0124".to_owned()],
            extensions: Vec::new()
        }
    );
    // 匹配的 wildcard 来源一起进入普通重载，由实参区分。
    let overloads = "fun run(a: String): Unit { val b = a.contains(1); val c = a.contains(\"x\") }";
    assert_eq!(
        check(
            &[TEXT, other],
            &format!("import other.*\nimport text.*\n{overloads}")
        ),
        selected(&["other.contains", "text.contains"])
    );
    // exact 来源 receiver 已匹配但实参不适用：不回退到 wildcard。
    assert_eq!(
        check(
            &[TEXT, other],
            "import other.contains\nimport text.*\nfun run(a: String): Boolean = a.contains(\"x\")",
        )
        .codes,
        ["L0084"]
    );
}

/// 同一类型参数的两处解不一致就不是 receiver 匹配，不得压住 wildcard 来源。
#[test]
fn an_exact_extension_with_inconsistent_receiver_solutions_does_not_match() {
    let same = ("same", "borrow fun <T : Hashable> Map<T, T>.tag(): Int = 1");
    let any = (
        "any",
        "borrow fun <K : Hashable, V> Map<K, V>.tag(): Int = 2",
    );
    for (receiver, expected) in [
        ("Map<Int, Int>", "same.tag"),
        ("Map<Int, String>", "any.tag"),
    ] {
        assert_eq!(
            check(
                &[same, any],
                &format!("import same.tag\nimport any.*\nfun run(m: {receiver}): Int = m.tag()"),
            ),
            selected(&[expected]),
            "{receiver}"
        );
    }
}

#[test]
fn invisible_and_unmatched_extensions_stay_unavailable() {
    for application in [
        "fun run(a: String): Unit { val b = a.trim() }",
        "fun run(a: String): Unit { val trim = 1; val b = a.trim() }",
        "import lists.*\nfun run(a: String): Unit { val b = a.contains(\"x\") }",
        "import text.*\nimport lists.*\nfun run(a: Int): Unit { val b = a.contains(1) }",
        "import text.trim as strip\nfun run(a: String): Unit { val b = a.trim() }",
    ] {
        assert!(
            check(&[TEXT, LISTS], application).extensions.is_empty(),
            "{application}"
        );
    }
    assert_eq!(
        check(
            &[TEXT],
            "import text.trim as strip\nfun run(a: String): String { val strip = 1; return a.strip() }"
        ),
        selected(&["text.trim"])
    );
}

/// 普通调用仍按词法/文件绑定解析；两个 exact import 的同名冲突仍是 L0150，普通裸名歧义仍是 L0151。
#[test]
fn ordinary_name_queries_keep_their_existing_rules() {
    let local = check(
        &[TEXT],
        "import text.trim\nfun run(a: String): Unit { val trim = 1; val b = trim() }",
    );
    assert!(local.extensions.is_empty(), "{local:?}");
    assert!(!local.codes.is_empty(), "{local:?}");
    assert_eq!(
        check(
            &[TEXT, LISTS],
            "import text.contains\nimport lists.contains\nfun run(): Unit {}"
        )
        .codes,
        ["L0150"]
    );
    assert_eq!(
        check(
            &[("a", "fun same(): Int = 1"), ("b", "fun same(): Int = 2")],
            "import a.*\nimport b.*\nfun run(): Int = same()"
        )
        .codes,
        ["L0151"]
    );
}

/// 成员优先不变：内建成员存在时扩展不参与。
#[test]
fn builtin_members_still_win_over_visible_extensions() {
    let sizes = (
        "sizes",
        "val <T> List<T>.size: String get() = \"x\".clone()",
    );
    assert_eq!(
        check(
            &[sizes],
            "import sizes.*\nfun run(xs: List<Int>): Int = xs.size",
        ),
        selected(&[])
    );
}

/// 诊断保持确定：同一输入重复检查逐项相等。
#[test]
fn selection_is_deterministic() {
    let application = "import lists.*\nimport text.*\n\
        fun run(a: String, xs: List<Int>): Boolean = a.contains(\"x\") && xs.contains(1)";
    let first = check(&[TEXT, LISTS], application);
    assert_eq!(first, selected(&["text.contains", "lists.contains"]));
    for _ in 0..3 {
        assert_eq!(check(&[LISTS, TEXT], application), first);
    }
}
