//! 同轮 compilation-unit frontend 到单一 native object 的 CLI 内部编排。

use std::{error::Error, fmt, path::Path};

use lang_codegen::{
    NativeObjectError, NativeUnitEntry, ResourceEntry, emit_native_const_owned_unit_object,
    emit_native_owned_unit_object, emit_native_prepared_loop_resource_unit_object,
    emit_native_prepared_mixed_loop_unit_object, emit_native_prepared_resource_unit_object,
};
use lang_frontend::{
    analysis::{
        BasicOwnershipOutcome, UnitNameAnalysisError, UnitNameSnapshot,
        analyze_final_basic_unit_ownership, complete_partial_resource_display_types,
        complete_unit_display_types,
    },
    ast::AstError,
    diagnostic::Diagnostic,
    lexer::LexerInternalError,
    name_resolution::{
        CompilationUnitInputError, CompilationUnitNameError, DeclarationVisibility, SourceUnit,
        SourceUnitInput, SymbolKind, UnitDiagnosticOrderError, ValidatedCompilationUnitNames,
        ordered_unit_diagnostics,
    },
    ownership_checking::{
        CompilationUnitOwnership, ConstEnabledOwnedUnit, MixedLoopCleanupProof,
        OwnershipCheckingError, ValidatedCompilationUnitOwnership,
        check_compilation_unit_constant_ownership, const_owned_compilation_unit_view,
        owned_compilation_unit_view, prepared_loop_resource_refine_view,
        prepared_resource_refine_view,
    },
    parser::{FunctionBody, FunctionForm, Item, ParserInternalError},
    source::{SourceError, SourceId, SourceMap},
    type_checking::{
        CompilationUnitTypeError, CompilationUnitTypes, ConstEnabledTypedUnit,
        FinalTypeAdmissionError, FinalTypeAdmissionInternalError, TypeEnvironment,
        UnitFinalTypeReceipt, UnitTypeKind, ValidatedCompilationUnitTypes,
        check_compilation_unit_types, complete_compilation_unit_types,
    },
};

use crate::{
    diagnostic_renderer::render_diagnostics_in_order,
    machine_diagnostic_renderer::render_machine_diagnostics_in_order,
};

/// CLI 内部共同 frontend、entry 或 object emission 失败。
#[derive(Debug)]
pub(crate) enum UnitBuildError {
    Source(SourceError),
    StandardSource(lang_frontend::type_checking::TypeCheckingError),
    Lexer(LexerInternalError),
    Parser(ParserInternalError),
    Input(CompilationUnitInputError),
    Name(CompilationUnitNameError),
    Type(CompilationUnitTypeError),
    TypeAdmission(FinalTypeAdmissionInternalError),
    Ownership(OwnershipCheckingError),
    DiagnosticOrder(UnitDiagnosticOrderError),
    DiagnosticRendering(String),
    FrontendDiagnostics { human: String, json: String },
    IncompleteOwnership,
    InvalidAst(AstError),
    ProjectEntry(ProjectEntryError),
    SingleEntry(SingleEntryError),
    TestEntry(String),
    MissingSingleSource,
    UnresolvedPackageIdentity,
    Codegen(NativeObjectError),
}

/// 单文件 driver 选择策略；不改变共同 frontend 或 native 语义。
#[derive(Clone, Copy, Debug)]
pub(crate) enum SingleEntrySelection<'a> {
    Explicit(&'a str),
    ConventionalMain,
}

/// 两种实际宿主只在 entry 选择上保留各自合同。
#[derive(Clone, Copy, Debug)]
pub(crate) enum UnitEntrySelection<'a> {
    Project {
        selector: &'a [String],
        root_sources: &'a [SourceId],
        resource_sources: Option<&'a crate::project_build::ProjectResourceSources>,
    },
    Single {
        source: SourceId,
        selection: SingleEntrySelection<'a>,
    },
    Test {
        entry: &'a TestEntry,
        resource_sources: Option<&'a crate::project_build::ProjectResourceSources>,
    },
}

/// 单文件入口选择操作错误，保留原完整消息。
#[derive(Debug)]
pub(crate) enum SingleEntryError {
    Missing(String),
    Ambiguous { name: String, count: usize },
    InvalidConventionalShape(String),
}

