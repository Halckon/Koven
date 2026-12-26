//! Guide 02 内建环境：宿主授权的标准源提供 `Result`、`Ok`、`Err`。
//!
//! 内建名称是最低优先级的文件绑定：词法、当前文件、同 package、exact 与 wildcard import
//! 都未决定时才使用；用户任一 package 的同名顶层声明报告 L0150。
use super::*;
use crate::name_resolution::{ExternalBinding, NameReference, ScopeId, SymbolKind};

const RESULT: &str = "Result";
const OK: &str = "Ok";
const ERR: &str = "Err";
const DISPLAY: &str = "Display";
const PAIR: &str = "Pair";
const UNIT: &str = "Unit";

pub(super) fn locate_display(
    environment: &NameEnvironment,
    index: &CompilationUnitIndex,
    files: &[&ParsedFile],
) -> Result<Option<DeclarationId>, CompilationUnitNameError> {
    locate_builtin_classifier(
        environment.display_source(),
        index,
        files,
        DISPLAY,
        |kind| matches!(kind, crate::parser::ClassifierKind::Interface { .. }),
    )
}

pub(super) fn locate_pair(
    environment: &NameEnvironment,
    index: &CompilationUnitIndex,
    files: &[&ParsedFile],
) -> Result<Option<DeclarationId>, CompilationUnitNameError> {
    locate_builtin_classifier(environment.pair_source(), index, files, PAIR, |kind| {
        matches!(kind, crate::parser::ClassifierKind::ValueClass { .. })
    })
}

fn locate_builtin_classifier(
    source: Option<crate::source::SourceId>,
    index: &CompilationUnitIndex,
    files: &[&ParsedFile],
    name: &'static str,
    matches_kind: impl Fn(&crate::parser::ClassifierKind) -> bool,
) -> Result<Option<DeclarationId>, CompilationUnitNameError> {
    let Some(source) = source else {
        return Ok(None);
    };
    let missing = || CompilationUnitNameError::MissingBuiltinExport(name);
    let unit = index
        .source_units()
        .iter()
        .find(|unit| unit.source_id() == source)
        .ok_or_else(missing)?
        .id();
    let declaration = index
        .declarations()
        .iter()
        .find(|declaration| {
            declaration.source_unit() == unit
                && declaration.namespace() == Namespace::Type
                && declaration.name() == name
        })
        .ok_or_else(missing)?;
    let file = files.get(unit.index()).ok_or_else(missing)?;
    let root = file
        .ast()
        .items()
        .get(declaration.root())
        .map_err(|_| missing())?;
    if !matches!(root.payload(), crate::parser::Item::Classifier(item) if matches_kind(&item.kind))
    {
        return Err(missing());
    }
    Ok(Some(declaration.id()))
}

/// 一个内建 enum case 的值与类型身份。
#[derive(Clone, Copy, Debug)]
struct BuiltinCase {
    value: UnitSymbolId,
    type_symbol: UnitSymbolId,
}

/// 授权标准源中 `Result` 及其 case 的 unit 身份。
#[derive(Clone, Copy, Debug)]
pub(super) struct BuiltinResult {
    source_unit: SourceUnitId,
    declaration: DeclarationId,
    ok: BuiltinCase,
    err: BuiltinCase,
}

impl BuiltinResult {
    /// 只按宿主授权的 SourceId 查找；授权存在但导出缺失属于内部输入错误。
    pub(super) fn locate(
        environment: &NameEnvironment,
        index: &CompilationUnitIndex,
        local: &[NameResolution],
        declaration_symbols: &BTreeMap<DeclarationId, UnitSymbolId>,
    ) -> Result<Option<Self>, CompilationUnitNameError> {
        let Some(source) = environment.builtin_source() else {
            return Ok(None);
        };
        let missing = || CompilationUnitNameError::MissingBuiltinExport(RESULT);
        let source_unit = index
            .source_units()
            .iter()
            .find(|unit| unit.source_id() == source)
            .ok_or_else(missing)?
            .id();
        let declaration = index
            .declarations()
            .iter()
            .find(|declaration| {
                declaration.source_unit() == source_unit
                    && declaration.namespace() == Namespace::Type
                    && declaration.name() == RESULT
            })
            .ok_or_else(missing)?
            .id();
        let root = declaration_symbols
            .get(&declaration)
            .copied()
            .ok_or_else(missing)?;
        let resolution = local.get(source_unit.index()).ok_or_else(missing)?;
        let case = |name: &'static str| {
            resolution
                .enum_cases()
                .iter()
                .find(|case| {
                    case.root() == root.symbol()
                        && resolution
                            .symbols()
                            .get(case.value_symbol().index())
                            .is_some_and(|symbol| symbol.name() == name)
                })
                .map(|case| BuiltinCase {
                    value: UnitSymbolId::new(source_unit, case.value_symbol()),
                    type_symbol: UnitSymbolId::new(source_unit, case.type_symbol()),
                })
                .ok_or(CompilationUnitNameError::MissingBuiltinExport(name))
        };
        Ok(Some(Self {
            source_unit,
            declaration,
            ok: case(OK)?,
            err: case(ERR)?,
        }))
    }

    pub(super) const fn declaration(&self) -> DeclarationId {
        self.declaration
    }

    /// `Result` 只在类型命名空间；`Ok`/`Err` 在值空间是构造 case，在类型空间是 case type。
    fn target(&self, namespace: Namespace, name: &str) -> Option<UnitReferenceTarget> {
        let case = match name {
            RESULT if namespace == Namespace::Type => {
                return Some(UnitReferenceTarget::Declaration(self.declaration));
            }
            OK => self.ok,
            ERR => self.err,
            _ => return None,
        };
        Some(UnitReferenceTarget::Symbol(match namespace {
            Namespace::Type => case.type_symbol,
            Namespace::Value => case.value,
        }))
    }
}

