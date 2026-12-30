//! 独立内存文档直接进入共同 Unit 恢复链；URI 仅作展示和协议映射。

use std::{error::Error, fmt};

use lang_frontend::{
    analysis::{
        UnitNameAnalysisError, UnitNameSnapshot, UnitRecoveryAnalysisError, UnitSourceDescriptor,
        analyze_unit_names, analyze_unit_recovery, append_builtin_display,
    },
    diagnostic::Diagnostic,
    name_resolution::UnitDiagnosticOrderError,
    parser::Expression,
    source::{SourceError, SourceId, SourceMap},
    type_checking::{
        CompilationUnitTypes, DeferredReason, FinalTypeAdmissionError, TypeEnvironment,
        UnitExpressionId, UnitTypeKind, check_compilation_unit_types,
        complete_compilation_unit_types, standard_environments,
    },
};

use crate::{
    definition::DefinitionIndexError,
    unit_analysis_snapshot::{UnitAnalysisSnapshot, UnitAnalysisSnapshotError},
};

/// 测试缝：文本含此注释时分析确定性失败，使状态机测试不依赖某个真实的前端内部错误。
#[cfg(test)]
pub(crate) const INJECTED_FAILURE: &str = "//@inject-analysis-failure";

/// 保留原 SourceId 与共同 snapshot；无旧 checker fallback 或成功文档专用分支。
pub(crate) fn analyze(
    source_name: &str,
    text: &str,
) -> Result<(SourceId, UnitAnalysisSnapshot), AnalysisError> {
    #[cfg(test)]
    if text.contains(INJECTED_FAILURE) {
        return Err(AnalysisError::OutOfSync("injected failure".to_owned()));
    }
    let mut sources = SourceMap::new();
    let source = sources
        .add_source(source_name, text)
        .map_err(AnalysisError::Source)?;
    let (mut name_environment, type_environment) = standard_environments();
    let mut descriptors = vec![UnitSourceDescriptor::memory_document(source)];
    append_builtin_display(
        &mut sources,
        &mut descriptors,
        &mut name_environment,
        "koven-std",
    )
    .map_err(AnalysisError::Source)?;
    let names =
        analyze_unit_names(sources, descriptors, name_environment).map_err(AnalysisError::Names)?;
    let (typed, owned) = match analyze_unit_recovery(&names, &type_environment) {
        Ok((typed, owned)) => (typed, Some(owned)),
        Err(UnitRecoveryAnalysisError::Ownership(ownership_err)) => {
            let Some(validated) = names.validated_names() else {
                return Err(AnalysisError::Recovery(
                    UnitRecoveryAnalysisError::Ownership(ownership_err),
                ));
            };
            let inputs = names.inputs();
            let typed = check_compilation_unit_types(
                names.sources(),
                &inputs,
                validated,
                &type_environment,
            )
            .map_err(UnitRecoveryAnalysisError::Type)
            .map_err(AnalysisError::Recovery)?;
            if typed.diagnostics().is_empty() {
                return Err(AnalysisError::Recovery(
                    UnitRecoveryAnalysisError::Ownership(ownership_err),
                ));
            }
            (typed, None)
        }
        Err(error) => return Err(AnalysisError::Recovery(error)),
    };
    // names 已聚合 lexer/parser/index/import/name；每个阶段仅加入一次。
    let mut diagnostics = names.names().diagnostics().to_vec();
    diagnostics.extend_from_slice(typed.diagnostics());
    diagnostics.extend(bare_function_diagnostics(&names, &type_environment, &typed));
    if let Some(owned) = &owned {
        diagnostics.extend_from_slice(owned.diagnostics());
    }
    let snapshot =
        UnitAnalysisSnapshot::finish(names, Some(typed), owned, diagnostics).map_err(|error| {
            match error {
                UnitAnalysisSnapshotError::Diagnostic(error) => AnalysisError::Diagnostic(error),
                UnitAnalysisSnapshotError::Definition(error) => AnalysisError::Definition(error),
            }
        })?;
    Ok((source, snapshot))
}