impl fmt::Display for SingleEntryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(name) => write!(formatter, "entry `{name}` was not found"),
            Self::Ambiguous { name, count } => {
                write!(
                    formatter,
                    "entry `{name}` is ambiguous ({count} candidates)"
                )
            }
            Self::InvalidConventionalShape(name) => write!(
                formatter,
                "entry `{name}` has no supported conventional shape; expected `fun {name}(): Unit` \
                 or `fun {name}(args: Array<String>): Unit`"
            ),
        }
    }
}

/// Project selector 的失败；可见性、body 和计数合同由该宿主保留。
#[derive(Debug)]
pub(crate) enum ProjectEntryError {
    Missing(String),
    Inaccessible(String),
    InvalidShape(String),
    Ambiguous { selector: String, count: usize },
}

impl fmt::Display for ProjectEntryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(selector) => write!(formatter, "entry `{selector}` was not found"),
            Self::Inaccessible(selector) => write!(formatter, "entry `{selector}` is private"),
            Self::InvalidShape(selector) => write!(
                formatter,
                "entry `{selector}` has no supported process shape; expected `fun {}(): Unit` or `fun {}(args: Array<String>): Unit`",
                selector.rsplit('.').next().unwrap_or(selector),
                selector.rsplit('.').next().unwrap_or(selector),
            ),
            Self::Ambiguous { selector, count } => write!(
                formatter,
                "entry `{selector}` is ambiguous ({count} valid candidates)"
            ),
        }
    }
}

impl fmt::Display for UnitBuildError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StandardSource(error) => {
                write!(formatter, "standard source binding failed: {error}")
            }
            Self::Source(error) => write!(formatter, "source setup failed: {error}"),
            Self::Lexer(error) => write!(formatter, "lexer failed: {error}"),
            Self::Parser(error) => write!(formatter, "parser failed: {error}"),
            Self::Input(error) => write!(formatter, "compilation-unit input failed: {error}"),
            Self::Name(error) => write!(formatter, "name resolution failed: {error}"),
            Self::Type(error) => write!(formatter, "type checking failed: {error}"),
            Self::TypeAdmission(error) => {
                write!(formatter, "final type admission failed: {error}")
            }
            Self::Ownership(error) => write!(formatter, "ownership checking failed: {error}"),
            Self::DiagnosticOrder(error) => {
                write!(formatter, "diagnostic ordering failed: {error}")
            }
            Self::DiagnosticRendering(error) => {
                write!(formatter, "diagnostic rendering failed: {error}")
            }
            Self::FrontendDiagnostics { .. } => {
                formatter.write_str("frontend produced diagnostics")
            }
            Self::IncompleteOwnership => {
                formatter.write_str("ownership analysis contains deferred codegen facts")
            }
            Self::InvalidAst(error) => write!(formatter, "entry AST is invalid: {error}"),
            Self::ProjectEntry(error) => error.fmt(formatter),
            Self::SingleEntry(error) => error.fmt(formatter),
            Self::TestEntry(detail) => formatter.write_str(detail),
            Self::UnresolvedPackageIdentity => {
                formatter.write_str("validated unit contains an unresolved package identity")
            }
            Self::MissingSingleSource => {
                formatter.write_str("single-file entry source is absent from compilation unit")
            }
            Self::Codegen(error) => write!(formatter, "{error}"),
        }
    }
}

impl Error for UnitBuildError {}

impl From<UnitNameAnalysisError> for UnitBuildError {
    fn from(error: UnitNameAnalysisError) -> Self {
        match error {
            UnitNameAnalysisError::Lexer(error) => Self::Lexer(error),
            UnitNameAnalysisError::Parser(error) => Self::Parser(error),
            UnitNameAnalysisError::Input(error) => Self::Input(error),
            UnitNameAnalysisError::Name(error) => Self::Name(error),
        }
    }
}

/// 全部共同 frontend gate 通过后的 typed/owned 产物；`check` 到此为止，build/run 继续 codegen。
pub(crate) struct CheckedUnit<'a> {
    names: &'a ValidatedCompilationUnitNames,
    products: CheckedProducts,
}

