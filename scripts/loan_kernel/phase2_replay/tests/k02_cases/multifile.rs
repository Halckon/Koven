//! SPEC-1443：同名、同坐标的项目函数也须核对实际来源和同轮整单元的所有权事实。
use super::*;
use lang_frontend::{
    diagnostic::{DiagnosticDetail, Severity},
    ownership_checking::UnitCallArgumentOwnershipKind,
};

const TEMPLATE: &str = include_str!("project/Transfer.ko.in");

// SPEC-1480：沿逻辑文件和模板中的声明顺序投影。中立坐标没有文件身份，须在本轮原文件内还原。
fn project_diagnostics(
    snapshot: &UnitNameSnapshot,
    typed: &CompilationUnitTypes,
) -> Result<Vec<lang_frontend::diagnostic::Diagnostic>, String> {
    let sources = snapshot.sources();
    let names = snapshot.names();
    let mut diagnostics = vec![];
    for file in snapshot.parsed_files() {
        let text = sources
            .source_text(file.source_id())
            .map_err(host::message)?;
        for name in ["take", "transfer"] {
            let decl = host::function_in_source(names, file.source_id(), name)?;
            let f = output_host::Source {
                ast: file.ast(),
                names,
                typed,
                unit: decl.source_unit(),
            };
            let projection = project_function(text, f.ast, names, typed, decl)?;
            let input = projection.single()?;
            let (_, selected) = candidate::replay(sources, &f, input)?;
            diagnostics.extend(selected);
        }
    }
    Ok(diagnostics)
}

fn project(faults: [bool; 2], reverse: bool) -> Result<(), String> {
    let mut sources = SourceMap::new();
    let mut descriptors = vec![];
    let mut users = vec![];
    for i in if reverse { [1, 0] } else { [0, 1] } {
        let (package, peer) = [("a", "b"), ("b", "a")][i];
        let path = format!("{package}/Transfer.ko");
        let mut text = TEMPLATE
            .replace("@PACKAGE@", package)
            .replace("@PEER@", peer);
        if faults[i] {
            text = text.replace("send(y)", "send(x)");
        }
        let id = sources
            .add_source(format!("src/{path}"), text)
            .map_err(host::message)?;
        descriptors.push(UnitSourceDescriptor::new("src", path, id));
        users.push(id);
    }
    // 文件登记与分析输入均反转。预期结果仍按项目逻辑路径 a、b 核对。
    if reverse {
        users.reverse();
    }
    let (env, types) = standard_environments();
    let snapshot = analyze_unit_names(sources, descriptors, env).map_err(host::message)?;
    let typed = host::checked_types(&snapshot, &types)?.validate().unwrap();
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.validated_names().unwrap();
    let mut diagnostics = project_diagnostics(&snapshot, typed.types())?;
    let analyze = || {
        check_compilation_unit_ownership(sources, &inputs, names, &types, &typed)
            .map_err(host::message)
    };
    let owned = analyze()?;
    assert!(owned.is_compatible_with(&typed));
    assert_eq!(diagnostics.as_slice(), owned.diagnostics());
    if diagnostics.len() == 2 {
        // 两条诊断只有文件身份不同，交换后所有字节坐标仍然相同。
        diagnostics.swap(0, 1);
        assert_ne!(diagnostics.as_slice(), owned.diagnostics());
        diagnostics.swap(0, 1);
    }
    if let Some(first) = diagnostics.first_mut() {
        first.add_note("unexpected detail").map_err(host::message)?;
        assert_ne!(diagnostics.as_slice(), owned.diagnostics());
    }
    let observe = |owned| shadow_for(&snapshot, typed.types(), &users, owned);
    let mut rows = observe(&owned);
    let expected = expected_report(&users, faults);
    assert!(matches_report(&owned, &rows, &expected));
    check_product(&snapshot, typed.types(), &owned, &users, faults)?;

    // 任一文件即使有两条看似完整的同意记录，也不能替代整份报告。
    for file in rows.chunks_exact(2) {
        assert!(!matches_report(&owned, file, &expected));
    }
    rows.swap(0, 2);
    assert!(
        !matches_report(&owned, &rows, &expected),
        "wrong take declaration"
    );
    rows.swap(0, 2);
    let other = analyze()?;
    assert!(!other.is_same_analysis(&owned));
    let mut stale = observe(&other);
    assert_eq!(stale[2].row, rows[2].row);
    std::mem::swap(&mut rows[2], &mut stale[2]);
    assert!(
        !matches_report(&owned, &rows, &expected),
        "cross-analysis splice"
    );
    Ok(())
}

