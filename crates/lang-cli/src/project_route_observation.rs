//! Opt-in, private unit-test evidence of the *one* normal Project build.
//! No CLI flag, production receipt, second lowering, or alternative emitter.
use std::{
    cell::RefCell,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use lang_codegen::{
    NativeUnitEntry,
    project_route_observation::{ProjectObjectReceipt, SourceReceipt, observe_project_object},
};
use lang_frontend::{
    analysis::UnitNameSnapshot,
    name_resolution::{DeclarationId, SourceUnitId, SymbolKind, ValidatedCompilationUnitNames},
    source::SourceId,
};

use crate::{
    MessageFormat, format::CommandOutput, project_build::ProjectBuildError,
    unit_build::UnitEntrySelection,
};

/// The actual checked products used by the same emit_resolved invocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProjectAdmission {
    Basic,
    Constant,
    PreparedResource,
    PreparedLoopResource,
    PreparedMixedLoop,
}

/// Returned only after the real emitter, linker, debug collection (on macOS),
/// hard-link publication and private staging cleanup have succeeded and all
/// artifact identities match. Exact bytes are retained rather than adding a
/// digest dependency. The harness itself runs the final executable once.
pub(crate) struct ProjectBuildReceipt {
    pub(crate) manifest: PathBuf,
    pub(crate) selector: Vec<String>,
    pub(crate) executable: PathBuf,
    pub(crate) codegen: ProjectObjectReceipt,
    pub(crate) admission: ProjectAdmission,
    pub(crate) entry_declaration: DeclarationId,
    pub(crate) entry_source: SourceId,
    pub(crate) entry_source_unit: SourceUnitId,
    pub(crate) entry_source_text: String,
    pub(crate) object_bytes: Vec<u8>,
    pub(crate) object_identity: (u64, u64),
    pub(crate) published_bytes: Vec<u8>,
    pub(crate) published_identity: (u64, u64),
}

impl ProjectBuildReceipt {
    pub(crate) fn verify_object_bytes(&self, bytes: &[u8]) -> Result<(), String> {
        if bytes == self.object_bytes && bytes == self.codegen.object_bytes {
            Ok(())
        } else {
            Err("object bytes differ from the observed emitter/linker object".into())
        }
    }

    pub(crate) fn verify_executable(&self, path: &Path) -> Result<(), String> {
        if path != self.executable {
            return Err("not the actual published path".into());
        }
        let actual = FileEvidence::read(path)?;
        if actual.identity == self.published_identity && actual.bytes == self.published_bytes {
            Ok(())
        } else {
            Err("actual published executable identity/bytes changed".into())
        }
    }
}

#[derive(PartialEq, Eq)]
struct FileEvidence {
    path: PathBuf,
    identity: (u64, u64),
    bytes: Vec<u8>,
}

impl FileEvidence {
    // Observe one regular file through one handle; path/inode and length are
    // cross-checked. The private stage is owned by this build, not adversarial
    // input. This is observational evidence, not a general TOCTOU guarantee.
    fn read(path: &Path) -> Result<Self, String> {
        let error = |e: std::io::Error| format!("observe {}: {e}", path.display());
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(error)?;
        let before = file.metadata().map_err(error)?;
        let identity = (before.dev(), before.ino());
        if !before.is_file() {
            return Err(format!("not a regular artifact: {}", path.display()));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).map_err(error)?;
        let after = file.metadata().map_err(error)?;
        let named = fs::symlink_metadata(path).map_err(error)?;
        if bytes.is_empty()
            || before.len() != bytes.len() as u64
            || after.len() != before.len()
            || named.len() != before.len()
            || !named.is_file()
            || (after.dev(), after.ino()) != identity
            || (named.dev(), named.ino()) != identity
        {
            return Err(format!(
                "observed artifact changed or is empty: {}",
                path.display()
            ));
        }
        Ok(Self {
            path: path.to_owned(),
            identity,
            bytes,
        })
    }

