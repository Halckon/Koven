//! Real owning native ABI for the unchanged original. The separate driver only supplies test values.
use super::*;
use crate::ssa::model::{SequentialContainerKind as PhysicalSequence, SsaTypeKind};

use crate::ssa::model::{
    EntityType, Function, LoanKind, Operation, ScalarConstant, TerminatorKind,
};

// Representative controls: real zero + finish opposite first in both
// directions, including a late switch which cannot be truncated at the peel.
const FLAGS: [&[bool]; 3] = [
    &[],
    &[true, true, false],
    &[false, false, false, false, false, false, false, true],
];
const EXPECTED_BYTES: [usize; 8] = [4, 4, 4, 4, 3, 4, 4, 8];
const EXPECTED_ORDER: [usize; 8] = [1, 0, 2, 3, 4, 6, 5, 7];

fn add_native_driver(module: &mut crate::ssa::model::Module, callee: FunctionId) -> FunctionId {
    let original = module.function(callee).unwrap();
    let at = original.origin.clone();
    let block = original.block(original.entry_block().unwrap()).unwrap();
    let [x, y, flags] = block.parameters.as_slice() else {
        panic!("actual owned formal ABI")
    };
    let entity_type = |id| original.entity(id).unwrap().ty;
    let EntityType::Value(root_ty) = entity_type(*x) else {
        panic!()
    };
    assert_eq!(entity_type(*y), EntityType::Value(root_ty));
    let borrowed_flags = entity_type(*flags);
    let EntityType::Loan {
        kind: LoanKind::Shared,
        target: flags_ty,
    } = borrowed_flags
    else {
        panic!()
    };
    let Some((PhysicalSequence::List, integer)) = module.sequential_container(root_ty) else {
        panic!()
    };
    let Some((PhysicalSequence::List, boolean)) = module.sequential_container(flags_ty) else {
        panic!()
    };
    assert_eq!(
        module.type_kind(integer),
        Some(&SsaTypeKind::Integer {
            bits: 32,
            signed: true
        })
    );
    assert_eq!(module.type_kind(boolean), Some(&SsaTypeKind::Boolean));
    let driver = module
        .add_function("finite.owned.driver", vec![], at.clone())
        .unwrap();
    let function = module.function_mut(driver).unwrap();
    let body = function.add_block(vec![], at.clone()).unwrap();
    let value = |f: &mut Function, operation, ty| {
        let (_, entities) = f
            .append_instruction(body, operation, vec![ty], at.clone())
            .unwrap();
        let [EntityId::Value(value)] = entities.as_slice() else {
            panic!()
        };
        *value
    };
    for flags in FLAGS {
        let root = |f: &mut Function, integer_value| {
            let scalar = value(
                f,
                Operation::Constant(ScalarConstant::Integer(integer_value)),
                EntityType::Value(integer),
            );
            value(
                f,
                Operation::ContainerConstruct {
                    container: root_ty,
                    elements: vec![scalar],
                },
                EntityType::Value(root_ty),
            )
        };
        let x = root(function, 7);
        let y = root(function, 9);
        let elements = flags
            .iter()
            .map(|flag| {
                value(
                    function,
                    Operation::Constant(ScalarConstant::Boolean(*flag)),
                    EntityType::Value(boolean),
                )
            })
            .collect();
        let flags = value(
            function,
            Operation::ContainerConstruct {
                container: flags_ty,
                elements,
            },
            EntityType::Value(flags_ty),
        );
        let (_, place) = function
            .append_instruction(
                body,
                Operation::RootPlace { owner: flags },
                vec![EntityType::Place(flags_ty)],
                at.clone(),
            )
            .unwrap();
        let [EntityId::Place(place)] = place.as_slice() else {
            panic!()
        };
        let (_, loan) = function
            .append_instruction(
                body,
                Operation::BorrowBegin {
                    place: *place,
                    kind: LoanKind::Shared,
                },
                vec![borrowed_flags],
                at.clone(),
            )
            .unwrap();
        let [EntityId::Loan(loan)] = loan.as_slice() else {
            panic!()
        };
        function
            .append_instruction(
                body,
                Operation::DirectCall {
                    callee,
                    receiver: None,
                    arguments: vec![
                        EntityId::Value(x),
                        EntityId::Value(y),
                        EntityId::Loan(*loan),
                    ],
                },
                vec![],
                at.clone(),
            )
            .unwrap();
        function
            .append_instruction(
                body,
                Operation::BorrowEnd { loan: *loan },
                vec![],
                at.clone(),
            )
            .unwrap();
        function
            .append_instruction(body, Operation::Drop { owner: flags }, vec![], at.clone())
            .unwrap();
    }
    function
        .set_terminator(body, TerminatorKind::Return { values: vec![] }, at)
        .unwrap();
    driver
}