enum CheckedProducts {
    Basic {
        // Exact final-admission witness for this body, not just its signatures.
        final_types: UnitFinalTypeReceipt,
        typed: ValidatedCompilationUnitTypes,
        owned: ValidatedCompilationUnitOwnership,
    },
    // Exact native Refine retry. Not ordinary validated ownership.
    PreparedResource {
        typed: ValidatedCompilationUnitTypes,
        owned: Box<CompilationUnitOwnership>,
    },
    PreparedLoopResource {
        typed: ValidatedCompilationUnitTypes,
        owned: Box<CompilationUnitOwnership>,
    },
    PreparedMixedLoop {
        final_types: UnitFinalTypeReceipt,
        typed: ValidatedCompilationUnitTypes,
        owned: Box<CompilationUnitOwnership>,
        proof: Box<MixedLoopCleanupProof>,
    },
    Constant {
        typed: ConstEnabledTypedUnit,
        owned: ConstEnabledOwnedUnit,
    },
}

impl CheckedUnit<'_> {
    fn types(&self) -> &CompilationUnitTypes {
        match &self.products {
            CheckedProducts::Constant { typed, .. } => typed.types(),
            CheckedProducts::Basic { typed, .. }
            | CheckedProducts::PreparedResource { typed, .. }
            | CheckedProducts::PreparedLoopResource { typed, .. }
            | CheckedProducts::PreparedMixedLoop { typed, .. } => typed.types(),
        }
    }
}

/// 继续原名称 snapshot，执行 names、types、final type admission、ownership 与 validation；
/// 类型环境必须与建立该 snapshot 的标准环境同轮配对。不选择入口、不生成 object。
pub(crate) fn check_unit_frontend<'a>(
    snapshot: &'a UnitNameSnapshot,
    type_environment: &TypeEnvironment,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    check_unit_frontend_for(snapshot, type_environment, ResourceIntake::Disabled)
}

/// Source admission for both single-file check and native commands. The sealed
/// refinement facts permit frontend completion, not native entry or SSA success.
pub(crate) fn check_single_unit_frontend<'a>(
    snapshot: &'a UnitNameSnapshot,
    type_environment: &TypeEnvironment,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    check_unit_frontend_for(snapshot, type_environment, ResourceIntake::Single)
}

pub(crate) fn check_project_unit_frontend<'a>(
    snapshot: &'a UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    resource_sources: Option<&crate::project_build::ProjectResourceSources>,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    if let Some(sources) = resource_sources {
        check_unit_frontend_for(snapshot, type_environment, ResourceIntake::Project(sources))
    } else {
        check_unit_frontend(snapshot, type_environment)
    }
}

mod process_display;
mod resource_intake;
use resource_intake::ResourceIntake;
mod test_discovery;
pub(crate) use test_discovery::{TestEntry, TestSuite, discover_tests, emit_test_object};

/// 打开影子对照（`KOVEN_OWNERSHIP_SHADOW=1`）时，名称 snapshot 建立后的前端检查结束时向
/// stderr 输出一次对照报告（检查失败时也输出）；检查结果与诊断不变。词法、语法或装配阶段即失败
/// 的输入不进入本函数，不输出报告。
fn check_unit_frontend_for<'a>(
    snapshot: &'a UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    intake: ResourceIntake<'_>,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    if !crate::ownership_shadow::any_enabled() {
        return check_unit_frontend_with(snapshot, type_environment, intake, None);
    }
    let mut slot = crate::ownership_shadow::ShadowSlot::default();
    let result = check_unit_frontend_with(snapshot, type_environment, intake, Some(&mut slot));
    if crate::ownership_shadow::enabled() {
        eprint!(
            "{}",
            crate::ownership_shadow::render(snapshot.sources(), &slot.verdicts)
        );
    }
    if crate::ownership_shadow::k02_enabled() {
        eprint!(
            "{}",
            crate::ownership_shadow::render_k02(snapshot.sources(), &slot.k02)
        );
    }
    result
}