    fn same_file(&self, other: &Self) -> bool {
        self.identity == other.identity && self.bytes == other.bytes
    }
}

struct Request {
    manifest: PathBuf,
    selector: Vec<String>,
    object: PathBuf,
    executable: PathBuf,
}

struct SelectedEntry {
    admission: ProjectAdmission,
    declaration: DeclarationId,
    source: SourceId,
    source_unit: SourceUnitId,
    text: String,
    guarded_roots: Option<[SourceReceipt; 4]>,
    cf_x04_roots: Option<[SourceReceipt; 3]>,
    cf_x03_roots: Option<[SourceReceipt; 2]>,
}

// Exact original Result callback test cases; neither accepts arbitrary user text.
#[derive(Clone, Copy)]
pub(crate) enum ResultCallbackCase {
    Take,
    Choice,
}

impl ResultCallbackCase {
    pub(crate) fn source(self) -> &'static str {
        let original = include_str!("../tests/native_cli/result_function_payload/residual.rs");
        let marker = match self {
            Self::Take => "const TAKE: &str = r#\"",
            Self::Choice => "const CHOICE: &str = r#\"",
        };
        assert_eq!(original.matches(marker).count(), 1);
        original
            .split_once(marker)
            .unwrap()
            .1
            .split_once("\"#;")
            .unwrap()
            .0
    }
}

// Opt-in test-only mode for the exact four authored CF-X02 rooted files.
// It does not replace or broaden the existing frozen sole-root observation.
#[derive(Default)]
enum ObservationScope {
    #[default]
    Frozen,
    GuardedQuad([String; 4]),
    CfX04EarlyReturn,
    CfX03Factory,
    ResultCallback(ResultCallbackCase),
}

impl ObservationScope {
    fn selector(&self) -> &[&str] {
        match self {
            Self::Frozen => &["app", "main"],
            Self::GuardedQuad(_)
            | Self::ResultCallback(_)
            | Self::CfX04EarlyReturn
            | Self::CfX03Factory => &["main"],
        }
    }
}

#[derive(Default)]
struct Capture {
    scope: ObservationScope,
    request: Option<Request>,
    selected: Option<SelectedEntry>,
    codegen: Option<ProjectObjectReceipt>,
    object: Option<FileEvidence>,
    link_input_observed: bool,
    linked: Option<FileEvidence>,
    staged: Option<FileEvidence>,
    published: Option<FileEvidence>,
    failure: Option<String>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

fn active() -> bool {
    ACTIVE.with(|slot| slot.borrow().is_some())
}

// Observation failure never changes the actual build/cleanup result. It only
// withholds the test receipt so ordinary operational behavior is unchanged.
fn update(check: impl FnOnce(&mut Capture) -> Result<(), String>) {
    ACTIVE.with(|slot| {
        if let Some(capture) = slot.borrow_mut().as_mut()
            && capture.failure.is_none()
            && let Err(error) = check(capture)
        {
            capture.failure = Some(error);
        }
    });
}

pub(crate) fn observe_build(
    arguments: &[OsString],
    message_format: MessageFormat,
) -> (CommandOutput, Result<ProjectBuildReceipt, String>) {
    observe_scoped_build(arguments, message_format, ObservationScope::Frozen)
}

pub(crate) fn observe_guarded_quad_build(
    arguments: &[OsString],
    message_format: MessageFormat,
    authored: [&str; 4],
) -> (CommandOutput, Result<ProjectBuildReceipt, String>) {
    observe_scoped_build(
        arguments,
        message_format,
        ObservationScope::GuardedQuad(authored.map(str::to_owned)),
    )
}

// This scope accepts only the fixed original CF-X03 two-root fixture.
pub(crate) fn observe_cf_x03_build(
    arguments: &[OsString],
    message_format: MessageFormat,
) -> (CommandOutput, Result<ProjectBuildReceipt, String>) {
    observe_scoped_build(arguments, message_format, ObservationScope::CfX03Factory)
}

// This scope accepts only the fixed original CF-X04 three-root fixture,
// never arbitrary unqualified-main Project input.
pub(crate) fn observe_cf_x04_build(
    arguments: &[OsString],
    message_format: MessageFormat,
) -> (CommandOutput, Result<ProjectBuildReceipt, String>) {
    observe_scoped_build(
        arguments,
        message_format,
        ObservationScope::CfX04EarlyReturn,
    )
}

pub(crate) fn observe_result_callback_build(
    arguments: &[OsString],
    message_format: MessageFormat,
    case: ResultCallbackCase,
) -> (CommandOutput, Result<ProjectBuildReceipt, String>) {
    observe_scoped_build(
        arguments,
        message_format,
        ObservationScope::ResultCallback(case),
    )
}

fn observe_scoped_build(
    arguments: &[OsString],
    message_format: MessageFormat,
    scope: ObservationScope,
) -> (CommandOutput, Result<ProjectBuildReceipt, String>) {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        assert!(slot.is_none(), "nested Project build observation");
        *slot = Some(Capture {
            scope,
            ..Capture::default()
        });
    });
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.with(|slot| {
                let _ = slot.borrow_mut().take();
            });
        }
    }
    let _reset = Reset;
    let output = crate::project_command::execute_build(arguments, message_format);
    let capture = ACTIVE.with(|slot| slot.borrow_mut().take().expect("active build observation"));
    let receipt = if output.status == 0 {
        capture.finish()
    } else {
        Err(format!(
            "actual Project build failed: status={} stderr={:?}",
            output.status, output.stderr
        ))
    };
    (output, receipt)
}

