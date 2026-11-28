//! Exact ordinary live shared replacement on each real layout.
mod structure;
use crate::{
    native_tests::{TestDirectory, boxed_enum_tests::unit_source::UnitSource},
    ssa::verify::verify_program,
};
use lang_frontend::name_resolution::SymbolKind;
use std::{fs, process::Command};

const SOURCE: &str = "fun read(xs: List<Int>) {}\nfun run(own xs: List<Int>, own ys: List<Int>, flags: List<Boolean>) {
            var f: () -> Unit = { read(xs) }
            for (_ in flags) { f = ({ read(ys) }) }
            val used = f()
        }";

#[test]
fn ordinary_direct_shared_retires_the_selected_backing_in_verified_native_code() {
    assert_eq!(SOURCE.len(), 230);
    check_mixed_source();
    for rooted in [false, true] {
        check_standalone(rooted);
        check_near(rooted);
        for (flags, first, last) in [
            ("listOf<Boolean>()", 22, 11),
            ("listOf(true)", 11, 22),
            ("listOf(true, false, true)", 11, 22),
        ] {
            eprintln!("DirectShared native source rooted={rooted}: {flags}");
            check_driver(rooted, flags, first, last);
        }
    }
}

fn analyze(
    text: &str,
    rooted: bool,
) -> Result<UnitSource, crate::native_tests::boxed_enum_tests::unit_source::SourceRejection> {
    if rooted {
        UnitSource::analyze_rooted("direct-shared.ko", text)
    } else {
        UnitSource::analyze("direct-shared.ko", text)
    }
}

// Keep fresh native fixtures and the rejection product out of the original
// source wrapper's live frame, while still using the actual public pipeline.
#[inline(never)]
fn check_standalone(rooted: bool) {
    eprintln!("DirectShared standard source wrapper rooted={rooted}");
    let unit = analyze(SOURCE, rooted).unwrap();
    eprintln!("DirectShared standard wrapper admitted rooted={rooted}");
    let (program, _) = unit
        .lower_entry(unit.declaration("run", SymbolKind::Function))
        .unwrap();
    verify_program(&program).unwrap();
}

#[inline(never)]
fn check_near(rooted: bool) {
    let near = SOURCE.replace("val used = f()", "val used = f()\nval again = f()");
    let rejected = analyze(&near, rooted)
        .err()
        .expect("extra terminal use keeps L0164");
    assert!(
        rejected
            .report
            .diagnostics
            .iter()
            .any(|(_, row)| row.code().to_string() == "L0164")
    );
}

#[inline(never)]
fn check_driver(rooted: bool, flags: &str, first: u8, last: u8) {
    // The legacy witness remains byte-identical; the source caller
    // ensures the ordinary ABI itself, not a hand-assembled List value.
    let text = format!(
        "{SOURCE}\nfun drive(): Unit {{ val flags = {flags}; run(listOf(11), listOf(22), flags) }}"
    );
    check_native_driver(&text, rooted, first, last);
}

#[inline(never)]
fn check_native_driver(text: &str, rooted: bool, first: u8, last: u8) {
    let unit = analyze(text, rooted).unwrap();
    let (program, drive) = unit
        .lower_entry(unit.declaration("drive", SymbolKind::Function))
        .unwrap();
    verify_program(&program).unwrap();
    let function = program
        .module(drive.module())
        .unwrap()
        .function(drive)
        .unwrap();
    let name = format!("f{}.{}", drive.index(), function.name);
    assert!(!name.contains(['"', '\\']));
    let ir = crate::llvm::render_verified_program(&program).unwrap();
    let ir = format!(
        "{ir}\ndefine void @direct_drive() {{\nentry:\n  call void @\"{name}\"()\n  ret void\n}}\n"
    )
    .replace("@malloc(", "@direct_malloc(")
    .replace("@free(", "@direct_free(");
    native(&ir, first, last, rooted);
}

