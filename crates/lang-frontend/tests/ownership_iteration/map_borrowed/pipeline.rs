//! 真实阶段链；失败不越过 final type admission，也不使其余普通源码短路。
use super::{
    Report,
    cases::Case,
    fixture::{Blocked, Fixture, LOGICAL_PATH, blocked, diagnostics, require_clean, sites},
    ownership_facts, type_facts,
};
use lang_frontend::{
    name_resolution::{
        SourceUnitInput, ValidatedCompilationUnitNames, index_compilation_unit,
        resolve_compilation_unit_names,
    },
    ownership_checking::{CompilationUnitOwnership, check_compilation_unit_ownership},
    type_checking::{
        CompilationUnitTypes, FinalTypeAdmissionError, TypeEnvironment,
        check_compilation_unit_types, complete_compilation_unit_types, standard_environments,
    },
};

#[derive(Clone, Copy, Debug)]
pub(super) enum Entry {
    Unit,
    MemoryUnit,
}

struct UnitAnalysis {
    names: ValidatedCompilationUnitNames,
    raw: CompilationUnitTypes,
    complete: Result<bool, FinalTypeAdmissionError>,
    owned: Result<Option<CompilationUnitOwnership>, String>,
}

struct Observed {
    fixture: Fixture,
    environment: TypeEnvironment,
    analysis: UnitAnalysis,
    report: Report,
}

pub(super) struct Observation<'a> {
    case: &'a Case,
    entry: Entry,
    result: Result<Observed, Blocked>,
}

fn record_complete(
    fixture: &Fixture,
    result: &Result<bool, FinalTypeAdmissionError>,
    report: &mut Report,
) {
    match result {
        Ok(same) => report.record("complete original identity", *same, same),
        Err(FinalTypeAdmissionError::Diagnostics(items)) => report.record(
            "complete language diagnostics",
            false,
            diagnostics(&fixture.sources, "complete", items),
        ),
        Err(FinalTypeAdmissionError::Internal(error)) => {
            report.record("complete INTERNAL", false, error);
        }
    }
}

pub(super) fn observe(case: &Case, entry: Entry) -> Observation<'_> {
    Observation {
        case,
        entry,
        result: analyze(case, entry),
    }
}

fn analyze(case: &Case, entry: Entry) -> Result<Observed, Blocked> {
    let fixture = Fixture::new(case.text)?;
    let sites = sites(&fixture, case)?;
    let (name_environment, environment) = standard_environments();
    let mut report = Report::default();
    report.record("lex/parse", true, fixture.file.source_id());
    report.note("actual AST sites", &sites);
    let sources = &fixture.sources;
    let file = &fixture.file;
    let inputs = [if matches!(entry, Entry::MemoryUnit) {
        SourceUnitInput::memory_document(file.source_id(), file)
    } else {
        SourceUnitInput::new("root", LOGICAL_PATH, file.source_id(), file)
    }];
    let index = index_compilation_unit(sources, &inputs)
        .map_err(|error| blocked("unit index infrastructure", error))?;
    require_clean(sources, "unit index", index.diagnostics())?;
    let names = resolve_compilation_unit_names(sources, &inputs, &index, &name_environment)
        .map_err(|error| blocked("unit names infrastructure", error))?;
    require_clean(sources, "unit names", names.diagnostics())?;
    let names = names
        .validate()
        .map_err(|error| blocked("unit names qualification", error.diagnostics()))?;
    report.record("names", true, names.names().source_units().len());
    let raw = check_compilation_unit_types(sources, &inputs, &names, &environment)
        .map_err(|error| blocked("unit raw infrastructure", error))?;
    report.record(
        "raw diagnostics",
        raw.diagnostics().is_empty(),
        diagnostics(sources, "raw", raw.diagnostics()),
    );
    type_facts::unit(case, &fixture, &sites, &names, &raw, &mut report);
    let complete = complete_compilation_unit_types(sources, &inputs, &names, &environment, &raw)
        .map(|complete| complete.is_same_analysis(&raw));
    record_complete(&fixture, &complete, &mut report);
    let (raw, owned) = if raw.diagnostics().is_empty() && matches!(complete, Ok(true)) {
        match raw.validate() {
            Ok(typed) => {
                report.record("basic type qualification", true, "original typed product");
                let owned = check_compilation_unit_ownership(
                    sources,
                    &inputs,
                    &names,
                    &environment,
                    &typed,
                )
                .map(|owned| {
                    report.record(
                        "ownership typed identity",
                        owned.is_compatible_with(&typed),
                        "original validated types",
                    );
                    ownership_facts::unit(
                        case,
                        &fixture,
                        &sites,
                        &names,
                        typed.types(),
                        &owned,
                        &mut report,
                    );
                    // validate 消费后解包同一真实产物，不重新分析或 clone facts。
                    match owned.validate() {
                        Ok(qualified) => {
                            report.record(
                                "ownership basic qualification",
                                case.expected.is_success(),
                                "accepted",
                            );
                            qualified.into_ownership()
                        }
                        Err(owned) => {
                            report.record(
                                "ownership basic qualification",
                                !case.expected.is_success(),
                                "rejected",
                            );
                            *owned
                        }
                    }
                })
                .map(Some)
                .map_err(|error| format!("{error:?}"));
                (typed.into_types(), owned)
            }
            Err(raw) => {
                report.record("basic type qualification", false, raw.diagnostics());
                (*raw, Ok(None))
            }
        }
    } else {
        (raw, Ok(None))
    };
    match &owned {
        Ok(Some(_)) => report.record("ownership reached", true, "original qualified unit"),
        Ok(None) => report.record(
            "OWNERSHIP_NOT_REACHED",
            false,
            "raw/complete/basic admission failed",
        ),
        Err(error) => report.record("ownership INTERNAL", false, error),
    }
    let analysis = UnitAnalysis {
        names,
        raw,
        complete,
        owned,
    };
    Ok(Observed {
        fixture,
        environment,
        analysis,
        report,
    })
}

