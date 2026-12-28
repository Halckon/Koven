//! SPEC-1476：整单元证据不能由同源的其他函数或不同类别的清理替代。
use super::*;
use lang_frontend::ownership_checking::CompilationUnitOwnership;
use std::rc::Rc;

// 同一份源码可多次分析。同一单元的凭据必须出自一次完整比对。
#[derive(Clone, Debug)]
pub(super) struct Verified {
    input: u64,
    comparison: Rc<()>,
    function: String,
    outcome: Evidence,
}

impl Verified {
    pub(super) fn input(&self) -> u64 {
        self.input
    }

    pub(super) fn outcome(&self) -> Evidence {
        self.outcome
    }
}

pub(super) fn verify(source: &str, names: &[&str]) -> Result<Vec<Verified>, String> {
    with_source(source, |unit| verify_product(unit, names, unit.observe()?))
}

pub(super) fn verify_product(
    unit: &call_graph::Unit<'_>,
    names: &[&str],
    owned: CompilationUnitOwnership,
) -> Result<Vec<Verified>, String> {
    let rows = references(unit, names)?;
    let outcomes = compare_product(unit, &rows, owned)?;
    let user = unit.snapshot.parsed_files()[0].source_id();
    let sources = unit.snapshot.sources();
    let input = fingerprint(sources.source_text(user).map_err(host::message)?);
    let comparison = Rc::new(());
    rows.into_iter()
        .zip(outcomes)
        .map(|(row, outcome)| {
            // 从核过投影的声明读取名字，保留 SourceMap 对声明区间的身份检查。
            let function = sources.slice(row.name_span).map_err(host::message)?;
            Ok(Verified {
                input,
                comparison: Rc::clone(&comparison),
                function: function.to_owned(),
                outcome,
            })
        })
        .collect()
}

// 只有原路径、原函数都有完整证据才允许准入。拆出的 take 不能替代原单元。
pub(super) fn admitted(cases: &[Unit], rows: &[(&str, &str, Verified)]) -> bool {
    let mut actual = rows.iter();
    for unit in cases {
        let mut comparison = None;
        for (name, scope, outcome) in &unit.rows {
            if *scope != Required {
                continue;
            }
            let Some(&(path, function, ref evidence)) = actual.next() else {
                return false;
            };
            if path != unit.path
                || function != name
                || evidence.input != unit.input
                || evidence.function != *name
                || !Rc::ptr_eq(
                    comparison.get_or_insert(&evidence.comparison),
                    &evidence.comparison,
                )
            {
                return false;
            }
            match (outcome, &evidence.outcome) {
                (AgreeDiagnostics { rejected_count }, Rejected(n)) if rejected_count == n => {}
                (
                    AgreeAcceptedAndCleanup {
                        lexical_drops: 0,
                        immediate_releases: 0,
                    },
                    NoDropDue(_),
                ) => {}
                (
                    AgreeAcceptedAndCleanup {
                        lexical_drops,
                        immediate_releases,
                    },
                    Checked(lexical, immediate),
                ) if lexical_drops == lexical && immediate_releases == immediate => {}
                _ => return false,
            }
        }
    }
    !rows.is_empty() && actual.next().is_none()
}

pub(super) fn receipt(cases: &[Unit], rows: &[(&str, &str, Verified)]) -> String {
    let entries = cases.iter().flat_map(|unit| &unit.rows);
    let required = entries
        .clone()
        .filter(|(_, scope, _)| *scope == Required)
        .count();
    let excluded = entries.count() - required;
    let mut cleanup = 0;
    let mut rejected = 0;
    let mut missing = vec![];
    for (path, name, evidence) in rows {
        match evidence.outcome() {
            Checked(..) | NoDropDue(_) => cleanup += 1,
            Rejected(_) => rejected += 1,
            MissingUnitDrops => missing.push(format!("{path}#{name}")),
        }
    }
    let missing = if missing.is_empty() {
        "-".to_owned()
    } else {
        missing.join(",")
    };
    let admitted = admitted(cases, rows);
    format!(
        "K02_REPLAY required={required} excluded={excluded} cleanup={cleanup} \
         rejected={rejected} missing={missing} admitted={admitted}"
    )
}

fn accepted(case: &Unit) -> Result<Vec<(&str, &str, Verified)>, String> {
    let names: Vec<_> = case.rows.iter().map(|(name, ..)| name.as_str()).collect();
    let evidence = verify(ACCEPTED, &names)?;
    Ok(names
        .into_iter()
        .zip(evidence)
        .map(|(name, row)| (case.path.as_str(), name, row))
        .collect())
}

#[test]
fn no_drop_evidence_belongs_to_the_replayed_declaration() -> Result<(), String> {
    let cases = manifest();
    let mut rows = accepted(&cases[0])?;
    assert!(admitted(&cases[..1], &rows));
    // 保留清单上的函数名和位置，只调换一次交付与两次交付的凭据。
    let [_, first, second, _] = rows.as_mut_slice() else {
        return Err("expected four accepted functions".into());
    };
    std::mem::swap(&mut first.2, &mut second.2);
    assert!(!admitted(&cases[..1], &rows));
    Ok(())
}

#[test]
fn identical_inputs_cannot_be_spliced_across_comparisons() -> Result<(), String> {
    let cases = manifest();
    let mut rows = accepted(&cases[0])?;
    let mut other = accepted(&cases[0])?;
    assert!(admitted(&cases[..1], &rows));
    assert!(admitted(&cases[..1], &other));
    std::mem::swap(&mut rows[1].2, &mut other[1].2);
    assert!(!admitted(&cases[..1], &rows));
    Ok(())
}

#[test]
fn lexical_and_immediate_cleanup_are_not_interchangeable() -> Result<(), String> {
    let mut cases = manifest();
    let [original, ..] = manifest();
    let rows = accepted(&original)?;
    assert!(admitted(&cases[..1], &rows));
    let AgreeAcceptedAndCleanup {
        lexical_drops,
        immediate_releases,
    } = &mut cases[0].rows[3].2
    else {
        return Err("expected mixed cleanup".into());
    };
    std::mem::swap(lexical_drops, immediate_releases);
    assert!(!admitted(&cases[..1], &rows));
    Ok(())
}

#[test]
fn admission_requires_a_nonempty_denominator() {
    assert!(!admitted(&[], &[]));
    assert!(!admitted(&manifest()[2..], &[]));
}
