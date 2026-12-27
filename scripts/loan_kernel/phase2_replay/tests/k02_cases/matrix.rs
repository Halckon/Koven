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
        let (errors, handed_off, cleaned) = compare_case(&case)?;
        counts[errors] += 1;
        if errors == 0 {
            moves += handed_off;
            drops += cleaned;
        }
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

#[test]
fn original_instances_survive_rebinding_and_self_assignment() -> Result<(), String> {
    let mut count = 0;
    for case in sequence::relocations() {
        assert!(case.drops.is_some());
        assert_eq!(compare_case(&case)?.0, 0);
        count += 1;
    }
    assert_eq!(count, 7);
    Ok(())
}

fn compare_case(case: &sequence::Case) -> Result<(usize, usize, usize), String> {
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

        assert_eq!(trial.errors.is_empty(), case.drops.is_some());
        if let Some(order) = &case.drops {
            let cleanup = |lexical_drops| AgreeAcceptedAndCleanup {
                lexical_drops,
                immediate_releases: 0,
            };
            assert_eq!(take.row.outcome, cleanup(1));
            assert_eq!(caller.row.outcome, cleanup(trial.drops.len()));
            assert_eq!(evidence, [Checked(1, 0), Checked(trial.drops.len(), 0)]);
            let input = projected(unit, &unit.function(&case.name)?)?.input;
            let events = lang_frontend_kernel::cleanup::trace::replay(&input, &[0])
                .map_err(|e| format!("{e:?}"))?;
            // 直线单块里声明和每步操作各占一个语句位置，构造标记从 1 开始。
            let actual: Vec<_> = events
                .iter()
                .map(|e| u8::try_from(e.instance.site.init_index + 1).unwrap())
                .collect();
            assert_eq!(&actual, order, "{}", case.function);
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
        Ok((trial.errors.len(), trial.moves.len(), trial.drops.len()))
    })
    .map_err(|e| format!("{}: {e}", case.function))
}

#[test]
fn moved_slot_points_to_the_last_successful_transfer() -> Result<(), String> {
    for steps in [
        "val tmp = a\n    take(a)",
        "b = a\n    take(a)",
        "b = a\n    a = b\n    b = a\n    take(a)",
        "b = a\n    a = Handle(\"4\")\n    val tmp = a\n    take(a)",
    ] {
        let source = format!(
            "{}fun bad(): Unit {{\n    var a = Handle(\"1\")\n    var b = Handle(\"2\")\n    {steps}\n}}\n",
            sequence::PRELUDE
        );
        with_source(&source, |unit| {
            let mut expected = references(unit, &["take", "bad"])?;
            let owned = unit.observe()?;
            assert_unpublished(&owned);
            let rows = shadow(unit, &owned);
            assert_eq!(rows[0].row.outcome, AgreeAcceptedWithoutUnitDrops);
            assert_eq!(rows[1].row.outcome, AgreeDiagnostics { rejected_count: 1 });
            assert_eq!(
                compare_product(unit, &expected, owned.clone())?,
                [MissingUnitDrops, Rejected(1)]
            );
            let [("L0131", primary, prior, _)] = expected[1].errors.as_mut_slice() else {
                return Err("missing original move".into());
            };
            assert_eq!(primary.start, source.rfind("take(a)").unwrap() + 5);
            assert_eq!(prior.start, source.rfind("= a\n").unwrap() + 2);
            let wrong = source.find("var a").unwrap() + 4;
            *prior = Site {
                start: wrong,
                end: wrong + 1,
            };
            assert!(compare_product(unit, &expected, owned).is_err());
            Ok(())
        })
        .map_err(|e| format!("{steps}: {e}"))?;
    }
    Ok(())
}