// Called around the existing *single* project object emission, not a replay.
pub(crate) fn emit_object(
    manifest: &Path,
    selector: &[String],
    object: &Path,
    executable: &Path,
    emit: impl FnOnce() -> Result<(), ProjectBuildError>,
) -> Result<(), ProjectBuildError> {
    if !active() {
        return emit();
    }
    update(|capture| {
        if capture.request.is_some() || selector != capture.scope.selector() {
            return Err("expected one exact scoped Project build".into());
        }
        capture.request = Some(Request {
            manifest: manifest.to_owned(),
            selector: selector.to_vec(),
            object: object.to_owned(),
            executable: executable.to_owned(),
        });
        Ok(())
    });
    if !ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|capture| capture.failure.is_none())
    }) {
        return emit();
    }
    let (result, receipt) = observe_project_object(object, emit);
    if result.is_ok() {
        update(|capture| {
            let receipt = receipt.ok_or("missing actual codegen object receipt")?;
            let selected = capture
                .selected
                .as_ref()
                .ok_or("missing actual selected Project source entry")?;
            let selected_sources = receipt
                .sources
                .iter()
                .filter(|row| row.source_id == selected.source)
                .collect::<Vec<_>>();
            let [codegen_source] = selected_sources.as_slice() else {
                return Err(
                    "missing or ambiguous selected source in actual emitter registry".into(),
                );
            };
            if codegen_source.source_unit != selected.source_unit
                || codegen_source.text != selected.text
            {
                return Err(
                    "selected host source identity/bytes differ from actual emitter registry"
                        .into(),
                );
            }
            if matches!(&capture.scope, ObservationScope::ResultCallback(_))
                && (codegen_source.root_identity.as_deref() != Some("src")
                    || codegen_source.logical_path.as_deref() != Some("main.ko"))
            {
                return Err("original Result callback emitter root identity differs".into());
            }
            if let Some(roots) = &selected.guarded_roots {
                for expected in roots {
                    let mut rows = receipt
                        .sources
                        .iter()
                        .filter(|row| row.source_id == expected.source_id);
                    if rows.next() != Some(expected) || rows.next().is_some() {
                        return Err("guarded host root identities/bytes differ from actual emitter registry".into());
                    }
                }
            }
            if let Some(roots) = &selected.cf_x04_roots {
                for expected in roots {
                    let mut rows = receipt
                        .sources
                        .iter()
                        .filter(|row| row.source_id == expected.source_id);
                    if rows.next() != Some(expected) || rows.next().is_some() {
                        return Err(
                            "CF-X04 exact host roots differ from actual emitter registry".into(),
                        );
                    }
                }
            }
            if let Some(roots) = &selected.cf_x03_roots {
                for expected in roots {
                    let mut rows = receipt
                        .sources
                        .iter()
                        .filter(|row| row.source_id == expected.source_id);
                    if rows.next() != Some(expected) || rows.next().is_some() {
                        return Err(
                            "CF-X03 exact host roots differ from actual emitter registry".into(),
                        );
                    }
                }
            }
            let actual = FileEvidence::read(object)?;
            if receipt.object_path != object
                || receipt.object_bytes != actual.bytes
                || receipt.entry_declaration != selected.declaration
                || capture.object.is_some()
                || capture.codegen.is_some()
            {
                return Err(
                    "object/entry identity differs from the selected emitter receipt".into(),
                );
            }
            capture.object = Some(actual);
            capture.codegen = Some(receipt);
            Ok(())
        });
    }
    result
}