fn check_unit_frontend_with<'a>(
    snapshot: &'a UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    intake: ResourceIntake<'_>,
    mut shadow: Option<&mut crate::ownership_shadow::ShadowSlot>,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = snapshot.names();
    if !names.diagnostics().is_empty() {
        return Err(frontend_diagnostics(
            sources,
            names.index().source_units(),
            names.diagnostics(),
        )?);
    }
    let names = match snapshot.validated_names() {
        Some(names) => names,
        None => {
            return Err(frontend_diagnostics(
                sources,
                names.index().source_units(),
                names.diagnostics(),
            )?);
        }
    };
    let typed = check_compilation_unit_types(sources, &inputs, names, type_environment)
        .map_err(UnitBuildError::Type)?;
    let checked = check_typed_unit(
        snapshot,
        names,
        type_environment,
        typed,
        intake,
        shadow.as_deref_mut(),
    )?;
    let product_kind = match &checked.products {
        CheckedProducts::Basic { .. } => {
            lang_cli_kernel::unit_intake_gate::CheckedProductKind::Basic
        }
        CheckedProducts::Constant { .. } => {
            lang_cli_kernel::unit_intake_gate::CheckedProductKind::Constant
        }
        CheckedProducts::PreparedResource { .. } => {
            lang_cli_kernel::unit_intake_gate::CheckedProductKind::PreparedResource
        }
        CheckedProducts::PreparedLoopResource { .. } => {
            lang_cli_kernel::unit_intake_gate::CheckedProductKind::PreparedLoopResource
        }
        CheckedProducts::PreparedMixedLoop { .. } => {
            lang_cli_kernel::unit_intake_gate::CheckedProductKind::PreparedMixedLoop
        }
    };
    if !lang_cli_kernel::unit_intake_gate::should_run_display_completion(product_kind) {
        return Ok(checked);
    }
    let (typed, owned) = match &checked.products {
        CheckedProducts::Basic { typed, owned, .. } => (typed.types(), owned.ownership()),
        CheckedProducts::Constant { typed, owned } => (typed.types(), owned.ownership()),
        CheckedProducts::PreparedResource { .. }
        | CheckedProducts::PreparedLoopResource { .. }
        | CheckedProducts::PreparedMixedLoop { .. } => {
            unreachable!("sealed intakes filtered by unit_intake_gate");
        }
    };
    if let Some(completed) =
        complete_unit_display_types(sources, &inputs, names, type_environment, typed, owned)
            .map_err(UnitBuildError::Type)?
    {
        return check_typed_unit(snapshot, names, type_environment, completed, intake, shadow);
    }
    Ok(checked)
}

use process_display::{CheckedAttempt, check_typed_unit};

fn check_typed_unit_once<'a>(
    snapshot: &'a UnitNameSnapshot,
    names: &'a ValidatedCompilationUnitNames,
    type_environment: &TypeEnvironment,
    typed: lang_frontend::type_checking::CompilationUnitTypes,
    intake: ResourceIntake<'_>,
    shadow: Option<&mut crate::ownership_shadow::ShadowSlot>,
    retry_display: bool,
) -> Result<CheckedAttempt<'a>, UnitBuildError> {
    // 先清空上次（display completion 前）的结果：本次在所有权检查前失败或走常量分支时报告为
    // 未对照，而不是沿用已被替换的结果。
    let shadow = shadow.map(|slot| {
        slot.clear();
        slot
    });
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    if !typed.diagnostics().is_empty() {
        // SPEC-0890：调用实参内未知成员等 deferred 根因只在 final admission 报出（如 L0080）。
        // 已有主体诊断时仍运行该门，报告主体诊断与门新增的独立根因；门本身无法在 poisoned
        // 主体上完成时，回退为原主体诊断，不把内部错误暴露给用户。
        let diagnostics = match complete_compilation_unit_types(
            sources,
            &inputs,
            names,
            type_environment,
            &typed,
        ) {
            // 主体已有根因时，L0165“未完成”只是这些根因的级联，不追加。
            Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) => diagnostics
                .into_iter()
                .filter(|d| d.code().to_string() != "L0165" || typed.diagnostics().contains(d))
                .collect(),
            Ok(_) | Err(FinalTypeAdmissionError::Internal(_)) => typed.diagnostics().to_vec(),
        };
        return Err(frontend_diagnostics(
            sources,
            names.names().index().source_units(),
            &diagnostics,
        )?);
    }
    let final_types =
        match complete_compilation_unit_types(sources, &inputs, names, type_environment, &typed) {
            Ok(final_types) => final_types.to_owned_receipt(),
            Err(FinalTypeAdmissionError::Diagnostics(diagnostics)) => {
                return Err(frontend_diagnostics(
                    sources,
                    names.names().index().source_units(),
                    &diagnostics,
                )?);
            }
            Err(FinalTypeAdmissionError::Internal(error)) => {
                return Err(UnitBuildError::TypeAdmission(error));
            }
        };
    // 影子对照须在所有权检查取走 typed 之前借用它算出内核结果。
    let shadow = shadow.map(|slot| {
        let user = crate::standard_sources::user_source_ids(sources, &inputs);
        let verdicts = crate::ownership_shadow::enabled().then(|| {
            lang_frontend::ownership_checking::kernel_projection::shadow::kernel_verdicts(
                sources,
                &inputs,
                names.names(),
                &typed,
                &user,
            )
        });
        (user, verdicts, slot)
    });
    let outcome = analyze_final_basic_unit_ownership(
        sources,
        &inputs,
        names,
        type_environment,
        typed,
        &final_types,
    )
    .map_err(UnitBuildError::Ownership)?;
    finish_checked_unit(
        sources,
        &inputs,
        names,
        type_environment,
        final_types,
        outcome,
        intake,
        retry_display,
        shadow,
    )
}

