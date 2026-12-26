//! SPEC-1410 / ADR-0048：只核对这批离线样本。影子能比较更宽的形态，不代表直线准入。
#[allow(dead_code)]
mod call_graph;
#[allow(dead_code)]
#[path = "baseline/compare.rs"]
mod compare;
#[path = "k02_cases/equivalence.rs"]
mod equivalence;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
#[path = "host/output.rs"]
mod output_host;

use K02Outcome::{AgreeAcceptedAndCleanup, AgreeAcceptedWithoutUnitDrops, AgreeDiagnostics};
use Scope::*;
use lang_frontend::{
    analysis::{UnitSourceDescriptor, analyze_unit_names},
    ownership_checking::{
        check_compilation_unit_ownership,
        kernel_projection::shadow::k02::{K02Outcome, k02_shadow_compare},
    },
    parser::{Expression, Item, Statement, SyntaxAst, VariableKind},
    source::{SourceMap, Span},
    type_checking::standard_environments,
};

#[derive(Debug, PartialEq, Eq)]
enum Scope {
    Required,
    Field,
    Borrow,
    Branch,
    Loop,
    Closure,
}

#[derive(Debug, PartialEq, Eq)]
struct Unit {
    path: String,
    input: u64,
    rows: Vec<(String, Scope, K02Outcome)>,
}

// 独立登记分母和输入，不能从本轮影子行反推。两个 take 同名，但只有一个单元可核对清理。
fn manifest() -> [Unit; 3] {
    let cleanup = |lexical_drops, immediate_releases| AgreeAcceptedAndCleanup {
        lexical_drops,
        immediate_releases,
    };
    let errors = |rejected_count| AgreeDiagnostics { rejected_count };
    [
        Unit {
            path: "k02_cases/accepted.ko".into(),
            input: 0x0490_1b32_edcc_55a6,
            rows: vec![
                ("take".into(), Required, cleanup(1, 0)),
                ("consumeWhole".into(), Required, cleanup(0, 0)),
                ("reinitialize".into(), Required, cleanup(0, 0)),
                ("multipleLocals".into(), Required, cleanup(2, 1)),
            ],
        },
        Unit {
            path: "k02_cases/rejected.ko".into(),
            input: 0xc6cf_0873_4e29_5a45,
            rows: vec![
                ("take".into(), Required, AgreeAcceptedWithoutUnitDrops),
                ("repeatedMove".into(), Required, errors(1)),
                ("interleavedErrors".into(), Required, errors(2)),
            ],
        },
        Unit {
            path: "k02_cases/excluded.ko".into(),
            input: 0xf22f_b26f_4b65_d999,
            rows: vec![
                ("field".into(), Field, cleanup(1, 0)),
                ("loan".into(), Borrow, cleanup(1, 0)),
                ("branch".into(), Branch, cleanup(2, 0)),
                ("loopBody".into(), Loop, cleanup(1, 0)),
                ("closure".into(), Closure, cleanup(1, 0)),
            ],
        },
    ]
}

// 仅识别清单里五个反例的 AST 证据。未知输入必须先过清单身份核对，不能据此推断生产资格。
fn scope(ast: &SyntaxAst, function: Span) -> Scope {
    let inside = |s: Span| function.start() <= s.start() && s.end() <= function.end();
    for (_, item) in ast.items().iter().filter(|(_, n)| inside(n.span())) {
        if let Item::Variable {
            kind: VariableKind::BorrowVal(_),
            ..
        } = item.payload()
        {
            return Borrow;
        }
    }
    for (_, stmt) in ast.statements().iter().filter(|(_, n)| inside(n.span())) {
        if let Statement::While { .. } = stmt.payload() {
            return Loop;
        }
    }
    let mut scope = Required;
    for (_, expr) in ast.expressions().iter().filter(|(_, n)| inside(n.span())) {
        match expr.payload() {
            Expression::Lambda { .. } => return Closure,
            Expression::If { .. } => return Branch,
            Expression::Member { .. } => scope = Field,
            _ => {}
        }
    }
    scope
}

// 对整份源码做稳定 FNV-1a 校验，连同被调声明锁定，防止等结论的样本替换。
fn fingerprint(source: &str) -> u64 {
    source.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

fn replay(path: &str, text: &str) -> Unit {
    let mut sources = SourceMap::new();
    let user = sources.add_source(path, text).unwrap();
    let (env, types) = standard_environments();
    let snapshot = analyze_unit_names(
        sources,
        vec![UnitSourceDescriptor::memory_document(user)],
        env,
    )
    .unwrap();
    let typed = host::checked_types(&snapshot, &types)
        .unwrap()
        .validate()
        .unwrap();
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let owned = check_compilation_unit_ownership(sources, &inputs, names, &types, &typed).unwrap();
    let ast = snapshot.parsed_files()[0].ast();
    let rows = k02_shadow_compare(
        sources,
        &inputs,
        names.names(),
        typed.types(),
        &[user],
        &owned,
    )
    .into_iter()
    .map(|row| {
        assert_eq!(row.source, user);
        let decl = host::function(names.names(), &row.name).unwrap();
        let span = ast.items().get(decl.root()).unwrap().span();
        assert_eq!((row.start, row.end), (span.start(), span.end()));
        (row.name, scope(ast, span), row.outcome)
    })
    .collect();
    let input = fingerprint(sources.source_text(user).unwrap());
    Unit {
        path: sources.source_name(user).unwrap().into(),
        input,
        rows,
    }
}

const ACCEPTED: &str = include_str!("k02_cases/accepted.ko");

#[test]
fn every_required_function_and_exclusion_matches_the_independent_manifest() {
    let actual = [
        replay("k02_cases/accepted.ko", ACCEPTED),
        replay(
            "k02_cases/rejected.ko",
            include_str!("k02_cases/rejected.ko"),
        ),
        replay(
            "k02_cases/excluded.ko",
            include_str!("k02_cases/excluded.ko"),
        ),
    ];
    assert_eq!(actual, manifest());
}

#[test]
fn same_name_and_outcome_cannot_substitute_for_reinitialization() {
    let changed = ACCEPTED.replace("    h = Handle(2)\n    take(h)\n", "");
    let replacement = replay("k02_cases/accepted.ko", &changed);
    let [expected, ..] = manifest();
    assert_eq!(replacement.rows, expected.rows);
    assert_ne!(replacement, expected);
}

#[test]
fn required_row_cannot_disappear_or_be_downgraded_to_an_exclusion() {
    let [expected, ..] = manifest();
    let mut actual = replay(&expected.path, ACCEPTED);
    assert_eq!(actual, expected);
    let index = actual
        .rows
        .iter()
        .position(|(name, ..)| name == "consumeWhole")
        .unwrap();
    let mut row = actual.rows.remove(index);
    assert_ne!(actual, expected, "missing comparison");
    row.1 = Branch;
    actual.rows.insert(index, row);
    assert_ne!(
        actual, expected,
        "false exclusion despite matching shadow outcome"
    );
    actual.rows[index].1 = Required;
    for outcome in [
        K02Outcome::FrontendUnsupported,
        K02Outcome::OutOfK02Scope {
            reason: "untracked".into(),
        },
        AgreeAcceptedWithoutUnitDrops,
    ] {
        actual.rows[index].2 = outcome;
        assert_ne!(actual, expected, "missing cleanup comparison");
    }
}