// This is the selected entry from the same checked unit immediately before
// emit_resolved, including any real process-display completion replacement.
pub(crate) fn selected_entry(
    snapshot: &UnitNameSnapshot,
    names: &ValidatedCompilationUnitNames,
    selection: UnitEntrySelection<'_>,
    entry: NativeUnitEntry,
    admission: ProjectAdmission,
) {
    update(|capture| {
        let UnitEntrySelection::Project {
            selector,
            root_sources,
            ..
        } = selection
        else {
            return Err("observation is not the actual Project selection".into());
        };
        let request = capture
            .request
            .as_ref()
            .ok_or("entry reached without a tracked Project request")?;
        let NativeUnitEntry::NoArguments(declaration) = entry else {
            return Err("not the scoped no-argument Project entry".into());
        };
        let index = names.names().index();
        let actual = index
            .declarations()
            .get(declaration.index())
            .ok_or("missing selected declaration")?;
        let source = actual.name_span().source_id();
        let source_unit = actual.source_unit();
        let source_row = index
            .source_units()
            .get(source_unit.index())
            .ok_or("missing selected source unit")?;
        let guarded_roots = match &capture.scope {
            ObservationScope::Frozen => {
                if index
                    .packages()
                    .get(actual.package().index())
                    .and_then(|pkg| pkg.name())
                    .is_none_or(|package| package.segments() != ["app"])
                    || root_sources != [source]
                {
                    return Err(
                        "selected entry does not belong to the sole actual Project root source"
                            .into(),
                    );
                }
                None
            }
            ObservationScope::ResultCallback(case) => {
                if root_sources != [source]
                    || index
                        .packages()
                        .get(actual.package().index())
                        .and_then(|pkg| pkg.name())
                        .is_none_or(|package| !package.segments().is_empty())
                    || snapshot.sources().source_text(source).ok() != Some(case.source())
                {
                    return Err(
                        "expected exact original Result callback singleton unqualified main".into(),
                    );
                }
                let inputs = snapshot.inputs();
                let [input] = inputs
                    .iter()
                    .filter(|input| input.source_id() == source)
                    .collect::<Vec<_>>()[..]
                else {
                    return Err("missing or ambiguous original Result callback root".into());
                };
                if input.root_identity() != Some("src")
                    || input.logical_path() != Some("main.ko")
                    || input.parsed().source_id() != source
                {
                    return Err("original Result callback source registry identity differs".into());
                }
                None
            }
            ObservationScope::CfX04EarlyReturn | ObservationScope::CfX03Factory => None,
            ObservationScope::GuardedQuad(expected) => {
                if admission != ProjectAdmission::PreparedResource
                    || index
                        .packages()
                        .get(actual.package().index())
                        .and_then(|pkg| pkg.name())
                        .is_none_or(|package| !package.segments().is_empty())
                {
                    return Err(
                        "guarded observation requires actual prepared unqualified main".into(),
                    );
                }
                Some(guarded_root_registry(
                    snapshot,
                    names,
                    root_sources,
                    source,
                    expected,
                )?)
            }
        };
        let cf_x04_roots = if matches!(&capture.scope, ObservationScope::CfX04EarlyReturn) {
            if index
                .packages()
                .get(actual.package().index())
                .and_then(|pkg| pkg.name())
                .is_none_or(|package| !package.segments().is_empty())
            {
                return Err("CF-X04 observation requires exact unqualified main".into());
            }
            Some(cf_x04_root_registry(snapshot, names, root_sources, source)?)
        } else {
            None
        };
        let cf_x03_roots = if matches!(&capture.scope, ObservationScope::CfX03Factory) {
            if admission != ProjectAdmission::PreparedResource
                || index
                    .packages()
                    .get(actual.package().index())
                    .and_then(|pkg| pkg.name())
                    .is_none_or(|package| !package.segments().is_empty())
            {
                return Err("CF-X03 observation requires exact unqualified main".into());
            }
            Some(cf_x03::root_registry(
                snapshot,
                names,
                root_sources,
                source,
            )?)
        } else {
            None
        };
        if capture.selected.is_some()
            || request.selector != selector
            || actual.id() != declaration
            || actual.name() != "main"
            || actual.kind() != SymbolKind::Function
            || source_row.package() != actual.package()
            || source_row.id() != source_unit
            || source_row.source_id() != source
        {
            return Err(
                "selected entry does not belong to the sole actual Project root source".into(),
            );
        }
        capture.selected = Some(SelectedEntry {
            guarded_roots,
            cf_x04_roots,
            cf_x03_roots,
            admission,
            declaration,
            source,
            source_unit,
            text: snapshot
                .sources()
                .source_text(source)
                .map_err(|e| format!("selected source: {e:?}"))?
                .to_owned(),
        });
        Ok(())
    });
}