// Keep the mutually exclusive validation and product construction out of
// the frame that calls the ordinary ownership traversal.
#[inline(never)]
// 各参数是互相独立的阶段产物，影子对照的内核结果须随所有权结果一起到达（SPEC-0960）。
#[allow(clippy::too_many_arguments)]
fn finish_checked_unit<'a>(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &'a ValidatedCompilationUnitNames,
    type_environment: &TypeEnvironment,
    final_types: UnitFinalTypeReceipt,
    outcome: (BasicOwnershipOutcome, Option<MixedLoopCleanupProof>),
    intake: ResourceIntake<'_>,
    retry_display: bool,
    shadow: Option<(
        Vec<SourceId>,
        Option<lang_frontend::ownership_checking::kernel_projection::shadow::KernelVerdicts>,
        &mut crate::ownership_shadow::ShadowSlot,
    )>,
) -> Result<CheckedAttempt<'a>, UnitBuildError> {
    let (outcome, mixed_loop) = outcome;
    let (typed, owned) = match outcome.into_result() {
        Ok(products) => products,
        // 常量单元走独立的常量所有权检查，不作对照（报告为未对照）。
        Err(typed) => {
            return check_constant_typed_unit(sources, inputs, names, type_environment, *typed)
                .map(CheckedAttempt::Continue);
        }
    };
    if let Some((user, verdicts, slot)) = shadow {
        if let Some(verdicts) = verdicts {
            slot.verdicts = Some(verdicts.compare(owned.diagnostics()));
        }
        if crate::ownership_shadow::k02_enabled() {
            slot.k02 = Some(
                lang_frontend::ownership_checking::kernel_projection::shadow::k02::k02_shadow_compare(
                    sources,
                    inputs,
                    names.names(),
                    typed.types(),
                    &user,
                    &owned,
                ),
            );
        }
    }
    if !owned.diagnostics().is_empty() {
        return Err(frontend_diagnostics(
            sources,
            names.names().index().source_units(),
            owned.diagnostics(),
        )?);
    }
    let owned = match owned.validate() {
        Ok(owned) => owned,
        Err(owned) => {
            if !matches!(intake, ResourceIntake::Disabled)
                && prepared_resource_refine_view(
                    sources,
                    inputs,
                    names,
                    type_environment,
                    &typed,
                    &owned,
                )
                .is_ok_and(|view| view.is_some_and(|view| intake.allows(&view)))
            {
                return Ok(CheckedAttempt::Continue(CheckedUnit {
                    names,
                    products: CheckedProducts::PreparedResource { typed, owned },
                }));
            }
            if !matches!(intake, ResourceIntake::Disabled)
                && prepared_loop_resource_refine_view(
                    sources,
                    inputs,
                    names,
                    type_environment,
                    &typed,
                    &owned,
                )
                .is_ok_and(|view| view.is_some_and(|view| intake.allows_loop(&view)))
            {
                return Ok(CheckedAttempt::Continue(CheckedUnit {
                    names,
                    products: CheckedProducts::PreparedLoopResource { typed, owned },
                }));
            }
            if let Some(proof) = mixed_loop
                && proof.validated_plan(&typed, &final_types, &owned).is_some()
            {
                return Ok(CheckedAttempt::Continue(CheckedUnit {
                    names,
                    products: CheckedProducts::PreparedMixedLoop {
                        final_types,
                        typed,
                        owned,
                        proof: Box::new(proof),
                    },
                }));
            }
            if retry_display
                && !matches!(intake, ResourceIntake::Disabled)
                && let Some(completed) = complete_partial_resource_display_types(
                    sources,
                    inputs,
                    names,
                    type_environment,
                    &typed,
                    &owned,
                )
                .map_err(UnitBuildError::Type)?
            {
                return Ok(CheckedAttempt::Break(Box::new(completed)));
            }
            return Err(UnitBuildError::IncompleteOwnership);
        }
    };
    Ok(CheckedAttempt::Continue(CheckedUnit {
        names,
        products: CheckedProducts::Basic {
            final_types,
            typed,
            owned,
        },
    }))
}

