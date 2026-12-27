//! SPEC-1445：三步整根操作独立成单元，沿用原有逐实例核对，不扩充准入清单。
use super::*;
use std::collections::BTreeSet;

// 只取三次操作做去重键。变更函数名不能掩盖重复的操作序列。
// 同时锁定构造标记，便于直接将内核实例构造点和原生析构输出对照。
fn operations(case: &sequence::Case) -> String {
    let function = &case.function;
    let lines: Vec<_> = function.lines().map(str::trim).collect();
    let [
        header,
        r#"var a = Handle("1")"#,
        r#"var b = Handle("2")"#,
        first,
        second,
        third,
        "}",
    ] = lines.as_slice()
    else {
        panic!("expected two initializers and exactly three steps: {function}");
    };
    assert_eq!(*header, format!("fun {}(): Unit {{", case.name));
    let steps = [*first, *second, *third];
    for (index, op) in steps.into_iter().enumerate() {
        let id = 3 + index;
        assert!(
            matches!(op, "take(a)" | "take(b)")
                || op == format!(r#"a = Handle("{id}")"#)
                || op == format!(r#"b = Handle("{id}")"#)
        );
    }
    steps.join("\n")
}

#[test]
fn two_mutable_roots_keep_each_instance_and_original_move() -> Result<(), String> {
    let mut counts = [0; 3];
    let mut moves = 0;
    let mut drops = 0;
    let mut sequences = BTreeSet::new();
    for case in sequence::cases() {
        assert!(
            sequences.insert(operations(&case)),
            "repeated operations in {}",
            case.name
        );
        let source = format!("{}{}", sequence::PRELUDE, case.function);
        with_source(&source, |unit| {
            let names = ["take", case.name.as_str()];
            let expected = references(unit, &names)?;
            let owned = unit.observe()?;
            let rows = shadow(unit, &owned);
            let [take, caller] = rows.as_slice() else {
                return Err("expected only take and its caller".into());
            };
            for (obs, name) in rows.iter().zip(names) {
                let (_, span) = source_and_declaration(unit, &unit.function(name)?)?;
                assert!(obs.analysis.is_same_analysis(&owned));
                assert_eq!(obs.row.name, name);
                assert_eq!(obs.row.source, span.source_id());
                assert_eq!((obs.row.start, obs.row.end), (span.start(), span.end()));
            }
            let evidence = compare_product(unit, &expected, owned.clone())?;
            let trial = &expected[1];
            counts[trial.errors.len()] += 1;
            assert_eq!(trial.errors.is_empty(), case.drops.is_some());
            if let Some(order) = &case.drops {
                let cleanup = |lexical_drops| AgreeAcceptedAndCleanup {
                    lexical_drops,
                    immediate_releases: 0,
                };
                assert_eq!(take.row.outcome, cleanup(1));
                assert_eq!(caller.row.outcome, cleanup(trial.drops.len()));
                assert_eq!(evidence, [Checked(1), Checked(trial.drops.len())]);
                let input = projected(unit, &unit.function(&case.name)?)?.input;
                let events = lang_frontend_kernel::cleanup::trace::replay(&input, &[0])
                    .map_err(|e| format!("{e:?}"))?;
                // 直线单块里声明和每步操作各占一个语句位置，构造标记从 1 开始。
                let actual: Vec<_> = events
                    .iter()
                    .map(|e| u8::try_from(e.instance.site.init_index + 1).unwrap())
                    .collect();
                assert_eq!(&actual, order, "{}", case.function);
                moves += trial.moves.len();
                drops += trial.drops.len();
            } else {
                let rejected_count = trial.errors.len();
                assert_eq!(take.row.outcome, AgreeAcceptedWithoutUnitDrops);
                assert_eq!(caller.row.outcome, AgreeDiagnostics { rejected_count });
                assert_eq!(evidence, [MissingUnitDrops, Rejected(rejected_count)]);
                assert_unpublished(&owned);
                for &(code, primary, prior, formal) in &trial.errors {
                    assert_eq!(code, "L0131");
                    assert!(prior.end <= primary.start);
                    assert_eq!(
                        &source[primary.start..primary.end],
                        &source[prior.start..prior.end]
                    );
                    assert!(trial.moves.iter().any(
                        |&(_, _, _, arg, param)| bytes(arg) == prior && bytes(param) == formal
                    ));
                }
            }
            Ok(())
        })
        .map_err(|e| format!("{}: {e}", case.function))?;
    }
    assert_eq!(sequences.len(), 64);
    assert_eq!(counts, [46, 16, 2]);
    assert_eq!((moves, drops), (52, 126));
    Ok(())
}

// SPEC-1446：只去掉析构器。每个根的构造次数减成功移出次数，等于该根的释放次数。
// 纯移动值可提前释放，不将词法资源的清理时刻和顺序套用到这组对照。
#[test]
fn pure_overwrites_keep_release_counts_per_root() -> Result<(), String> {
    let prelude = sequence::PRELUDE.replace(" { deinit() { println(this.id) } }", "");
    let mut counts = [0; 3];
    let mut sequences = BTreeSet::new();
    let mut releases = 0;
    for case in sequence::cases() {
        let steps = operations(&case);
        assert!(sequences.insert(steps.clone()));
        let source = format!("{prelude}{}", case.function);
        with_source(&source, |unit| {
            let body = unit.function(&case.name)?;
            let facts = body.facts();
            let input = projected(unit, &body)?.input;
            assert_eq!(input.locals.len(), 2);
            let owned = unit.observe()?;
            let rows = shadow(unit, &owned);
            let [take, caller] = rows.as_slice() else {
                return Err("expected take and trial".into());
            };
            assert_eq!(take.row.name, "take");
            assert_eq!(caller.row.name, case.name);
            let mut total = 0;
            for (index, root) in ["a", "b"].into_iter().enumerate() {
                let at = source.find(&format!("var {root}")).unwrap() + 4;
                let name = unit
                    .snapshot
                    .sources()
                    .span(facts.ast.source_id(), at, at + 1)
                    .map_err(host::message)?;
                let symbol = facts.symbol_at(name, SymbolKind::Variable)?;
                let ty = facts.typed.symbol_type(symbol).ok_or("untyped root")?;
                assert_eq!(host::type_class(facts.typed, ty)?, TypeClass::PureMoveOnly);
                assert_eq!(input.types[input.locals[index].ty], TypeClass::PureMoveOnly);
                if case.drops.is_some() {
                    let created = 1 + steps.matches(&format!("{root} = ")).count();
                    let moved = steps.matches(&format!("take({root})")).count();
                    let expected = created - moved;
                    assert_eq!(
                        owned
                            .drops()
                            .iter()
                            .filter(|d| d.target() == UnitDropTarget::Named(symbol))
                            .count(),
                        expected
                    );
                    total += expected;
                }
            }
            let rejected_count = owned.diagnostics().len();
            counts[rejected_count] += 1;
            if let Some(order) = &case.drops {
                let cleanup = |immediate_releases| AgreeAcceptedAndCleanup {
                    lexical_drops: 0,
                    immediate_releases,
                };
                assert_eq!(take.row.outcome, cleanup(1));
                assert_eq!(caller.row.outcome, cleanup(total), "{}", case.function);
                assert_eq!(owned.drops().len(), total + 1);
                assert_eq!(order.len(), total + owned.value_deliveries().len());
                assert!(owned.validate().is_ok());
                releases += total;
            } else {
                assert!(rejected_count > 0);
                assert_eq!(take.row.outcome, AgreeAcceptedWithoutUnitDrops);
                assert_eq!(caller.row.outcome, AgreeDiagnostics { rejected_count });
                assert_unpublished(&owned);
            }
            Ok(())
        })?;
    }
    assert_eq!(sequences.len(), 64);
    assert_eq!(counts, [46, 16, 2]);
    assert_eq!(releases, 126);
    Ok(())
}