fn run_native(program: &Program, driver: FunctionId, rooted: bool, expected: &[u8]) {
    use crate::native_tests::{TestDirectory, boxed_enum_tests::write_counted_allocations};
    use std::{fs, process::Command};
    let function = program
        .module(driver.module())
        .unwrap()
        .function(driver)
        .unwrap();
    let symbol = format!("f{}.{}", driver.index(), function.name);
    let llvm = crate::llvm::render_verified_program(program).expect("ordinary library LLVM");
    assert!(llvm.contains(&format!("@{symbol}(")) || llvm.contains(&format!("@\"{symbol}\"(")));
    assert!(!symbol.contains(['"', '\\']));
    let llvm = llvm
        + &format!(
            "\ndefine void @invoke_private_owned_driver() {{\nentry:\n  call void @\"{symbol}\"()\n  ret void\n}}\n"
        );
    let directory = TestDirectory::create();
    let ir = directory.join("owned-last-roles.ll");
    let counter = directory.join("owned-last-roles.c");
    let exe = directory.join("owned-last-roles");
    write_counted_allocations(
        &llvm,
        EXPECTED_BYTES.len(),
        Some(&EXPECTED_ORDER),
        &ir,
        &counter,
    );
    let existing = fs::read_to_string(&counter).unwrap();
    let sizes = format!(
        "static const size_t expected_sizes[] = {{{}}};\n",
        EXPECTED_BYTES
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    );
    let checked = existing.replace(
        "void *counted_malloc(size_t size) {\n    assert(allocations < EXPECTED_ALLOCATIONS);",
        "void *counted_malloc(size_t size) {\n    assert(allocations < EXPECTED_ALLOCATIONS);\n    assert(size == expected_sizes[allocations]);",
    );
    assert_ne!(existing, checked);
    fs::write(
        &counter,
        String::from("#include <stddef.h>\n#include <stdio.h>\n")
            + &sizes
            + &checked
            + r#"
void invoke_private_owned_driver(void);
int main(void) {
    invoke_private_owned_driver();
    assert(allocations == EXPECTED_ALLOCATIONS && releases == EXPECTED_ALLOCATIONS);
    puts("owned roots and flags retired");
    return 0;
}
"#,
    )
    .unwrap();
    let linked = Command::new(crate::test_support::clang())
        .arg(&ir)
        .arg(&counter)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(linked.status.success(), "rooted={rooted} {linked:?}");
    let native = Command::new(exe).output().unwrap();
    assert!(
        native.status.success() && native.stderr.is_empty(),
        "rooted={rooted} {native:?}"
    );
    assert_eq!(native.stdout, expected);
}

#[test]
fn ordinary_finite_owned_loop_native_preserves_owned_roles() {
    near_shapes_keep_frontend_refusal();
    // The exact original's read body is intentionally empty. It proves physical
    // allocations/releases, not read output. This sibling changes only that
    // separate read function and must use the same checked route and holder.
    let observed = ORIGINAL.replace(
        "fun read(xs: List<Int>) {}",
        r#"fun read(xs: List<Int>) { if (xs[0] == 7) { println("seven") } else { println("nine") } }"#,
    );
    for (source, stdout) in [
        (ORIGINAL, b"owned roots and flags retired\n".as_slice()),
        (
            observed.as_str(),
            b"nine\nseven\nowned roots and flags retired\n".as_slice(),
        ),
    ] {
        exact_route(source, |mut program, run, rooted| {
            let driver = add_native_driver(program.module_mut(run.module()).unwrap(), run);
            crate::ssa::verify::verify_program(&program).expect("real owned physical call ABI");
            run_native(&program, driver, rooted, stdout);
        });
    }
}