// Keep the constant-only alternatives off the ordinary admission path.
#[inline(never)]
fn check_constant_typed_unit<'a>(
    sources: &SourceMap,
    inputs: &[SourceUnitInput<'_>],
    names: &'a ValidatedCompilationUnitNames,
    type_environment: &TypeEnvironment,
    typed: CompilationUnitTypes,
) -> Result<CheckedUnit<'a>, UnitBuildError> {
    // 基础 capability 拒绝常量；交给 frontend 专用 gate，不从 AST 猜测能力。
    let typed = match typed.validate_constants() {
        Ok(typed) => typed,
        Err(typed) => {
            return Err(frontend_diagnostics(
                sources,
                names.names().index().source_units(),
                typed.diagnostics(),
            )?);
        }
    };
    let owned =
        check_compilation_unit_constant_ownership(sources, inputs, names, type_environment, &typed)
            .map_err(UnitBuildError::Ownership)?;
    if !owned.ownership().diagnostics().is_empty() {
        return Err(frontend_diagnostics(
            sources,
            names.names().index().source_units(),
            owned.ownership().diagnostics(),
        )?);
    }
    let owned = owned
        .validate()
        .map_err(|_| UnitBuildError::IncompleteOwnership)?;
    Ok(CheckedUnit {
        names,
        products: CheckedProducts::Constant { typed, owned },
    })
}

/// 共同 frontend gate 成功后才执行入口选择与 object emission。
pub(crate) fn emit_unit_object(
    snapshot: &UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    selection: UnitEntrySelection<'_>,
    object: &Path,
) -> Result<(), UnitBuildError> {
    let checked = match selection {
        UnitEntrySelection::Single { .. } => check_single_unit_frontend(snapshot, type_environment),
        UnitEntrySelection::Project {
            resource_sources, ..
        }
        | UnitEntrySelection::Test {
            resource_sources, ..
        } => check_project_unit_frontend(snapshot, type_environment, resource_sources),
    }?;
    let (replacement, entry) =
        process_display::complete_selected(snapshot, type_environment, selection, &checked)?;
    let checked = replacement.unwrap_or(checked);
    emit_resolved(
        snapshot,
        type_environment,
        selection,
        &checked,
        entry,
        object,
    )
}

fn emit_resolved(
    snapshot: &UnitNameSnapshot,
    type_environment: &TypeEnvironment,
    selection: UnitEntrySelection<'_>,
    checked: &CheckedUnit<'_>,
    entry: NativeUnitEntry,
    object: &Path,
) -> Result<(), UnitBuildError> {
    let sources = snapshot.sources();
    let inputs = snapshot.inputs();
    let names = checked.names;
    let source_units = names.names().index().source_units();
    match &checked.products {
        CheckedProducts::Constant { typed, owned } => {
            let unit = const_owned_compilation_unit_view(
                sources,
                &inputs,
                names,
                type_environment,
                typed,
                owned,
            )
            .map_err(|error| codegen_error(sources, source_units, error.into()))?;
            emit_native_const_owned_unit_object(&unit, entry, object)
                .map_err(|error| codegen_error(sources, source_units, error))
        }
        CheckedProducts::PreparedResource { typed, owned } => {
            let entry = match selection {
                UnitEntrySelection::Test { .. } => ResourceEntry::Test(entry.declaration()),
                _ => ResourceEntry::Process(entry),
            };
            emit_native_prepared_resource_unit_object(
                sources,
                &inputs,
                names,
                type_environment,
                typed,
                owned,
                entry,
                object,
            )
            .map_err(|error| codegen_error(sources, source_units, error))
        }
        CheckedProducts::PreparedLoopResource { typed, owned } => {
            emit_native_prepared_loop_resource_unit_object(
                sources,
                &inputs,
                names,
                type_environment,
                typed,
                owned,
                entry,
                object,
            )
            .map_err(|error| codegen_error(sources, source_units, error))
        }
        CheckedProducts::PreparedMixedLoop {
            final_types,
            typed,
            owned,
            proof,
        } => emit_native_prepared_mixed_loop_unit_object(
            sources,
            &inputs,
            names,
            type_environment,
            typed,
            owned,
            final_types,
            proof,
            entry,
            object,
        )
        .map_err(|error| codegen_error(sources, source_units, error)),
        CheckedProducts::Basic {
            final_types,
            typed,
            owned,
        } => {
            if !final_types.is_same_analysis(typed.types()) {
                return Err(UnitBuildError::TypeAdmission(
                    FinalTypeAdmissionInternalError::MismatchedAnalysisIdentity,
                ));
            }
            let unit = owned_compilation_unit_view(
                sources,
                &inputs,
                names,
                type_environment,
                typed,
                owned,
            )
            .map_err(|error| codegen_error(sources, source_units, error.into()))?;
            let unit = unit
                .with_final_types(final_types)
                .map_err(|error| codegen_error(sources, source_units, error.into()))?;
            emit_native_owned_unit_object(&unit, entry, object)
                .map_err(|error| codegen_error(sources, source_units, error))
        }
    }
}

