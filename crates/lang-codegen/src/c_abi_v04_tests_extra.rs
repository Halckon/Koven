//! Extended unit tests for C ABI v0.4 (Char/Bool POD fields, cross-target headers).

use super::v04_tests::dummy_origin;
use super::*;
use crate::ssa::model::{EntityType, LoanKind, Program, SequentialContainerKind, TerminatorKind};

#[test]
fn classifier_accepts_char_fields_inside_pod_structs_and_tracks_char_input() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_pod_char");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    let entry_ty = module
        .add_aggregate_type("CharEntry", vec![char_ty, i32_ty])
        .expect("CharEntry");
    let pair_ty = module
        .add_aggregate_type("CharPair", vec![entry_ty, entry_ty])
        .expect("CharPair");
    let opt_entry_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: entry_ty,
        niche: false,
    });
    let list_pair_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: pair_ty,
    });
    let num_ty = module
        .add_aggregate_type("NumOnly", vec![i32_ty, i32_ty])
        .expect("NumOnly");
    let flag_ty = module
        .add_aggregate_type("FlagStruct", vec![bool_ty, i32_ty])
        .expect("FlagStruct");

    let fn_id = module
        .add_function("score_entries", vec![entry_ty], dummy_origin())
        .expect("score_entries");
    {
        let f = module.function_mut(fn_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: entry_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: entry_ty,
                    },
                    EntityType::Value(opt_entry_ty),
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_pair_ty,
                    },
                ],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let num_fn_id = module
        .add_function("sum_num", vec![i32_ty], dummy_origin())
        .expect("sum_num");
    {
        let f = module.function_mut(num_fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: num_ty,
                }],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let bad_fn_id = module
        .add_function("bad_flag", vec![], dummy_origin())
        .expect("bad_flag");
    {
        let f = module.function_mut(bad_fn_id).expect("f");
        let entry = f
            .add_block(
                vec![EntityType::Loan {
                    kind: LoanKind::Shared,
                    target: flag_ty,
                }],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("score_entries", "c_score_entries")],
    )
    .expect("POD struct with Char field should be accepted");
    assert!(plan.has_char_input());
    assert!(plan.has_pod_slice_view());
    assert!(plan.needs_runtime_abort());
    assert!(plan.pod_structs[0].has_char_field(&plan.pod_structs));
    assert!(plan.pod_structs[1].has_char_field(&plan.pod_structs));
    assert_eq!(plan.pod_structs[0].layout(&plan.pod_structs), (8, 4));
    assert_eq!(plan.pod_structs[1].layout(&plan.pod_structs), (16, 4));

    let num_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("sum_num", "c_sum_num")],
    )
    .expect("numeric POD plan");
    assert!(!num_plan.has_char_input());
    assert!(!num_plan.pod_structs[0].has_char_field(&num_plan.pod_structs));

    let flag_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("bad_flag", "c_flag_ok")],
    )
    .expect("standalone Bool field in POD struct should now be accepted");
    assert!(flag_plan.uses_bool());
    assert!(flag_plan.pod_structs[0].has_bool_field(&flag_plan.pod_structs));
    assert!(!flag_plan.pod_structs[0].has_char_field(&flag_plan.pod_structs));

    let header = plan.render_c_header("KOVEN_V04_POD_CHAR_H");
    assert!(
        header.contains(
            "static_assert(sizeof(CharEntry) == 8 && alignof(CharEntry) == 4, \"CharEntry ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "_Static_assert(sizeof(CharEntry) == 8 && _Alignof(CharEntry) == 4, \"CharEntry ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "static_assert(sizeof(CharPair) == 16 && alignof(CharPair) == 4, \"CharPair ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "_Static_assert(sizeof(CharPair) == 16 && _Alignof(CharPair) == 4, \"CharPair ABI layout mismatch\");"
        ),
        "{header}"
    );
    assert!(
        header.contains(
            "/* Contract: arg0 non-null const CharEntry* (Unicode); arg1 non-null inout CharEntry* (Unicode); arg2 nullable CharEntry* (Unicode); arg3 aligned CharPair slice (NULL+0 allowed, Unicode); writes non-null out_val */"
        ),
        "{header}"
    );
}

#[test]
fn cross_target_v04_header_and_symbol_scripts_are_deterministic_and_exact() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_cross_target");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let str_ty = module.add_string_owner_type();

    let mixed_ty = module
        .add_aggregate_type("MixedEntry", vec![bool_ty, char_ty, i32_ty])
        .expect("MixedEntry");
    let opt_mixed_ty = module.intern_type(SsaTypeKind::InlineNullable {
        inner: mixed_ty,
        niche: false,
    });
    let num_ty = module
        .add_aggregate_type("NumPair", vec![i32_ty, i32_ty])
        .expect("NumPair");
    let list_num_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: num_ty,
    });
    let list_char_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: char_ty,
    });

    let f_id = module
        .add_function("process_mixed", vec![opt_mixed_ty], dummy_origin())
        .expect("process_mixed");
    {
        let f = module.function_mut(f_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: mixed_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: str_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_char_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_num_ty,
                    },
                ],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let linux_plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed("process_mixed", "c_process_mixed")],
    )
    .expect("linux plan");
    let macos_plan = plan_c_library_exports(
        CTarget::Aarch64AppleDarwin,
        module,
        &[CExportSpec::renamed("process_mixed", "c_process_mixed")],
    )
    .expect("macos plan");

    let linux_header = linux_plan.render_c_header("KOVEN_V04_CROSS_H");
    let macos_header = macos_plan.render_c_header("KOVEN_V04_CROSS_H");
    assert_eq!(linux_header, macos_header);
    assert_eq!(
        linux_header,
        linux_plan.render_c_header("KOVEN_V04_CROSS_H")
    );
    assert!(
        linux_header.contains("#include <stddef.h>"),
        "{linux_header}"
    );
    assert!(
        linux_header.contains("#include <stdbool.h>"),
        "{linux_header}"
    );
    assert!(
        linux_header.contains("static_assert(sizeof(MixedEntry) == 12 && alignof(MixedEntry) == 4"),
        "{linux_header}"
    );
    assert!(
        linux_header.contains("/* Contract: arg0 non-null inout MixedEntry* (Unicode, bool-normalized); arg1 UTF-8 view (NULL+0 allowed); arg2 aligned Unicode scalar slice (NULL+0 allowed); arg3 aligned NumPair slice (NULL+0 allowed); returns true if written to non-null out_val */"),
        "{linux_header}"
    );

    assert_eq!(
        linux_plan.render_elf_version_script("KOVEN_V04"),
        "KOVEN_V04 {\n    global:\n        c_process_mixed;\n    local:\n        *;\n};\n"
    );
    assert_eq!(
        macos_plan.render_macho_exported_symbols_list(),
        "_c_process_mixed\n"
    );
}