// 右值读取失败不提交写入。原目标仍可交付，或者仍指向它自己的首次移出。
// 此处赋值错误没有形参标签，不能套用只含 take 拒绝的清单。
#[test]
fn failed_source_read_preserves_both_slot_histories() -> Result<(), String> {
    for emptied in [false, true] {
        let drain = if emptied { "    take(b)\n" } else { "" };
        let source = format!(
            "{}fun bad(): Unit {{\n    var a = Handle(\"1\")\n    var b = Handle(\"2\")\n    take(a)\n{drain}    b = a\n    take(b)\n    take(a)\n}}\n",
            sequence::PRELUDE
        );
        with_source(&source, |unit| {
            let body = unit.function("bad")?;
            let input = projected(unit, &body)?.input;
            let formal = bytes(unit.function("take")?.signature().parameters()[0].span());
            let name = |start| Site {
                start,
                end: start + 1,
            };
            let a = name(source.find("take(a)").unwrap() + 5);
            let rhs = name(source.find("b = a").unwrap() + 4);
            let last = name(source.rfind("take(a)").unwrap() + 5);
            let assignment = 3 + usize::from(emptied);
            let reject = |statement, local, span, prior| LinearRejection {
                statement,
                local,
                span,
                code: "MOVE_UNAVAILABLE",
                conflict: None,
                prior_move: Some(prior),
            };
            let mut failures = vec![reject(assignment, 0, rhs, a)];
            let mut labels = vec![("L0131", rhs, a, None)];
            if emptied {
                let b = name(source.find("take(b)").unwrap() + 5);
                let retry = name(source.rfind("take(b)").unwrap() + 5);
                failures.push(reject(assignment + 1, 1, retry, b));
                labels.push(("L0131", retry, b, Some(formal)));
            }
            failures.push(reject(assignment + 2, 0, last, a));
            labels.push(("L0131", last, a, Some(formal)));
            let target = name(source.find("b = a").unwrap());
            let expr = Site {
                start: target.start,
                end: rhs.end,
            };
            let matches = |candidate: &Input| {
                transfer_matches(
                    &candidate.blocks[0].statements[assignment],
                    0,
                    1,
                    rhs,
                    Some((expr, target)),
                )
            };
            assert!(matches(&input));
            let (errors, candidate) =
                candidate::replay(unit.snapshot.sources(), body.facts(), &input)?;
            assert_eq!(errors, failures);
            let mut wrong = input.clone();
            let Op::ReplaceFrom { to, .. } = &mut wrong.blocks[0].statements[assignment].op else {
                return Err("missing assignment".into());
            };
            *to = 0;
            assert_eq!(linear_diagnostics(&wrong).unwrap(), failures);
            assert!(
                !matches(&wrong),
                "assignment to the wrong slot must not pass"
            );
            assert!(candidate::replay(unit.snapshot.sources(), body.facts(), &wrong).is_err());
            let owned = unit.observe()?;
            assert_eq!(candidate.as_slice(), owned.diagnostics());
            assert_unpublished(&owned);
            let rows = shadow(unit, &owned);
            assert_eq!(
                rows[1].row.outcome,
                AgreeDiagnostics {
                    rejected_count: failures.len()
                }
            );
            let user = unit.snapshot.parsed_files()[0].source_id();
            assert_eq!(
                compare::compare_observed(owned, user, labels.into_iter())?,
                compare::Comparison::Match
            );
            Ok(())
        })?;
    }
    Ok(())
}

#[test]
fn failed_binding_preserves_the_first_move_and_checks_the_new_slot() -> Result<(), String> {
    let source = format!(
        "{}fun bad(): Unit {{\n    val a = Handle(\"1\")\n    take(a)\n    val tmp = a\n    take(a)\n    val other = Handle(\"2\")\n}}\n",
        sequence::PRELUDE
    );
    with_source(&source, |unit| {
        let body = unit.function("bad")?;
        let mut input = projected(unit, &body)?.input;
        let name = |start| Site {
            start,
            end: start + 1,
        };
        let first = name(source.find("take(a)").unwrap() + 5);
        let rhs = name(source.find("= a\n").unwrap() + 2);
        let retry = name(source.rfind("take(a)").unwrap() + 5);
        assert!(transfer_matches(
            &input.blocks[0].statements[2],
            0,
            1,
            rhs,
            None
        ));
        let (errors, candidate) = candidate::replay(unit.snapshot.sources(), body.facts(), &input)?;
        let owned = unit.observe()?;
        assert_unpublished(&owned);
        assert_eq!(candidate.as_slice(), owned.diagnostics());
        let formal = bytes(unit.function("take")?.signature().parameters()[0].span());
        let labels = [
            ("L0131", rhs, first, None),
            ("L0131", retry, first, Some(formal)),
        ];
        assert_eq!(
            compare::compare_observed(owned, body.facts().ast.source_id(), labels.into_iter())?,
            compare::Comparison::Match
        );

        // 同时交换两个新槽，避免恢复后第二次初始化同槽使测试仅因图无效而通过。
        let Op::Transfer { to, .. } = &mut input.blocks[0].statements[2].op else {
            return Err("missing binding".into());
        };
        *to = 2;
        let Op::Init(other) = &mut input.blocks[0].statements[4].op else {
            return Err("missing other initializer".into());
        };
        assert_eq!(*other, 2);
        *other = 1;
        assert_eq!(linear_diagnostics(&input).unwrap(), errors);
        assert_eq!(
            lang_frontend_kernel::ownership::linear_binding_diagnostics(&input).unwrap(),
            errors
        );
        assert_eq!(
            candidate::replay(unit.snapshot.sources(), body.facts(), &input).unwrap_err(),
            "different destination of local binding"
        );
        Ok(())
    })
}