fn cf_x04_root_registry(
    snapshot: &UnitNameSnapshot,
    names: &ValidatedCompilationUnitNames,
    root_sources: &[SourceId],
    entry: SourceId,
) -> Result<[SourceReceipt; 3], String> {
    let [a, b, c] = root_sources else {
        return Err("CF-X04 requires exactly three actual Project roots".into());
    };
    let roots = [*a, *b, *c];
    if roots
        .iter()
        .enumerate()
        .any(|(i, id)| roots[..i].contains(id))
    {
        return Err("ambiguous CF-X04 Project roots".into());
    }
    let inputs = snapshot.inputs();
    let index = names.names().index();
    let mut result = Vec::with_capacity(3);
    for (path, expected) in [
        (
            "Main.ko",
            include_str!("frozen_project_routes/cf_x04/Main.ko.in"),
        ),
        (
            "SinkFirst.ko",
            include_str!("frozen_project_routes/cf_x04/SinkFirst.ko.in"),
        ),
        (
            "SinkSecond.ko",
            include_str!("frozen_project_routes/cf_x04/SinkSecond.ko.in"),
        ),
    ] {
        let [input] = inputs
            .iter()
            .filter(|input| {
                roots.contains(&input.source_id())
                    && input.root_identity() == Some("src")
                    && input.logical_path() == Some(path)
            })
            .collect::<Vec<_>>()[..]
        else {
            return Err(format!("missing or ambiguous CF-X04 root {path}"));
        };
        let id = input.source_id();
        let actual = snapshot
            .sources()
            .source_text(id)
            .map_err(|e| format!("CF-X04 source: {e:?}"))?;
        if input.parsed().source_id() != id
            || actual != expected
            || (path == "Main.ko") != (id == entry)
        {
            return Err(format!("incorrect CF-X04 source/entry identity {path}"));
        }
        let mut matching = index
            .source_units()
            .iter()
            .filter(|row| row.source_id() == id);
        let unit = matching.next().ok_or("missing CF-X04 source unit")?;
        if matching.next().is_some()
            || index.source_units().get(unit.id().index()) != Some(unit)
            || unit.project_name().is_some()
            || result
                .iter()
                .any(|row: &SourceReceipt| row.source_unit == unit.id() || row.source_id == id)
        {
            return Err("ambiguous CF-X04 source unit or dependency graph".into());
        }
        result.push(SourceReceipt {
            source_id: id,
            source_unit: unit.id(),
            root_identity: Some("src".into()),
            logical_path: Some(path.into()),
            text: actual.into(),
        });
    }
    result
        .try_into()
        .map_err(|_| "incorrect CF-X04 registry cardinality".into())
}

