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

/// SPEC-0974 第 1 步：浮点标量 receiver（字面量临时值与局部值）的可信扩展按实参类型在
/// `Double`/`Int` 重载间选择，并仍以普通直接调用降级，receiver 作为首个实参交付。
/// 扩展体内 `this` 与数值转换同处一式（`this * n.toDouble()`）时须走 refine 子集：
/// 合成的 Copyable Borrow `this` 按具名形参读取，否则整函数回落到不支持转换的旧路由。
#[test]
fn trusted_extensions_on_float_scalar_receivers_select_overloads_and_lower_directly() {
    let mut sources = SourceMap::new();
    let (ext_id, ext) = support::parsed(
        &mut sources,
        "ext.ko",
        "package koven.ext\n\
         borrow fun Double.scaled(x: Double): Double = this * x\n\
         borrow fun Double.scaled(n: Int): Double = this * n.toDouble()\n\
         borrow fun Float.scaled(x: Float): Float = this * x\n\
         borrow fun Float.scaled(n: Int): Float = this * n.toFloat()",
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        "package app\nimport koven.ext.*\n\
         fun main(): Unit {\n\
             val x = 3.0\n\
             val f = 2.0f\n\
             val d = 2.0.scaled(10) + x.scaled(0.5) + (-1.0).scaled(2)\n\
             val g = 2.0f.scaled(3) + f.scaled(0.5f)\n\
             if (d != 19.5) { error(\"double\") }\n\
             if (g != 7.0f) { error(\"float\") }\n\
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
    .unwrap_or_else(|error| {
        let at = error.span.and_then(|span| sources.slice(span).ok());
        panic!("{error:?} at {at:?}")
    });
    super::verify::verify_program(&program).unwrap();
    crate::llvm::render_verified_program(&program).unwrap();
    let module = &program.modules[0];
    let overloads = module
        .functions
        .iter()
        .filter(|f| f.name.contains("scaled"))
        .collect::<Vec<_>>();
    assert_eq!(overloads.len(), 4, "four overloads must lower separately");
    // 每个重载恰被选中的次数：Double(Double) 1、Double(Int) 2、Float(Float) 1、Float(Int) 1。
    let mut counts = overloads
        .iter()
        .map(|function| {
            assert!(function.receiver.is_none());
            module
                .functions
                .iter()
                .flat_map(|f| &f.instructions)
                .filter(|i| {
                    matches!(&i.operation, Operation::DirectCall { callee, receiver: None, .. }
                        if *callee == function.id)
                })
                .count()
        })
        .collect::<Vec<_>>();
    counts.sort_unstable();
    assert_eq!(counts, [1, 1, 1, 2]);
}

/// Guide v0.94：可信扩展属性（标量、MoveOnly `String`、泛型 `List<T>`）降级为 0 参普通直接调用，
/// receiver 作为首个 Borrow 实参交付，SSA 校验与 LLVM IR 渲染均通过。
#[test]
fn trusted_extension_properties_lower_as_zero_arg_direct_calls_with_borrow_receiver() {
    let mut sources = SourceMap::new();
    let (ext_id, ext) = support::parsed(
        &mut sources,
        "ext_prop.ko",
        "package koven.ext\n\
         val Int.doubled: Int get() = this * 2\n\
         val Double.halved: Double get() = this / 2.0\n\
         val String.tag: Int get() = if (this == \"\") 0 else 5\n\
         val <T> List<T>.count: Int get() = this.size",
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        "package app\nimport koven.ext.*\n\
         fun main(): Unit {\n\
             val s = \"hello\"\n\
             val xs = listOf(1, 2, 3)\n\
             val sum = 5.doubled + (-3).doubled + s.tag + xs.count\n\
             val d = 4.0.halved\n\
             if (sum != 12) { error(\"sum\") }\n\
             if (d != 2.0) { error(\"double\") }\n\
             println(\"${s}\")\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("std", "koven/ext/ext_prop.ko", ext_id, &ext),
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
    let module = &program.modules[0];
    for (spelling, expected_calls) in [("doubled", 2), ("halved", 1), ("tag", 1), ("count", 1)] {
        let function = module
            .functions
            .iter()
            .find(|f| f.name.contains(spelling))
            .unwrap_or_else(|| panic!("{spelling} must be lowered"));
        assert!(function.receiver.is_none(), "{spelling}");
        let calls = module
            .functions
            .iter()
            .flat_map(|f| &f.instructions)
            .filter(|i| {
                matches!(&i.operation, Operation::DirectCall { callee, receiver: None, .. }
                    if *callee == function.id)
            })
            .count();
        assert_eq!(calls, expected_calls, "{spelling}");
    }
}

/// Guide 09 + v0.96：安全调用可信扩展属性（`x?.prop`）经 `ssa::refine` 降级为可空分流与包装，
/// 校验与 LLVM 渲染均通过。
#[test]
fn safe_call_trusted_extension_properties_lower_via_refine_with_nullable_branch() {
    let mut sources = SourceMap::new();
    let (ext_id, ext) = support::parsed(
        &mut sources,
        "ext_safe_prop.ko",
        "package koven.ext\n\
         val Int.doubled: Int get() = this * 2\n\
         val String.tag: Int get() = if (this == \"\") 0 else 5",
    );
    let (app_id, app) = support::parsed(
        &mut sources,
        "app.ko",
        "package app\nimport koven.ext.*\n\
         fun readInt(x: Int?): Int? = x?.doubled\n\
         fun readNonNull(x: Int): Int? = x?.doubled\n\
         fun readString(s: String?): Int? = s?.tag\n\
         fun main(): Unit {\n\
             val a = readInt(null)\n\
             val b = readInt(5)\n\
             val c = readNonNull(3)\n\
             val d = readString(\"hi\")\n\
             if (a != null || b == null || c == null || d == null) { error(\"safe\") }\n\
             println(\"ok\")\n\
         }",
    );
    let inputs = [
        SourceUnitInput::new("std", "koven/ext/ext_safe_prop.ko", ext_id, &ext),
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
}