// 固定见证的期望位置来自源码模板。拒绝影响同一单元内两个包的全部正式清理。
fn expected_report(users: &[SourceId], faults: [bool; 2]) -> Vec<K02ShadowFunction> {
    users
        .iter()
        .zip(faults)
        .flat_map(|(&id, bad)| {
            let outcome = |count| {
                if faults.contains(&true) {
                    AgreeAcceptedWithoutUnitDrops
                } else {
                    AgreeAcceptedAndCleanup {
                        lexical_drops: count,
                        immediate_releases: 0,
                    }
                }
            };
            [
                K02ShadowFunction {
                    source: id,
                    name: "take".into(),
                    start: 99,
                    end: 131,
                    outcome: outcome(1),
                },
                K02ShadowFunction {
                    source: id,
                    name: "transfer".into(),
                    start: 132,
                    end: 222,
                    outcome: if bad {
                        AgreeDiagnostics { rejected_count: 1 }
                    } else {
                        outcome(0)
                    },
                },
            ]
        })
        .collect()
}

fn check_product(
    snapshot: &UnitNameSnapshot,
    typed: &CompilationUnitTypes,
    owned: &CompilationUnitOwnership,
    users: &[SourceId],
    faults: [bool; 2],
) -> Result<(), String> {
    let sources = snapshot.sources();
    let accepted = !faults.contains(&true);
    let mut errors = vec![];
    assert_eq!(owned.call_argument_contracts().len(), 4);
    for (i, &user) in users.iter().enumerate() {
        let peer = users[1 - i];
        let take = host::function_in_source(snapshot.names(), user, "take")?;
        let target = host::function_in_source(snapshot.names(), peer, "take")?;
        let parameter = |id| {
            let signature = typed
                .signatures()
                .declaration(id)
                .unwrap()
                .callable()
                .unwrap();
            let [param] = signature.parameters() else {
                panic!("expected one take parameter")
            };
            param
        };
        let local = parameter(take.id());
        let remote = parameter(target.id());
        assert_ne!(local.ty(), remote.ty());
        let source = output_host::Source {
            ast: snapshot.parsed_files()[i].ast(),
            names: snapshot.names(),
            typed,
            unit: take.source_unit(),
        };
        assert_eq!(source.ast.source_id(), user);
        let formal = sources.span(peer, 108, 121).unwrap();
        assert_eq!(remote.span(), formal);
        assert_eq!(remote.mode(), ParameterMode::Value);
        let first = sources.span(user, 206, 207).unwrap();
        let last = sources.span(user, 218, 219).unwrap();
        if faults[i] {
            errors.push([last, first, formal]);
        }
        for (position, span) in [first, last].into_iter().enumerate() {
            let index = 2 * i + position;
            let arg = owned.call_argument_contracts()[index];
            assert_eq!(arg.argument_span(), span);
            assert_eq!(arg.parameter_span(), Some(formal));
            assert_eq!(arg.call().source_unit(), take.source_unit());
            assert_eq!(arg.argument().source_unit(), take.source_unit());
            let call = source.expression(arg.call().expression())?.span();
            assert_eq!(arg.call_span(), call);
            assert_eq!(
                call,
                sources
                    .span(user, span.start() - "send(".len(), span.end() + 1)
                    .unwrap()
            );
            assert_eq!(source.expression(arg.argument().expression())?.span(), span);
            let selected = typed.call(arg.call()).unwrap();
            assert_eq!(selected.target(), UnitCallTarget::Declaration(target.id()));
            let [mapping] = selected.arguments() else {
                return Err("expected one send argument".into());
            };
            assert_eq!(
                (
                    mapping.argument_index(),
                    mapping.parameter_index(),
                    arg.parameter_index()
                ),
                (0, 0, 0)
            );
            assert_eq!(mapping.mode(), ParameterMode::Value);
            assert_eq!(arg.kind(), UnitCallArgumentOwnershipKind::Value);
            // 两包的 Handle 名称、声明位置和可转移性相同，拒绝单元的恢复合同仍须匹配对端类型。
            let matches_parameter = |ty| {
                ty == remote.ty()
                    && ty == mapping.parameter_type()
                    && Some(ty) == typed.expression_type(arg.argument())
            };
            assert!(matches_parameter(arg.parameter_type()));
            assert!(
                !matches_parameter(local.ty()),
                "same-named local Handle substituted for the imported type"
            );
            if accepted {
                let delivery = &owned.value_deliveries()[index];
                assert_eq!(delivery.kind(), UnitValueDeliveryKind::Move);
                assert_eq!(delivery.call(), arg.call());
                assert_eq!(delivery.argument(), arg.argument());
                let symbol = source.named_symbol(arg.argument().expression())?;
                assert!(
                    delivery
                        .place()
                        .is_some_and(|p| p.is_root() && p.root() == symbol)
                );
                assert_eq!(delivery.span(), span);
                assert_eq!(delivery.parameter_span(), Some(formal));
            }
        }
        if accepted {
            let drop = &owned.drops()[i];
            let UnitDropPoint::AfterStatement(exit) = drop.point() else {
                return Err("missing function exit".into());
            };
            assert_eq!(exit.source_unit(), take.source_unit());
            assert_eq!(
                source.statement(exit.statement())?.span(),
                sources.span(user, 129, 131).unwrap()
            );
            assert_eq!(
                drop.target(),
                UnitDropTarget::Named(local.symbol().unwrap())
            );
            assert_eq!(drop.value_origin(), sources.span(user, 112, 113).unwrap());
            assert!(!drop.is_conditional_temporary());
        }
    }
    assert!(matches_errors(owned, &errors));
    if errors.is_empty() {
        assert_eq!(owned.value_deliveries().len(), 4);
        assert_eq!(owned.drops().len(), 2);
        assert!(owned.clone().validate().is_ok());
    } else {
        assert_unpublished(owned);
        for role in 0..3 {
            let old = errors[0][role];
            let decoy = users
                .iter()
                .copied()
                .find(|id| *id != old.source_id())
                .unwrap();
            errors[0][role] = sources.span(decoy, old.start(), old.end()).unwrap();
            assert!(
                !matches_errors(owned, &errors),
                "wrong diagnostic source for role {role}"
            );
            errors[0][role] = old;
        }
        if errors.len() == 2 {
            errors.reverse();
            assert!(!matches_errors(owned, &errors), "reordered diagnostics");
        }
    }
    Ok(())
}