fn guarded_root_registry(
    snapshot: &UnitNameSnapshot,
    names: &ValidatedCompilationUnitNames,
    root_sources: &[SourceId],
    entry: SourceId,
    expected: &[String; 4],
) -> Result<[SourceReceipt; 4], String> {
    let [a, b, c, d] = root_sources else {
        return Err("guarded observation requires exactly four Project roots".into());
    };
    let roots = [*a, *b, *c, *d];
    if roots
        .iter()
        .enumerate()
        .any(|(i, id)| roots[..i].contains(id))
    {
        return Err("ambiguous guarded Project roots".into());
    }
    let inputs = snapshot.inputs();
    let index = names.names().index();
    let mut result = Vec::with_capacity(4);
    for (path, text) in ["Main.ko", "SinkFirst.ko", "SinkSecond.ko", "SinkThird.ko"]
        .into_iter()
        .zip(expected)
    {
        let matching = inputs
            .iter()
            .filter(|input| {
                roots.contains(&input.source_id())
                    && input.root_identity() == Some("src")
                    && input.logical_path() == Some(path)
            })
            .collect::<Vec<_>>();
        let [input] = matching.as_slice() else {
            return Err(format!("missing or ambiguous guarded root {path}"));
        };
        let id = input.source_id();
        if input.parsed().source_id() != id {
            return Err("guarded input parsed source identity mismatch".into());
        }
        let actual = snapshot
            .sources()
            .source_text(id)
            .map_err(|e| format!("guarded source: {e:?}"))?;
        if actual != text || (path == "Main.ko") != (id == entry) {
            return Err(format!(
                "incorrect entry or source bytes for guarded root {path}"
            ));
        }
        let mut units = index
            .source_units()
            .iter()
            .filter(|unit| unit.source_id() == id);
        let unit = units.next().ok_or("missing guarded source unit")?;
        if units.next().is_some()
            || index.source_units().get(unit.id().index()) != Some(unit)
            || result
                .iter()
                .any(|row: &SourceReceipt| row.source_unit == unit.id() || row.source_id == id)
        {
            return Err("ambiguous guarded source unit".into());
        }
        result.push(SourceReceipt {
            source_id: id,
            source_unit: unit.id(),
            root_identity: Some("src".into()),
            logical_path: Some(path.into()),
            text: actual.into(),
        });
    }
    result
        .try_into()
        .map_err(|_| "wrong guarded registry cardinality".into())
}

// Reuse the actual checked host registry for refusal controls without
// another build or any synthetic source authority. The sole-root policy
// remains separately scoped: an ordinary observe_build cannot select main.
pub(crate) fn assert_guarded_quad_registry_controls(
    snapshot: &UnitNameSnapshot,
    names: &ValidatedCompilationUnitNames,
    roots: &[SourceId],
    entry: SourceId,
    real_standard: SourceId,
    authored: [&str; 4],
) {
    let expected = authored.map(str::to_owned);
    let actual =
        guarded_root_registry(snapshot, names, roots, entry, &expected).expect("real four roots");
    let [main, first, second, third] = actual.map(|row| row.source_id);
    assert_eq!(main, entry);
    assert_eq!(ObservationScope::Frozen.selector(), ["app", "main"]);
    assert_eq!(
        ObservationScope::GuardedQuad(expected.clone()).selector(),
        ["main"]
    );
    for invalid in [
        vec![main, first, second],
        vec![main, first, first, third],
        vec![main, first, second, real_standard],
        vec![main, first, second, third, real_standard],
    ] {
        assert!(guarded_root_registry(snapshot, names, &invalid, entry, &expected).is_err());
    }
    assert!(guarded_root_registry(snapshot, names, roots, first, &expected).is_err());
    let mut wrong = expected.clone();
    wrong.swap(1, 2);
    assert!(guarded_root_registry(snapshot, names, roots, entry, &wrong).is_err());
    wrong = expected;
    wrong[3].push(' ');
    assert!(guarded_root_registry(snapshot, names, roots, entry, &wrong).is_err());
}

