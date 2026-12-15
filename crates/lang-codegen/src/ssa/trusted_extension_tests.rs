//! SPEC-0966：可信扩展不经名字白名单准入后，新 receiver 类型的调用仍走普通直接调用 lowering。
//! 这里证明 SSA 校验与 LLVM 渲染；SPEC-0972 的 `koven.algorithms` 成员另由 native_cli 原生执行。
use super::{model::*, unit_lower_test_support as support};
use lang_frontend::{
    name_resolution::SourceUnitInput, source::SourceMap, type_checking::standard_environments,
};

#[test]
fn trusted_extensions_on_new_receivers_lower_as_ordinary_direct_calls() {
    let mut sources = SourceMap::new();
    let (ext_id, ext) = support::parsed(
        &mut sources,
        "ext.ko",
        "package koven.ext\n\
         borrow fun Int.twice(): Int = this * 2\n\
         borrow fun Boolean.flipped(): Boolean = !this\n\
         borrow fun <T> Array<T>.count(): Int = this.size\n\
         borrow fun MutableList<Int>.total(): Int = this.size",
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        "package app\nimport koven.ext.*\n\
         fun main(): Unit {\n\
             val xs = mutableListOf(1, 2, 3)\n\
             val arr = Array<Int>(2, { i -> i })\n\
             val sum = 3.twice() + xs.total() + arr.count()\n\
             if (true.flipped()) { error(\"flip\") }\n\
             if (sum != 11) { error(\"sum\") }\n\
             println(\"ok\")\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("std", "koven/ext/ext.ko", ext_id, &ext),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app),
    ];
    let (environment, mut types) = standard_environments();
    types.authorize_text_source(&sources, ext_id).unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    let (program, _entry) = super::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
    .expect("trusted extension calls lower through the ordinary Unit route");
    super::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    for spelling in ["twice", "flipped", "count", "total"] {
        let function = module
            .functions
            .iter()
            .find(|f| f.name.contains(spelling))
            .unwrap_or_else(|| panic!("{spelling} must be lowered"));
        // receiver 作为普通首个实参交付，不形成方法 receiver、carrier 或借用结果。
        assert!(function.receiver.is_none(), "{spelling}");
        assert!(function.carrier_return.is_none(), "{spelling}");
        assert!(function.borrow_return.is_none(), "{spelling}");
        let calls = module
            .functions
            .iter()
            .flat_map(|f| &f.instructions)
            .filter(|i| {
                matches!(&i.operation, Operation::DirectCall { callee, receiver: None, .. }
                    if *callee == function.id)
            })
            .count();
        assert_eq!(calls, 1, "{spelling}");
    }
}

/// SPEC-0972：可信扩展带 Borrow 函数类型形参时，receiver 合成形参后的回调形参仍按普通 callable 形参降级。
#[test]
fn trusted_extensions_with_borrowed_callback_parameters_lower_as_direct_calls() {
    let mut sources = SourceMap::new();
    let (ext_id, ext) = support::parsed(
        &mut sources,
        "ext.ko",
        "package koven.ext\n\
         borrow fun <T> List<T>.each(action: (T) -> Unit): Unit {\n\
             for (element in this) { action(element) }\n\
         }",
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        "package app\nimport koven.ext.*\n\
         fun main(): Unit {\n\
             val xs = listOf(1, 2, 3)\n\
             xs.each { x -> println(\"${x}\") }\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("std", "koven/ext/ext.ko", ext_id, &ext),
        SourceUnitInput::new("app", "app/Main.ko", app_id, &app),
    ];
    let (environment, mut types) = standard_environments();
    types.authorize_text_source(&sources, ext_id).unwrap();
    let (names, typed, owned) = support::analyze(&sources, &inputs, &environment, &types);
    let (program, _entry) = super::unit_lower::lower_scalar_unit_with_entry(
        &sources,
        &inputs,
        &names,
        &types,
        &typed,
        &owned,
        support::declaration(&names, "app", "main"),
    )
    .unwrap_or_else(|error| {
        let at = error.span.and_then(|span| sources.slice(span).ok());
        panic!("{error:?} at {at:?}")
    });
    super::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    // `for (element in this)` 以合成 Borrow 形参为容器根：扩展函数仍是普通直接调用目标，
    // receiver 只作为首个 Borrow 实参交付。
    let module = &program.modules[0];
    let each = module
        .functions
        .iter()
        .find(|f| f.name.contains("each"))
        .expect("each must be lowered");
    assert!(each.receiver.is_none());
    assert!(module.functions.iter().flat_map(|f| &f.instructions).any(|i| {
        matches!(&i.operation, Operation::DirectCall { callee, receiver: None, .. } if *callee == each.id)
    }));
}