fn native(ir: &str, first: u8, last: u8, rooted: bool) {
    let dir = TestDirectory::create();
    let code = dir.join("direct.ll");
    let harness = dir.join("direct.c");
    let binary = dir.join("direct");
    fs::write(&code, ir).unwrap();
    fs::write(
        &harness,
        r#"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
void direct_drive(void);
static void *pointers[8];
static size_t sizes[8];
static unsigned made, freed, roots;
static int32_t expected[2] = {FIRST, LAST};
void *direct_malloc(size_t n) {
    assert(made < 8);
    void *p = malloc(n);
    assert(p != NULL);
    for (unsigned i = 0; i < made; ++i) assert(pointers[i] != p);
    pointers[made] = p;
    sizes[made++] = n;
    return p;
}
void direct_free(void *p) {
    if (!p) return;
    unsigned i = 0;
    while (i < made && pointers[i] != p) ++i;
    assert(i != made);
    if (sizes[i] == sizeof(int32_t)) {
        int32_t value;
        memcpy(&value, p, sizeof value);
        assert(roots < 2 && value == expected[roots++]);
    }
    pointers[i] = NULL;
    ++freed;
    free(p);
}
int main(void) {
    direct_drive();
    assert(roots == 2 && made == freed);
    puts("two actual List roots retired exactly once in order");
    return 0;
}
"#
        .replace("FIRST", &first.to_string())
        .replace("LAST", &last.to_string()),
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(code)
        .arg(harness)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(linked.status.success(), "rooted={rooted} {linked:?}");
    let ran = Command::new(binary).output().unwrap();
    assert!(
        ran.status.success() && ran.stderr.is_empty(),
        "rooted={rooted} {ran:?}"
    );
    assert_eq!(
        ran.stdout,
        b"two actual List roots retired exactly once in order\n"
    );
}

fn check_mixed_source() {
    use lang_frontend::{
        lexer::lex,
        name_resolution::{
            SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names,
        },
        ownership_checking::{
            UnitLoweringFacts, check_compilation_unit_ownership, owned_compilation_unit_view,
        },
        parser::parse_file,
        source::SourceMap,
        type_checking::{
            UnitItemId, check_compilation_unit_types, complete_compilation_unit_types,
            standard_environments,
        },
    };
    let main = format!(
        "{SOURCE}{}",
        "\nfun sameFile(s: List<Int>) { val x = listOf(9); for (_ in s) {} }"
    );
    for (good, other) in [
        (
            true,
            "package z\nimport api.inspect\nfun neighbour(s: List<Int>) { val x = listOf(8); for (_ in s) {} }\nfun indexedBorrow() { inspect(\"kept\") }",
        ),
        (
            false,
            "package z\nfun consume(own x: String) {}\nfun neighbour(x: String) { consume(x) }",
        ),
    ] {
        let mut sources = SourceMap::new();
        let ids = [
            sources.add_source("main.ko", &main).unwrap(),
            sources.add_source("z/other.ko", other).unwrap(),
            sources
                .add_source(
                    "api/source.ko",
                    "package api\nfun inspect(text: String): Int = 1",
                )
                .unwrap(),
        ];
        let files = ids.map(|id| parse_file(&sources, &lex(&sources, id).unwrap()).unwrap());
        let inputs = [
            SourceUnitInput::new("root", "main.ko", ids[0], &files[0]),
            SourceUnitInput::new("root", "z/other.ko", ids[1], &files[1]),
            SourceUnitInput::new("root", "api/source.ko", ids[2], &files[2]),
        ];
        let (names, env) = standard_environments();
        let index = index_compilation_unit(&sources, &inputs).unwrap();
        let names = resolve_compilation_unit_names(&sources, &inputs, &index, &names)
            .unwrap()
            .validate()
            .unwrap();
        let typed = check_compilation_unit_types(&sources, &inputs, &names, &env).unwrap();
        complete_compilation_unit_types(&sources, &inputs, &names, &env, &typed).unwrap();
        let typed = typed.validate().unwrap();
        let raw =
            check_compilation_unit_ownership(&sources, &inputs, &names, &env, &typed).unwrap();
        let decl = |name| {
            index
                .declarations()
                .iter()
                .find(|row| row.name() == name)
                .unwrap()
        };
        let run = decl("run");
        let item = UnitItemId::new(run.source_unit(), run.root());
        if !good {
            assert_eq!(raw.diagnostics().len(), 2, "{:?}", raw.diagnostics());
            for (source, code) in [(ids[0], "L0164"), (ids[1], "L0133")] {
                assert!(
                    raw.diagnostics()
                        .iter()
                        .any(|row| row.primary_span().source_id() == source
                            && row.code().to_string() == code)
                );
            }
            assert!(!raw.requires_named_owned_body(item));
            assert!(
                raw.iterations().is_empty() && raw.drops().is_empty() && raw.loans().is_empty()
            );
            assert!(raw.validate().is_err());
            continue;
        }
        assert!(
            raw.requires_named_owned_body(item),
            "{:?}",
            raw.diagnostics()
        );
        assert!(raw.direct_shared(typed.types(), run.id(), item).is_some());
        assert!(
            raw.direct_shared(typed.types(), decl("read").id(), item)
                .is_none()
        );
        assert_eq!(raw.iterations().len(), 2);
        let neighbour = decl("neighbour").source_unit();
        let expression = files[1]
            .ast()
            .expressions()
            .iter()
            .find(|(_, node)| sources.slice(node.span()).ok() == Some("inspect(\"kept\")"))
            .map(|(id, _)| lang_frontend::type_checking::UnitExpressionId::new(neighbour, id))
            .unwrap();
        assert_eq!(
            raw.loan_action_observations()
                .iter()
                .filter(|entry| entry.source() == neighbour)
                .flat_map(|entry| entry.regions())
                .filter(|region| region.call() == expression)
                .count(),
            1
        );
        let valid = raw.validate().unwrap();
        let view =
            owned_compilation_unit_view(&sources, &inputs, &names, &env, &typed, &valid).unwrap();
        for name in ["run", "sameFile", "neighbour"] {
            let (program, _) =
                crate::ssa::unit_lower::lower_owned_unit_with_entry(&view, decl(name).id())
                    .unwrap();
            verify_program(&program).unwrap();
        }
    }
}