/// 裸写函数名（如 `println`）只记录未完成类型，由最终准入报告；取回 `kovenc check` 的同一条诊断。
/// 主体已有诊断时它只是级联，不追加；准入的内部失败不影响编辑器功能。
/// 最终准入的其他诊断不在此发布。
pub(crate) fn bare_function_diagnostics(
    names: &UnitNameSnapshot,
    environment: &TypeEnvironment,
    typed: &CompilationUnitTypes,
) -> Vec<Diagnostic> {
    let Some(validated) = names.validated_names() else {
        return Vec::new();
    };
    if !typed.diagnostics().is_empty() {
        return Vec::new();
    }
    let Err(FinalTypeAdmissionError::Diagnostics(mut diagnostics)) =
        complete_compilation_unit_types(
            names.sources(),
            &names.inputs(),
            validated,
            environment,
            typed,
        )
    else {
        return Vec::new();
    };
    let units = names.names().index().source_units();
    diagnostics.retain(|diagnostic| {
        let span = diagnostic.primary_span();
        let file = names
            .parsed_files()
            .iter()
            .find(|file| file.source_id() == span.source_id());
        let unit = units
            .iter()
            .find(|unit| unit.source_id() == span.source_id());
        file.zip(unit).is_some_and(|(file, unit)| {
            file.ast().expressions().iter().any(|(id, node)| {
                node.span() == span
                    && matches!(node.payload(), Expression::Name)
                    && typed
                        .expression_type(UnitExpressionId::new(unit.id(), id))
                        .and_then(|ty| typed.types().get(ty))
                        .is_some_and(|kind| {
                            matches!(
                                kind,
                                UnitTypeKind::Deferred(DeferredReason::OverloadSelection)
                            )
                        })
            })
        })
    });
    diagnostics
}

/// 单文档 Unit 编排的内部失败。
#[derive(Debug)]
pub(crate) enum AnalysisError {
    Source(SourceError),
    Names(UnitNameAnalysisError),
    Recovery(UnitRecoveryAnalysisError),
    Diagnostic(UnitDiagnosticOrderError),
    Definition(DefinitionIndexError),
    /// 客户端文本未知，等待全文替换。
    OutOfSync(String),
}

impl fmt::Display for AnalysisError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => write!(formatter, "could not register LSP source: {error}"),
            Self::Names(error) => {
                write!(formatter, "unit name analysis failed internally: {error}")
            }
            Self::Recovery(error) => error.fmt(formatter),
            Self::Diagnostic(error) => {
                write!(formatter, "diagnostic ordering failed internally: {error}")
            }
            Self::Definition(error) => write!(formatter, "definition indexing failed: {error}"),
            Self::OutOfSync(reason) => {
                write!(
                    formatter,
                    "document text is out of sync until fully replaced: {reason}"
                )
            }
        }
    }
}

impl Error for AnalysisError {}

#[cfg(test)]
mod tests {
    use super::analyze;

    #[test]
    fn display_identity_and_operand_diagnostics_reach_the_document_snapshot() {
        let (_, analysis) = analyze(
            "file:///display.ko",
            r#"class Shown() : Display {
    override fun toString(): String = "shown"
}
fun tick(): Unit {}
fun entry(): Unit { println("${Shown()}"); println("${tick()}") }"#,
        )
        .unwrap();
        let [diagnostic] = analysis.diagnostics() else {
            panic!(
                "expected one interpolation diagnostic: {:?}",
                analysis.diagnostics()
            );
        };
        assert_eq!(diagnostic.code().to_string(), "L0085");
    }

    #[test]
    fn aggregates_diagnostics_from_every_frontend_stage_in_source_order() {
        let (_, analysis) = analyze(
            "file:///diagnostics.ko",
            "#\nfun names(): Unit { missing }\nfun types(): Unit { val item: String = 1 }\n\
             class Resource()\nfun take(own resource: Resource): Unit {}\n\
             fun moves(own resource: Resource): Unit {\nval first = take(resource)\nval second = take(resource)\n}",
        )
        .expect("analysis must succeed internally");
        let codes = analysis
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code().to_string())
            .collect::<Vec<_>>();

        assert!(codes.iter().any(|code| code == "L0001"), "{codes:?}");
        assert!(codes.iter().any(|code| code == "L0080"), "{codes:?}");
        assert!(codes.iter().any(|code| code == "L0084"), "{codes:?}");
        assert!(codes.iter().any(|code| code == "L0131"), "{codes:?}");
        assert!(
            analysis
                .diagnostics()
                .windows(2)
                .all(|pair| pair[0].primary_span().start() <= pair[1].primary_span().start())
        );
    }

    #[test]
    fn standard_analysis_environment_accepts_core_containers_and_capabilities() {
        let (_, analysis) = analyze(
            "file:///containers.ko",
            "fun values(): Unit { val items: List<Int> = listOf(1, 2) }\n\
             fun <T: Copyable> copy(own item: T): Unit {}",
        )
        .expect("analysis must succeed internally");

        assert!(
            analysis.diagnostics().is_empty(),
            "{:?}",
            analysis.diagnostics()
        );
    }
}
