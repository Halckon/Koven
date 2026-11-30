//! Native ABI driver for the unchanged original. No source/read instrumentation.
use super::*;
use crate::{
    native_tests::TestDirectory,
    ssa::model::{LoanKind, SsaTypeKind},
};
use std::{fs, process::Command};

pub(super) fn check_ordinary_native(
    program: &Program,
    run: FunctionId,
    variants: [SsaTypeId; 3],
    rooted: bool,
) {
    let module = program.module(run.module()).unwrap();
    let function = module.function(run).unwrap();
    let entry = function.block(function.entry_block().unwrap()).unwrap();
    let [flags, next] = entry.parameters.as_slice() else {
        panic!("two borrowed native formals");
    };
    for input in [flags, next] {
        let EntityType::Loan {
            kind: LoanKind::Shared,
            target,
        } = function.entity(*input).unwrap().ty
        else {
            panic!("native loan ABI");
        };
        let Some((crate::ssa::model::SequentialContainerKind::List, element)) =
            module.sequential_container(target)
        else {
            panic!("native List input");
        };
        assert_eq!(
            module.type_kind(element),
            Some(&SsaTypeKind::Integer {
                bits: 32,
                signed: true
            })
        );
    }
    let symbol = format!("f{}.{}", run.index(), function.name);
    assert!(!symbol.contains(['"', '\\']));
    let llvm = crate::llvm::render_verified_program(program)
        .expect("ordinary renderer for the public Unit route");
    let instrumented = instrument_actual_outer_drops(&llvm, &symbol, variants);
    execute(&instrumented, rooted);
}

fn instrument_actual_outer_drops(llvm: &str, symbol: &str, variants: [SsaTypeId; 3]) -> String {
    let mut found = [0; 3];
    let mut inside = false;
    let mut result = String::new();
    for line in llvm.lines() {
        if line.starts_with("define ")
            && [format!("@{symbol}("), format!("@\"{symbol}\"(")]
                .iter()
                .any(|pattern| line.contains(pattern))
        {
            inside = true;
        }
        result.push_str(line);
        result.push('\n');
        if line == "}" {
            inside = false;
        }
        if inside && line.trim_start().contains("call ") {
            for (role, ty) in variants.iter().enumerate() {
                if line.contains(&format!("@koven.drop.t{}(", ty.index())) {
                    found[role] += 1;
                    // Observe the native program only after the actual
                    // generated wrapper destructor returned on this lane.
                    result.push_str(&format!(
                        "  call void @rotation_after_wrapper(i32 {role})\n"
                    ));
                }
            }
        }
    }
    assert_eq!(
        found,
        [1, 1, 1],
        "one real original outer drop glue call per physical variant"
    );
    result.push_str(&format!(
        "\ndeclare void @rotation_after_wrapper(i32)\n\
        define void @invoke_rotation(ptr %flags, ptr %next) {{\nentry:\n\
          call void @\"{symbol}\"(ptr %flags, ptr %next)\n  ret void\n}}\n"
    ));
    result
        .replace("@malloc(", "@rotation_malloc(")
        .replace("@free(", "@rotation_free(")
}

fn execute(llvm: &str, rooted: bool) {
    let dir = TestDirectory::create();
    let input = dir.join("rotation.ll");
    let harness = dir.join("rotation.c");
    let output = dir.join("rotation");
    fs::write(&input, llvm).unwrap();
    fs::write(
        &harness,
        br#"
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { int32_t *data; size_t len; } list_int;
static list_int flags, next;
static int32_t flag_data[] = {11, 12, 13, 14, 15};
static int32_t next_data[] = {21, 22, 23};
static void *local_root;
static unsigned made, dropped, wrapped, expected_role;
void invoke_rotation(list_int *, list_int *);

void *rotation_malloc(size_t size) {
    assert(size == sizeof(int32_t) && !local_root && made == 0 && dropped == 0);
    void *result = malloc(size);
    assert(result && result != flags.data && result != next.data);
    local_root = result;
    ++made;
    return result;
}
void rotation_after_wrapper(unsigned role) {
    assert(role == expected_role && wrapped == 0 && made == 1);
    if (role == 0) {
        assert(dropped == 1);
    } else {
        assert(dropped == 0 && local_root && *(int32_t *)local_root == 1);
    }
    ++wrapped;
}
void rotation_free(void *pointer) {
    assert(pointer && pointer == local_root && dropped == 0);
    assert(wrapped == (expected_role == 0 ? 0 : 1));
    assert(pointer != flags.data && pointer != next.data);
    ++dropped;
    free(pointer);
}
int main(void) {
    static const size_t lengths[] = {0, 1, 2, 5};
    static const unsigned roles[] = {0, 1, 2, 2};
    static const int32_t original_flags[] = {11, 12, 13, 14, 15};
    static const int32_t original_next[] = {21, 22, 23};
    for (unsigned i = 0; i < 4; ++i) {
        local_root = NULL;
        made = dropped = wrapped = 0;
        expected_role = roles[i];
        flags = (list_int){flag_data, lengths[i]};
        next = (list_int){next_data, 3};
        invoke_rotation(&flags, &next);
        assert(made == 1 && wrapped == 1 && dropped == 1);
        assert(flags.data == flag_data && flags.len == lengths[i]);
        assert(next.data == next_data && next.len == 3);
        assert(memcmp(flag_data, original_flags, sizeof flag_data) == 0);
        assert(memcmp(next_data, original_next, sizeof next_data) == 0);
    }
    puts("0/1/2/5 ran; zero free before wrapper, live-capture free after wrapper");
    return 0;
}
"#,
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(input)
        .arg(harness)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(linked.status.success(), "rooted={rooted} {linked:?}");
    let ran = Command::new(output).output().unwrap();
    assert!(
        ran.status.success() && ran.stderr.is_empty(),
        "rooted={rooted} {ran:?}"
    );
    assert_eq!(
        ran.stdout,
        b"0/1/2/5 ran; zero free before wrapper, live-capture free after wrapper\n"
    );
}