impl Observation<'_> {
    pub(super) fn assess(&self) -> (bool, String) {
        let label = format!("{}/{:?}", self.case.label, self.entry);
        let observed = match &self.result {
            Ok(observed) => observed,
            Err(error) => {
                return (
                    false,
                    format!(
                        "{label}: BLOCKED {}: {}\nSOURCE {:?}",
                        error.stage, error.detail, self.case.text
                    ),
                );
            }
        };
        let fixture = &observed.fixture;
        let retained_source = fixture.lexed.source_id() == fixture.file.source_id();
        let analysis = &observed.analysis;
        let (identity, phase2, internal, reached) = {
            let inputs = [if matches!(self.entry, Entry::MemoryUnit) {
                SourceUnitInput::memory_document(fixture.file.source_id(), &fixture.file)
            } else {
                SourceUnitInput::new(
                    "root",
                    LOGICAL_PATH,
                    fixture.file.source_id(),
                    &fixture.file,
                )
            }];
            (
                analysis.raw.is_compatible_with(
                    &fixture.sources,
                    &inputs,
                    &analysis.names,
                    &observed.environment,
                ),
                analysis.raw.diagnostics().is_empty() && matches!(analysis.complete, Ok(true)),
                matches!(analysis.complete, Err(FinalTypeAdmissionError::Internal(_)))
                    || analysis.owned.is_err(),
                matches!(analysis.owned, Ok(Some(_))),
            )
        };
        let passed = identity && retained_source && observed.report.passed();
        let status = if internal {
            "INTERNAL"
        } else if !phase2 {
            "PHASE_2_REJECTED / OWNERSHIP_NOT_REACHED"
        } else if !reached {
            "OWNERSHIP_NOT_REACHED"
        } else if passed {
            "TARGET_MET"
        } else {
            "CONTRACT_TARGET_FAILED"
        };
        (
            passed,
            format!(
                "{label}: {status} retained_source={retained_source} retained_analysis_identity={identity}\nSOURCE {:?}\nCHECKS {:#?}\nDETAILS {}",
                self.case.text,
                observed.report.checks,
                observed.report.details.join("\n")
            ),
        )
    }
}

/// 新普通 query 只借用原观察；不重新分析、消费资格、克隆或改写事实。
pub(super) struct Inspection<'a> {
    pub(super) fixture: &'a Fixture,
    pub(super) names: &'a ValidatedCompilationUnitNames,
    pub(super) typed: &'a CompilationUnitTypes,
    pub(super) owned: Option<&'a CompilationUnitOwnership>,
}

impl Observation<'_> {
    pub(super) fn inspect(&self) -> Result<Inspection<'_>, &Blocked> {
        let observed = self.result.as_ref()?;
        let analysis = &observed.analysis;
        Ok(Inspection {
            fixture: &observed.fixture,
            names: &analysis.names,
            typed: &analysis.raw,
            owned: analysis.owned.as_ref().ok().and_then(Option::as_ref),
        })
    }
}
