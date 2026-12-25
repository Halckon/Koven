//! SPEC-0974（Guide v0.92 `koven.math` 的 `pow` 扩展）：真实 math 标准源上的可见性与重载选择。
//!
//! math 源同时持有数学原语授权与可信扩展身份（范围扩展授权）；未 import 时扩展不可见，
//! import 后按实参类型在 `Double`/`Int`（或 `Float`/`Int`）重载间选择，`Int` receiver 没有 `pow`。
use lang_frontend::{
    lexer::lex,
    name_resolution::{SourceUnitInput, index_compilation_unit, resolve_compilation_unit_names},
    parser::parse_file,
    source::SourceMap,
    type_checking::{
        BuiltinType, CompilationUnitTypes, UnitCallTarget, UnitTypeKind,
        check_compilation_unit_types, standard_environments,
    },
};

const MATH_TEXT: &str = include_str!("../../lang-std/koven/math/math.ko");

/// 以宿主相同的授权组合加载真实 math 源，`application` 为用户源。
fn unit(application: &str) -> CompilationUnitTypes {
    let mut sources = SourceMap::new();
    let math = sources
        .add_source("koven-std/koven/math/math.ko", MATH_TEXT)
        .unwrap();
    let app = sources.add_source("app.ko", application).unwrap();
    let parsed = [math, app].map(|id| parse_file(&sources, &lex(&sources, id).unwrap()).unwrap());
    for file in &parsed {
        assert!(file.diagnostics().is_empty(), "{:?}", file.diagnostics());
    }
    let (environment, mut types) = standard_environments();
    types.authorize_math_source(&sources, math).unwrap();
    types
        .authorize_range_extension_source(&sources, math)
        .unwrap();
    let inputs = [
        SourceUnitInput::new("std", "koven/math/math.ko", math, &parsed[0]),
        SourceUnitInput::new("app", "app/Main.ko", app, &parsed[1]),
    ];
    let index = index_compilation_unit(&sources, &inputs).unwrap();
    let names = resolve_compilation_unit_names(&sources, &inputs, &index, &environment)
        .unwrap()
        .validate()
        .unwrap();
    check_compilation_unit_types(&sources, &inputs, &names, &types).unwrap()
}

fn codes(unit: &CompilationUnitTypes) -> Vec<String> {
    unit.diagnostics()
        .iter()
        .map(|d| d.code().to_string())
        .collect()
}

/// 已发布 receiver 调用所选 `pow` 重载的 (receiver, 形参) 内建类型，按源码顺序。
fn selected_pow_overloads(unit: &CompilationUnitTypes) -> Vec<(BuiltinType, BuiltinType)> {
    let builtin = |ty| match unit.signatures().types().get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => *builtin,
        other => panic!("pow overloads use builtin types only, found {other:?}"),
    };
    let mut calls = unit
        .calls()
        .iter()
        .filter(|call| call.receiver().is_some())
        .filter_map(|call| match call.target() {
            UnitCallTarget::Declaration(id) => unit
                .signatures()
                .declaration(id)
                .and_then(|d| d.callable())
                .filter(|c| c.name() == "pow" && c.trusted_extension().is_some())
                .map(|c| {
                    let receiver = c.trusted_extension().unwrap().receiver_type();
                    (
                        call.expression(),
                        (
                            builtin(receiver),
                            builtin(c.parameters().last().unwrap().ty()),
                        ),
                    )
                }),
            _ => None,
        })
        .collect::<Vec<_>>();
    calls.sort_by_key(|(expression, _)| *expression);
    calls.into_iter().map(|(_, types)| types).collect()
}

#[test]
fn pow_is_invisible_until_koven_math_is_imported() {
    // 未 import 时与不存在相同：不发布 receiver 调用（未解析成员在此阶段 deferred，CLI 报 L0165）。
    let hidden = unit("package app\nfun run(): Double = 2.0.pow(2.0)");
    assert!(selected_pow_overloads(&hidden).is_empty());
    for import in ["import koven.math.pow", "import koven.math.*"] {
        let visible = unit(&format!(
            "package app\n{import}\nfun run(): Double = 2.0.pow(2.0)"
        ));
        assert!(
            visible.diagnostics().is_empty(),
            "{import}: {:?}",
            visible.diagnostics()
        );
        assert_eq!(
            selected_pow_overloads(&visible),
            [(BuiltinType::Double, BuiltinType::Double)]
        );
    }
}

/// 整数字面量不定型为 `Double`：`2.0.pow(3)` 选 `Int` 重载，`2.0.pow(3.0)` 选 `Double` 重载；
/// `Float` 同理，局部 receiver 与字面量 receiver 一致。
#[test]
fn pow_overloads_follow_the_argument_type() {
    let unit = unit(
        "package app\nimport koven.math.pow\n\
         fun run(x: Double, f: Float, n: Int): Unit {\n\
             val a = 2.0.pow(3)\n\
             val b = 2.0.pow(3.0)\n\
             val c = x.pow(n)\n\
             val d = 2.0f.pow(3)\n\
             val e = f.pow(0.5f)\n\
         }",
    );
    assert!(unit.diagnostics().is_empty(), "{:?}", unit.diagnostics());
    use BuiltinType::{Double, Float, Int};
    assert_eq!(
        selected_pow_overloads(&unit),
        [
            (Double, Int),
            (Double, Double),
            (Double, Int),
            (Float, Int),
            (Float, Float),
        ]
    );
}

/// 不做隐式 widening：`Float` receiver 配 `Double` 实参无适用重载；`Int` receiver 没有 `pow`
/// （未解析成员此阶段 deferred，CLI 报 L0080，见 native_cli/math.rs）。
#[test]
fn pow_rejects_mixed_widths_and_integer_receivers() {
    let mixed = unit("package app\nimport koven.math.pow\nfun run(): Float = 2.0f.pow(2.0)");
    assert_eq!(codes(&mixed), ["L0123"]);
    assert!(selected_pow_overloads(&mixed).is_empty());
    let integer = unit("package app\nimport koven.math.*\nfun run(): Int = 2.pow(3)");
    assert!(selected_pow_overloads(&integer).is_empty());
}

/// 用户同名顶层 `pow` 只影响普通名称 `pow(...)`，不遮蔽 wildcard 可见的扩展 `x.pow(...)`（Guide v0.100）；
/// exact import 与文件绑定冲突（L0150）在名字阶段报告，见 native_cli/math.rs。
#[test]
fn user_top_level_pow_does_not_shadow_the_extension() {
    let declaration = "fun pow(a: Int, b: Int): Int = a * b\n";
    let both = unit(&format!(
        "package app\nimport koven.math.*\n{declaration}fun run(): Double = 2.0.pow(pow(1, 3))"
    ));
    assert!(both.diagnostics().is_empty(), "{:?}", both.diagnostics());
    assert_eq!(
        selected_pow_overloads(&both),
        [(BuiltinType::Double, BuiltinType::Int)]
    );
}