fn require_same_object(capture: &Capture, object: &Path) -> Result<(), String> {
    let expected = capture.object.as_ref().ok_or("no actual emitted object")?;
    if expected.path != object || FileEvidence::read(object)? != *expected {
        return Err("actual object path/identity/bytes changed after emission".into());
    }
    Ok(())
}

pub(crate) fn before_link(object: &Path) {
    update(|capture| {
        require_same_object(capture, object)?;
        if capture.link_input_observed {
            return Err("multiple observed linker inputs".into());
        }
        capture.link_input_observed = true;
        Ok(())
    });
}

pub(crate) fn after_link(object: &Path, executable: &Path) {
    update(|capture| {
        require_same_object(capture, object)?;
        if !capture.link_input_observed || capture.linked.is_some() {
            return Err("no unique linked object".into());
        }
        capture.linked = Some(FileEvidence::read(executable)?);
        Ok(())
    });
}

// Invoked directly on the normal hard-link publication path after successful
// dsymutil + bundle validation/publication on macOS, before removing staging.
pub(crate) fn before_publication(object: &Path, staged: &Path, output: &Path) {
    update(|capture| {
        require_same_object(capture, object)?;
        let request = capture.request.as_ref().ok_or("missing build request")?;
        let linked = capture
            .linked
            .as_ref()
            .ok_or("missing successful linker output")?;
        let actual = FileEvidence::read(staged)?;
        if request.executable != output || actual != *linked || capture.staged.is_some() {
            return Err(
                "actual staged executable changed between linking and final publication".into(),
            );
        }
        capture.staged = Some(actual);
        Ok(())
    });
}

// Called only after normal publication and staging cleanup returned success.
pub(crate) fn published(output: &Path) {
    update(|capture| {
        let request = capture.request.as_ref().ok_or("missing build request")?;
        let staged = capture
            .staged
            .as_ref()
            .ok_or("missing actual pre-publication stage")?;
        let actual = FileEvidence::read(output)?;
        if request.executable != output || !staged.same_file(&actual) || capture.published.is_some()
        {
            return Err("published path is not the same actual staged hard-link executable".into());
        }
        capture.published = Some(actual);
        Ok(())
    });
}

impl Capture {
    fn finish(self) -> Result<ProjectBuildReceipt, String> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        let request = self
            .request
            .ok_or("no observed actual Project build request")?;
        let selected = self.selected.ok_or("no actual Project entry")?;
        let codegen = self.codegen.ok_or("no actual verified emitter receipt")?;
        let object = self.object.ok_or("no actual object")?;
        let published = self.published.ok_or("no observed final publication")?;
        if !self.link_input_observed
            || self.linked.is_none()
            || self.staged.is_none()
            || request.object != object.path
            || request.executable != published.path
        {
            return Err("incomplete observed build/link/publication chain".into());
        }
        Ok(ProjectBuildReceipt {
            manifest: request.manifest,
            selector: request.selector,
            executable: request.executable,
            codegen,
            admission: selected.admission,
            entry_declaration: selected.declaration,
            entry_source: selected.source,
            entry_source_unit: selected.source_unit,
            entry_source_text: selected.text,
            object_identity: object.identity,
            object_bytes: object.bytes,
            published_identity: published.identity,
            published_bytes: published.bytes,
        })
    }
}

mod cf_x03;