fn matches_report(
    owned: &CompilationUnitOwnership,
    rows: &[Observation<'_>],
    expected: &[K02ShadowFunction],
) -> bool {
    rows.len() == expected.len()
        && rows
            .iter()
            .zip(expected)
            .all(|(actual, want)| &actual.row == want && actual.analysis.is_same_analysis(owned))
}

fn matches_errors(owned: &CompilationUnitOwnership, errors: &[[Span; 3]]) -> bool {
    owned.diagnostics().len() == errors.len()
        && owned
            .diagnostics()
            .iter()
            .zip(errors)
            .all(|(d, &[primary, prior, formal])| {
                let [
                    DiagnosticDetail::Label(moved),
                    DiagnosticDetail::Label(selected),
                ] = d.details()
                else {
                    return false;
                };
                d.severity() == Severity::Error
                    && d.code().to_string() == "L0131"
                    && d.primary_span() == primary
                    && moved.message() == "value was moved here"
                    && moved.span() == prior
                    && selected.message() == "selected parameter declared here"
                    && selected.span() == formal
            })
}

#[test]
fn same_coordinates_do_not_authorize_a_different_file_or_analysis() -> Result<(), String> {
    for reverse in [false, true] {
        for faults in [[false, false], [true, false], [false, true], [true, true]] {
            project(faults, reverse)?;
        }
    }
    Ok(())
}