#[test]
fn pod_bool_and_mixed_slice_views_are_accepted_with_contracts() {
    let mut program = Program::default();
    let module_id = program.add_module("v04_pod_bool_slice");
    let module = program.module_mut(module_id).expect("module");
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let char_ty = module.intern_type(SsaTypeKind::Char);
    let bool_ty = module.intern_type(SsaTypeKind::Boolean);

    let flag_ty = module
        .add_aggregate_type("FlagEntry", vec![i32_ty, bool_ty])
        .expect("FlagEntry");
    let mixed_ty = module
        .add_aggregate_type("MixedEntry", vec![char_ty, bool_ty])
        .expect("MixedEntry");
    let list_flag_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::List,
        element: flag_ty,
    });
    let array_mixed_ty = module.intern_type(SsaTypeKind::SequentialContainer {
        kind: SequentialContainerKind::Array,
        element: mixed_ty,
    });

    let f_id = module
        .add_function("sum_flags_and_mixed", vec![i32_ty], dummy_origin())
        .expect("sum_flags_and_mixed");
    {
        let f = module.function_mut(f_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: list_flag_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: array_mixed_ty,
                    },
                ],
                dummy_origin(),
            )
            .expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    let plan = plan_c_library_exports(
        CTarget::X86_64LinuxGnu,
        module,
        &[CExportSpec::renamed(
            "sum_flags_and_mixed",
            "c_sum_flags_and_mixed",
        )],
    )
    .expect("POD bool/mixed slice plan");
    assert!(plan.has_pod_slice_view());
    let header = plan.render_c_header("KOVEN_V04_POD_BOOL_SLICE_H");
    assert!(header.contains("#include <stddef.h>"), "{header}");
    assert!(header.contains("#include <stdbool.h>"), "{header}");
    assert!(
        header.contains(
            "/* Contract: arg0 aligned FlagEntry slice (NULL+0 allowed, bool bytes must be 0/1); arg1 aligned MixedEntry slice (NULL+0 allowed, Unicode, bool bytes must be 0/1) */"
        ),
        "{header}"
    );
}