fn select_unit_entry(
    selection: UnitEntrySelection<'_>,
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
) -> Result<NativeUnitEntry, UnitBuildError> {
    match selection {
        UnitEntrySelection::Project {
            selector,
            root_sources,
            ..
        } => select_project_entry(selector, root_sources, inputs, names, typed),
        UnitEntrySelection::Single { source, selection } => {
            select_single_entry(source, selection, names, typed)
        }
        UnitEntrySelection::Test { entry, .. } => entry.resolve(names, typed),
    }
}

fn select_single_entry(
    source: SourceId,
    selection: SingleEntrySelection<'_>,
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
) -> Result<NativeUnitEntry, UnitBuildError> {
    let name = match selection {
        SingleEntrySelection::Explicit(name) => name,
        SingleEntrySelection::ConventionalMain => "main",
    };
    let index = names.names().index();
    let source_unit = index
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .ok_or(UnitBuildError::MissingSingleSource)?
        .id();
    let candidates = index
        .declarations()
        .iter()
        .filter(|declaration| {
            declaration.source_unit() == source_unit
                && declaration.kind() == SymbolKind::Function
                && declaration.name() == name
        })
        .collect::<Vec<_>>();
    let is_explicit = matches!(selection, SingleEntrySelection::Explicit(_));
    let valid = if is_explicit {
        Vec::new()
    } else {
        candidates
            .iter()
            .filter_map(|declaration| NativeUnitEntry::for_process(names, typed, declaration.id()))
            .collect::<Vec<_>>()
    };
    match lang_cli_kernel::unit_entry_selection::decide_single_entry(
        is_explicit,
        candidates.len(),
        valid.len(),
    ) {
        lang_cli_kernel::unit_entry_selection::SingleEntryDecision::Missing => Err(
            UnitBuildError::SingleEntry(SingleEntryError::Missing(name.to_owned())),
        ),
        lang_cli_kernel::unit_entry_selection::SingleEntryDecision::InvalidConventionalShape => {
            Err(UnitBuildError::SingleEntry(
                SingleEntryError::InvalidConventionalShape(name.to_owned()),
            ))
        }
        lang_cli_kernel::unit_entry_selection::SingleEntryDecision::Ambiguous(count) => {
            Err(UnitBuildError::SingleEntry(SingleEntryError::Ambiguous {
                name: name.to_owned(),
                count,
            }))
        }
        lang_cli_kernel::unit_entry_selection::SingleEntryDecision::SelectSingle => {
            if is_explicit {
                Ok(NativeUnitEntry::NoArguments(candidates[0].id()))
            } else {
                Ok(valid[0])
            }
        }
    }
}

