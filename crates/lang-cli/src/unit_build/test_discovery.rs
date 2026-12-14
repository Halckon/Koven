//! Discover tests from checked project sources and retain their exact native entry identities.

use super::*;
use crate::project_build::PreparedProjectUnit;
use lang_frontend::{name_resolution::DeclarationId, source::Span};

#[derive(Debug)]
pub(crate) struct TestEntry {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) returns_result: bool,
    declaration: DeclarationId,
    name_span: Span,
}

impl TestEntry {
    pub(super) fn resolve(
        &self,
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
    ) -> Result<NativeUnitEntry, UnitBuildError> {
        // A SourceId in the span belongs to one SourceMap. Even an identically
        // spelled declaration from a second project load cannot match it.
        let declaration = names
            .names()
            .index()
            .declarations()
            .get(self.declaration.index());
        if declaration.is_some_and(|decl| decl.name_span() == self.name_span)
            && NativeUnitEntry::zero_argument_process_returns_result(names, typed, self.declaration)
                == Some(self.returns_result)
        {
            return Ok(NativeUnitEntry::NoArguments(self.declaration));
        }
        Err(UnitBuildError::TestEntry(format!(
            "test `{}` does not match the checked project declaration",
            self.name
        )))
    }
}

pub(crate) fn discover_tests(
    prepared: &PreparedProjectUnit,
) -> Result<Vec<TestEntry>, UnitBuildError> {
    let snapshot = &prepared.snapshot;
    let checked = check_project_unit_frontend(snapshot, &prepared.types, prepared.user_pair)?;
    let inputs = snapshot.inputs();
    let sources = snapshot.sources();
    let index = checked.names.names().index();
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for decl in index.declarations() {
        let span = decl.name_span();
        if !prepared.test_sources.contains(&span.source_id())
            || decl.kind() != SymbolKind::Function
            || !is_test_name(decl.name())
            || !matches!(
                function_with_body(&inputs, decl.source_unit().index(), decl.root())?,
                Some(Item::Function {
                    extension_receiver: None,
                    ..
                })
            )
        {
            continue;
        }
        let package = index.packages()[decl.package().index()]
            .name()
            .ok_or(UnitBuildError::UnresolvedPackageIdentity)?;
        let name = package
            .segments()
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(decl.name()))
            .collect::<Vec<_>>()
            .join(".");
        let path = sources
            .source_name(span.source_id())
            .map_err(UnitBuildError::Source)?;
        let position = sources
            .position(span.source_id(), span.start())
            .map_err(UnitBuildError::Source)?;
        let line = position.line();
        let column = position.column();
        if decl.visibility() == DeclarationVisibility::Private {
            errors.push(format!("{path}:{line}:{column}: test `{name}` is private"));
            continue;
        }
        let Some(returns_result) = NativeUnitEntry::zero_argument_process_returns_result(
            checked.names,
            checked.types(),
            decl.id(),
        ) else {
            errors.push(format!("{path}:{line}:{column}: invalid test `{name}`; expected a non-generic zero-argument function returning Unit or Result<Unit, E> with Display"));
            continue;
        };
        entries.push(TestEntry {
            name,
            path: path.to_owned(),
            line,
            column,
            returns_result,
            declaration: decl.id(),
            name_span: span,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    for pair in entries.windows(2) {
        let (first, second) = (&pair[0], &pair[1]);
        if first.name == second.name {
            errors.push(format!(
                "ambiguous test `{}` at {}:{}:{} and {}:{}:{}",
                first.name,
                first.path,
                first.line,
                first.column,
                second.path,
                second.line,
                second.column,
            ));
        }
    }
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(UnitBuildError::TestEntry(errors.join("\n")))
    }
}

fn is_test_name(name: &str) -> bool {
    matches!(
        name.strip_prefix("test")
            .and_then(|suffix| suffix.as_bytes().first()),
        Some(b'A'..=b'Z' | b'_')
    )
}

pub(crate) fn emit_test_object(
    prepared: &PreparedProjectUnit,
    entry: &TestEntry,
    object: &Path,
    timings: &mut crate::test_command::Timings,
) -> Result<(), UnitBuildError> {
    let selection = UnitEntrySelection::Test {
        entry,
        user_pair: prepared.user_pair,
    };
    let snapshot = &prepared.snapshot;
    let types = &prepared.types;
    let checked = timings.measure("recheck", || {
        check_project_unit_frontend(snapshot, types, prepared.user_pair)
    })?;
    let (checked, native) = timings.measure("entry", || {
        process_display::complete_selected(snapshot, types, selection, checked)
    })?;
    timings.measure("emit", || {
        emit_resolved(snapshot, types, selection, &checked, native, object)
    })
}
