//! Unit tests for C ABI v0.2 `String` fixed-buffer return classification and header rendering.

use super::*;
use crate::ssa::model::{Origin, Program, TerminatorKind};
use lang_frontend::source::SourceMap;

fn dummy_origin() -> Origin {
    let mut sources = SourceMap::default();
    let source = sources
        .add_source("c-abi-v02-test.ko", "fun demo() {}")
        .expect("source");
    Origin::Source(sources.span(source, 0, 3).expect("span"))
}

#[test]
fn classifier_accepts_string_buffer_return_appends_out_slots_and_emits_stddef() {
    let mut program = Program::default();
    let module_id = program.add_module("c_abi_string_out");
    let module = program.module_mut(module_id).expect("module");
    let str_ty = module.intern_type(SsaTypeKind::StringOwner);
    let i32_ty = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });

    // 0-arg function returning String
    let zero_arg_id = module
        .add_function("greeting", vec![str_ty], dummy_origin())
        .expect("greeting");
    {
        let f = module.function_mut(zero_arg_id).expect("f");
        let entry = f.add_block(vec![], dummy_origin()).expect("entry");
        f.set_terminator(
            entry,
            TerminatorKind::Return { values: vec![] },
            dummy_origin(),
        )
        .expect("term");
    }

    // (String, inout Int) -> String
    let mixed_id = module
        .add_function("format_tag", vec![str_ty], dummy_origin())
        .expect("format_tag");
    {
        let f = module.function_mut(mixed_id).expect("f");
        let entry = f
            .add_block(
                vec![
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: str_ty,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Exclusive,
                        target: i32_ty,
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

    for target in [CTarget::X86_64LinuxGnu, CTarget::Aarch64AppleDarwin] {
        // StringBuffer-only export still requires <stddef.h>, runtime abort, and drop_types,
        // while NOT needing empty_string_sentinel or <stdbool.h>.
        let solo_plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("greeting", "c_greeting")],
        )
        .expect("solo StringBuffer plan");
        assert!(solo_plan.has_string_buffer_return());
        assert!(!solo_plan.has_string_view());
        assert!(solo_plan.uses_stddef());
        assert!(!solo_plan.uses_bool());
        assert!(solo_plan.needs_runtime_abort());
        assert!(!solo_plan.needs_empty_string_sentinel());
        assert!(solo_plan.string_buffer_return_types().contains(&str_ty));

        let solo_fn = &solo_plan.exports[0];
        assert_eq!(solo_fn.result, CResultPlan::StringBuffer);
        assert_eq!(solo_fn.result_ssa_type, Some(str_ty));
        let solo_site = solo_fn.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(solo_site.physical_arguments.len(), 3);
        assert_eq!(solo_site.physical_arguments[0].physical_index, 0);
        assert_eq!(
            solo_site.physical_arguments[0].kind,
            CSlotKind::MutableBytePtr
        );
        assert_eq!(solo_site.physical_arguments[1].physical_index, 1);
        assert_eq!(solo_site.physical_arguments[1].kind, CSlotKind::SizeT);
        assert_eq!(solo_site.physical_arguments[2].physical_index, 2);
        assert_eq!(
            solo_site.physical_arguments[2].kind,
            CSlotKind::MutableSizeTPtr
        );

        let solo_header = solo_plan.render_c_header("KOVEN_STR_OUT_SOLO_H");
        assert!(solo_header.contains("#include <stdint.h>\n#include <stddef.h>\n\n"));
        assert!(!solo_header.contains("<stdbool.h>"));
        assert!(solo_header.contains(
            "KOVEN_API int32_t c_greeting(uint8_t *out_ptr, size_t out_cap, size_t *out_len);"
        ));

        // Mixed (StringView, inout Int) -> StringBuffer expands to 6 physical slots.
        let mixed_plan = plan_c_library_exports(
            target,
            module,
            &[CExportSpec::renamed("format_tag", "c_format_tag")],
        )
        .expect("mixed StringBuffer plan");
        let mixed_fn = &mixed_plan.exports[0];
        let mixed_site = mixed_fn.call_site_plan(CCallDirection::ExportWrapper);
        assert_eq!(mixed_site.physical_arguments.len(), 6);
        assert_eq!(mixed_site.physical_arguments[3].physical_index, 3);
        assert_eq!(
            mixed_site.physical_arguments[3].kind,
            CSlotKind::MutableBytePtr
        );
        assert_eq!(mixed_site.physical_arguments[4].physical_index, 4);
        assert_eq!(mixed_site.physical_arguments[4].kind, CSlotKind::SizeT);
        assert_eq!(mixed_site.physical_arguments[5].physical_index, 5);
        assert_eq!(
            mixed_site.physical_arguments[5].kind,
            CSlotKind::MutableSizeTPtr
        );
        assert_eq!(
            mixed_fn.render_c_prototype(&[], &[], &[]),
            "KOVEN_API int32_t c_format_tag(const uint8_t *arg0_ptr, size_t arg0_len, int32_t *arg1, uint8_t *out_ptr, size_t out_cap, size_t *out_len);"
        );
    }
}