fn select_project_entry(
    selector: &[String],
    root_sources: &[SourceId],
    inputs: &[SourceUnitInput<'_>],
    names: &ValidatedCompilationUnitNames,
    typed: &CompilationUnitTypes,
) -> Result<NativeUnitEntry, UnitBuildError> {
    let selector_text = selector.join(".");
    let (name, package_segments) = selector
        .split_last()
        .expect("validated project selector has at least one segment");
    let index = names.names().index();
    let mut selected_package = None;
    for package in index.packages() {
        let package_name = package
            .name()
            .ok_or(UnitBuildError::UnresolvedPackageIdentity)?;
        if package_name
            .segments()
            .iter()
            .map(String::as_str)
            .eq(package_segments.iter().map(String::as_str))
        {
            selected_package = Some(package);
        }
    }
    let Some(package) = selected_package else {
        return Err(UnitBuildError::ProjectEntry(ProjectEntryError::Missing(
            selector_text,
        )));
    };
    let candidates = index
        .declarations()
        .iter()
        .filter(|declaration| {
            declaration.package() == package.id()
                && declaration.name() == name
                && root_sources
                    .contains(&index.source_units()[declaration.source_unit().index()].source_id())
        })
        .collect::<Vec<_>>();
    if candidates.is_empty() {
        return Err(UnitBuildError::ProjectEntry(ProjectEntryError::Missing(
            selector_text,
        )));
    }
    let visible = candidates
        .into_iter()
        .filter(|declaration| declaration.visibility() != DeclarationVisibility::Private)
        .collect::<Vec<_>>();
    if visible.is_empty() {
        return Err(UnitBuildError::ProjectEntry(
            ProjectEntryError::Inaccessible(selector_text),
        ));
    }
    let mut valid = Vec::new();
    for declaration in visible {
        if declaration.kind() != SymbolKind::Function
            || function_with_body(
                inputs,
                declaration.source_unit().index(),
                declaration.root(),
            )?
            .is_none()
        {
            continue;
        }
        if let Some(entry) = NativeUnitEntry::for_process(names, typed, declaration.id()) {
            valid.push(entry);
        }
    }
    match valid.as_slice() {
        [entry] => Ok(*entry),
        [] => Err(UnitBuildError::ProjectEntry(
            ProjectEntryError::InvalidShape(selector_text),
        )),
        entries => Err(UnitBuildError::ProjectEntry(ProjectEntryError::Ambiguous {
            selector: selector_text,
            count: entries.len(),
        })),
    }
}

fn function_with_body<'a>(
    inputs: &[SourceUnitInput<'a>],
    source_unit: usize,
    root: lang_frontend::ast::ItemId,
) -> Result<Option<&'a Item>, UnitBuildError> {
    let parsed = inputs
        .get(source_unit)
        .expect("validated declaration source unit exists")
        .parsed();
    let mut item = parsed
        .ast()
        .items()
        .get(root)
        .map_err(UnitBuildError::InvalidAst)?
        .payload();
    while let Item::Modified { declaration, .. } = item {
        item = parsed
            .ast()
            .items()
            .get(*declaration)
            .map_err(UnitBuildError::InvalidAst)?
            .payload();
    }
    Ok(matches!(
        item,
        Item::Function {
            form: FunctionForm::ImplicitUnitBlock(_),
            ..
        } | Item::Function {
            form: FunctionForm::Explicit {
                body: FunctionBody::Expression { .. } | FunctionBody::Block(_),
                ..
            },
            ..
        }
    )
    .then_some(item))
}

fn frontend_diagnostics(
    sources: &SourceMap,
    source_units: &[SourceUnit],
    diagnostics: &[Diagnostic],
) -> Result<UnitBuildError, UnitBuildError> {
    let ordered = ordered_unit_diagnostics(sources, source_units, diagnostics)
        .map_err(UnitBuildError::DiagnosticOrder)?;
    let human = render_diagnostics_in_order(sources, &ordered)
        .map_err(|error| UnitBuildError::DiagnosticRendering(error.to_string()))?;
    let json = render_machine_diagnostics_in_order(sources, &ordered)
        .map_err(|error| UnitBuildError::DiagnosticRendering(error.to_string()))?;
    Ok(UnitBuildError::FrontendDiagnostics { human, json })
}

fn codegen_error(
    sources: &SourceMap,
    source_units: &[SourceUnit],
    error: NativeObjectError,
) -> UnitBuildError {
    let Some(diagnostic) = error.diagnostic() else {
        return UnitBuildError::Codegen(error);
    };
    match frontend_diagnostics(sources, source_units, std::slice::from_ref(diagnostic)) {
        Ok(rendered) => rendered,
        Err(rendering) => rendering,
    }
}

#[cfg(test)]
mod tests;