impl UnitResolver<'_> {
    /// 所有文件绑定都未决定该命名空间时的最低优先级内建目标。
    pub(super) fn builtin_target(
        &self,
        namespace: Namespace,
        name: &str,
    ) -> Option<UnitReferenceTarget> {
        if namespace == Namespace::Type {
            match name {
                DISPLAY => return self.builtin_display.map(UnitReferenceTarget::Declaration),
                PAIR => return self.builtin_pair.map(UnitReferenceTarget::Declaration),
                _ => {}
            }
        }
        self.builtin?.target(namespace, name)
    }

    /// Guide 03「`Unit` 值」：各级作用域都没有同名值、且该名称仍指向内建类型时，裸名 `Unit`
    /// 取内建 `Unit` 的类型身份；类型检查据此给出它的唯一值。
    pub(super) fn unit_value_target(
        &self,
        source: SourceUnitId,
        reference: &NameReference,
        name: &str,
    ) -> Option<(Namespace, UnitReferenceTarget)> {
        if name != UNIT
            || reference.namespace() != Namespace::Value
            || self
                .lookup_file_target(source, Namespace::Type, name)
                .is_some()
            || self.lexical_type_shadows(source, reference.scope(), name)
        {
            return None;
        }
        match self.environment.lookup(Namespace::Type, name)? {
            ExternalBinding::Single(id) => {
                Some((Namespace::Type, UnitReferenceTarget::External(*id)))
            }
            ExternalBinding::Functions(_) => None,
        }
    }

    /// 类型形参等只在文件内可见的同名类型不进入文件绑定表，须沿作用域链查。
    fn lexical_type_shadows(&self, source: SourceUnitId, scope: ScopeId, name: &str) -> bool {
        let resolution = &self.local[source.index()];
        let mut current = Some(scope);
        while let Some(scope) = current {
            if resolution.symbols().iter().any(|symbol| {
                symbol.scope() == scope
                    && symbol.name() == name
                    && matches!(
                        symbol.kind(),
                        SymbolKind::Classifier | SymbolKind::TypeParameter
                    )
            }) {
                return true;
            }
            current = resolution.scopes()[scope.index()].parent();
        }
        false
    }

    /// 相对静态路径首段（如 `Result.Ok`）只接受内建类型 `Result`。
    pub(super) fn builtin_root(&self, name: &str) -> Option<DeclarationBinding> {
        let builtin = self.builtin?;
        (name == RESULT).then(|| DeclarationBinding(vec![builtin.declaration]))
    }

    /// 用户任一 package 的顶层 `Result`（类型）或 `Ok`/`Err`（任一命名空间）与内建冲突。
    pub(super) fn report_builtin_conflicts(&mut self) -> Result<(), CompilationUnitNameError> {
        let Some(builtin) = self.builtin else {
            return Ok(());
        };
        let builtin_span = self.index.declarations()[builtin.declaration.index()].name_span();
        let mut seen = BTreeSet::new();
        let conflicts = self
            .index
            .declarations()
            .iter()
            .filter(|declaration| {
                declaration.source_unit() != builtin.source_unit
                    && match declaration.name() {
                        RESULT => declaration.namespace() == Namespace::Type,
                        OK | ERR => true,
                        _ => false,
                    }
            })
            .filter(|declaration| seen.insert(span_key(declaration.name_span())))
            .map(|declaration| (declaration.name().to_owned(), declaration.name_span()))
            .collect::<Vec<_>>();
        for (name, span) in conflicts {
            let message = format!(
                "top-level declaration `{name}` conflicts with the built-in environment name"
            );
            let mut diagnostic =
                self.new_diagnostic(codes::EXACT_IMPORT_BINDING_CONFLICT, &message, span)?;
            diagnostic
                .add_label(
                    self.sources,
                    builtin_span,
                    "built-in `Result` is declared here",
                )
                .map_err(CompilationUnitNameError::from)?;
            self.diagnostics.push(diagnostic);
        }
        Ok(())
    }
}