// SPEC-1483：失败绑定后的新名字仍可移出一次，后续拒绝应回指这次移出。
#[test]
fn failed_binding_recovers_a_fresh_move_history() -> Result<(), String> {
    for (steps, prior_tmp) in [
        ("take(tmp)", None),
        ("take(tmp)\n    take(tmp)", Some("tmp)")),
        (
            "val next = tmp\n    take(next)\n    take(tmp)",
            Some("tmp\n"),
        ),
    ] {
        let source = format!(
            "{}fun bad(): Unit {{\n    val a = Handle(\"1\")\n    take(a)\n    val tmp = a\n    {steps}\n    take(a)\n    val other = Handle(\"2\")\n}}\n",
            sequence::PRELUDE
        );
        with_source(&source, |unit| {
            let body = unit.function("bad")?;
            let input = projected(unit, &body)?.input;
            let owned = unit.observe()?;
            assert_unpublished(&owned);
            let formal = bytes(unit.function("take")?.signature().parameters()[0].span());
            let name = |start, len| Site {
                start,
                end: start + len,
            };
            let first = name(source.find("take(a)").unwrap() + 5, 1);
            let rhs = name(source.find("= a\n").unwrap() + 2, 1);
            let retry = name(source.rfind("take(a)").unwrap() + 5, 1);
            let mut labels = vec![("L0131", rhs, first, None)];
            if let Some(marker) = prior_tmp {
                let prior = name(source.find(marker).unwrap(), 3);
                let repeated = name(source.rfind("tmp)").unwrap(), 3);
                labels.push(("L0131", repeated, prior, Some(formal)));
            }
            labels.push(("L0131", retry, first, Some(formal)));
            let rejected_count = labels.len();
            assert_eq!(
                shadow(unit, &owned)[1].row.outcome,
                AgreeDiagnostics { rejected_count },
                "{steps}"
            );
            let (_, candidate) = candidate::replay(unit.snapshot.sources(), body.facts(), &input)?;
            assert_eq!(candidate.as_slice(), owned.diagnostics());
            assert_eq!(
                compare::compare_observed(owned, body.facts().ast.source_id(), labels.into_iter())?,
                compare::Comparison::Match
            );
            Ok(())
        })
        .map_err(|e| format!("{steps}: {e}"))?;
    }
    Ok(())
}

#[test]
fn transfer_must_identify_both_ends_even_if_types_match() -> Result<(), String> {
    let case = sequence::relocations()
        .find(|case| case.name == "swap")
        .unwrap();
    with_source(&format!("{}{}", sequence::PRELUDE, case.function), |unit| {
        let body = unit.function(&case.name)?;
        let mut projection = projected(unit, &body)?;
        check(unit, &body, &projection)?;
        let Op::ReplaceFrom { source, .. } = &mut projection.input.blocks[0].statements[3].op
        else {
            return Err("missing assignment".into());
        };
        source.name = Some(source.span);
        assert_eq!(
            check(unit, &body, &projection).err().as_deref(),
            Some("different transfer")
        );
        let mut projection = projected(unit, &body)?;
        let Op::Transfer { from, .. } = &mut projection.input.blocks[0].statements[2].op else {
            return Err("missing binding".into());
        };
        *from = 1;
        assert_eq!(
            check(unit, &body, &projection).err().as_deref(),
            Some("different transfer")
        );
        Ok(())
    })
}
