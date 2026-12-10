//! SPEC-0915：宿主授权的标准 package 导出编译器类型（`koven.concurrent.Thread`）。
//!
//! 导出与源码声明处于同一套文件绑定规则：exact 冲突报 L0150、wildcard 歧义报 L0151；
//! 授权 package 内与导出同名的源码顶层声明报 L0150，用户源不能借同名 package 劫持导出。
use super::*;

impl UnitResolver<'_> {
    /// 只有授权 `koven.concurrent` 源所在 package 导出编译器类型。
    pub(super) fn package_export(
        &self,
        package: PackageId,
        namespace: Namespace,
        name: &str,
    ) -> Option<ExternalSymbolId> {
        (self.concurrent_package == Some(package))
            .then(|| self.environment.concurrent_export(namespace, name))
            .flatten()
    }

    /// exact import 登记导出类型；与已有 automatic/exact 声明绑定冲突时报 L0150。
    pub(super) fn insert_exact_export(
        &mut self,
        source: SourceUnitId,
        local_name: &str,
        span: Span,
        export: ExternalSymbolId,
    ) -> Result<(), CompilationUnitNameError> {
        let key = (namespace_rank(Namespace::Type), local_name.to_owned());
        let file = &self.bindings[source.index()];
        if let Some(existing) = file
            .automatic
            .get(&key)
            .or_else(|| file.exact.get(&key))
            .cloned()
        {
            return self.push_binding_conflict(span, &existing);
        }
        self.bindings[source.index()]
            .exports
            .entry(key)
            .or_insert(export);
        Ok(())
    }

    /// 授权 package 内与导出类型同名的源码顶层声明报 L0150；导出在该 package 内优先。
    pub(super) fn report_export_conflicts(&mut self) -> Result<(), CompilationUnitNameError> {
        let Some(package) = self.concurrent_package else {
            return Ok(());
        };
        let mut seen = BTreeSet::new();
        let conflicts = self
            .index
            .declarations()
            .iter()
            .filter(|declaration| {
                self.index.source_units()[declaration.source_unit().index()].package() == package
                    && self
                        .environment
                        .concurrent_export(declaration.namespace(), declaration.name())
                        .is_some()
            })
            .filter(|declaration| seen.insert(span_key(declaration.name_span())))
            .map(|declaration| (declaration.name().to_owned(), declaration.name_span()))
            .collect::<Vec<_>>();
        for (name, span) in conflicts {
            let message = format!(
                "top-level declaration `{name}` conflicts with the compiler type exported by its package"
            );
            let diagnostic =
                self.new_diagnostic(codes::EXACT_IMPORT_BINDING_CONFLICT, &message, span)?;
            self.diagnostics.push(diagnostic);
        }
        Ok(())
    }

    /// 名称引用的文件绑定查找：同 package 导出 → automatic/exact 声明 → exact 导出 → wildcard。
    /// wildcard 的声明候选与导出候选一起判歧义；`Err` 携带可作 label 的声明候选。
    pub(super) fn lookup_file_target(
        &self,
        source: SourceUnitId,
        namespace: Namespace,
        name: &str,
    ) -> Option<Result<UnitReferenceTarget, Vec<DeclarationBinding>>> {
        let own = self.index.source_units()[source.index()].package();
        if let Some(export) = self.package_export(own, namespace, name) {
            return Some(Ok(UnitReferenceTarget::External(export)));
        }
        let key = (namespace_rank(namespace), name.to_owned());
        let file = &self.bindings[source.index()];
        let declared = file.automatic.contains_key(&key) || file.exact.contains_key(&key);
        if !declared && let Some(export) = file.exports.get(&key) {
            return Some(Ok(UnitReferenceTarget::External(*export)));
        }
        let wildcard_export = (!declared)
            .then(|| {
                file.wildcards
                    .iter()
                    .find_map(|package| self.package_export(*package, namespace, name))
            })
            .flatten();
        match (
            self.lookup_file_binding(source, namespace, name),
            wildcard_export,
        ) {
            (None, None) => None,
            (None, Some(export)) => Some(Ok(UnitReferenceTarget::External(export))),
            (Some(Ok(binding)), None) => Some(Ok(binding.target())),
            (Some(Ok(binding)), Some(_)) => Some(Err(vec![binding])),
            (Some(Err(candidates)), _) => Some(Err(candidates)),
        }
    }
}
