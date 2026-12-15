//! 按当前文件作用域与导入别名格式化 `UnitTypeId` 文本的共享辅助模块。

use std::collections::BTreeMap;

use lang_frontend::{
    name_resolution::{CompilationUnitNames, DeclarationId, SourceUnitId, UnitSymbolId},
    type_checking::{BuiltinType, CompilationUnitTypes, ParameterMode, UnitTypeId, UnitTypeKind},
};

pub(super) fn symbol_name_in_unit(
    names: &CompilationUnitNames,
    sym: UnitSymbolId,
) -> Option<String> {
    names
        .source_units()
        .iter()
        .find(|u| u.source_unit() == sym.source_unit())
        .and_then(|u| {
            u.resolution()
                .symbols()
                .iter()
                .find(|s| s.id() == sym.symbol())
        })
        .map(|s| s.name().to_owned())
}

/// 按当前文件的作用域/导入别名格式化类型文本，确保插入后可准确解析回原声明。
#[allow(clippy::too_many_arguments)]
pub(super) fn format_type_in_scope(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    visible_types: &[(String, DeclarationId)],
    substitutions: Option<&BTreeMap<UnitSymbolId, UnitTypeId>>,
    renamed_type_params: Option<&BTreeMap<UnitSymbolId, String>>,
    allow_nothing: bool,
    depth: usize,
) -> Option<String> {
    if depth > 16 {
        return None;
    }
    match typed.types().get(ty)? {
        UnitTypeKind::Builtin(BuiltinType::Nothing) if !allow_nothing => None,
        UnitTypeKind::Builtin(b) => Some(b.name().to_owned()),
        UnitTypeKind::Nullable(inner) => {
            if matches!(
                typed.types().get(*inner),
                Some(UnitTypeKind::Function { .. })
            ) {
                return None;
            }
            Some(format!(
                "{}?",
                format_type_in_scope(
                    *inner,
                    typed,
                    names,
                    source_unit,
                    visible_types,
                    substitutions,
                    renamed_type_params,
                    allow_nothing,
                    depth + 1
                )?
            ))
        }
        UnitTypeKind::Function {
            move_only,
            parameters,
            return_type,
        } => {
            let mut params = Vec::with_capacity(parameters.len());
            for p in parameters {
                let pt = format_type_in_scope(
                    p.ty(),
                    typed,
                    names,
                    source_unit,
                    visible_types,
                    substitutions,
                    renamed_type_params,
                    allow_nothing,
                    depth + 1,
                )?;
                let mode = match p.mode() {
                    ParameterMode::Value => "own ",
                    ParameterMode::Borrow => "",
                    ParameterMode::Inout => "inout ",
                };
                params.push(format!("{mode}{pt}"));
            }
            let ret = format_type_in_scope(
                *return_type,
                typed,
                names,
                source_unit,
                visible_types,
                substitutions,
                renamed_type_params,
                allow_nothing,
                depth + 1,
            )?;
            let prefix = if *move_only { "move " } else { "" };
            Some(format!("{prefix}({}) -> {ret}", params.join(", ")))
        }
        UnitTypeKind::Nominal {
            declaration,
            arguments,
        } => {
            let base =
                resolve_nominal_type_spelling(*declaration, names, source_unit, visible_types)?;
            if arguments.is_empty() {
                Some(base)
            } else {
                let mut args = Vec::with_capacity(arguments.len());
                for arg in arguments {
                    args.push(format_type_in_scope(
                        *arg,
                        typed,
                        names,
                        source_unit,
                        visible_types,
                        substitutions,
                        renamed_type_params,
                        allow_nothing,
                        depth + 1,
                    )?);
                }
                Some(format!("{base}<{}>", args.join(", ")))
            }
        }
        UnitTypeKind::Intrinsic {
            constructor,
            arguments,
        } => {
            let base = format!("{constructor:?}");
            if arguments.is_empty() {
                Some(base)
            } else {
                let mut args = Vec::with_capacity(arguments.len());
                for arg in arguments {
                    args.push(format_type_in_scope(
                        *arg,
                        typed,
                        names,
                        source_unit,
                        visible_types,
                        substitutions,
                        renamed_type_params,
                        allow_nothing,
                        depth + 1,
                    )?);
                }
                Some(format!("{base}<{}>", args.join(", ")))
            }
        }
        UnitTypeKind::TypeParameter(sym) => {
            if let Some(target) = substitutions.and_then(|map| map.get(sym).copied()) {
                return format_type_in_scope(
                    target,
                    typed,
                    names,
                    source_unit,
                    visible_types,
                    None,
                    renamed_type_params,
                    allow_nothing,
                    depth + 1,
                );
            }
            if let Some(renamed) = renamed_type_params.and_then(|map| map.get(sym)) {
                return Some(renamed.clone());
            }
            symbol_name_in_unit(names, *sym)
        }
        UnitTypeKind::StaticSelf(_) => Some("Self".to_owned()),
        UnitTypeKind::Capability(cap) => Some(format!("{cap:?}")),
        UnitTypeKind::EnumCase { root, .. } => format_type_in_scope(
            *root,
            typed,
            names,
            source_unit,
            visible_types,
            substitutions,
            renamed_type_params,
            allow_nothing,
            depth + 1,
        ),
        UnitTypeKind::IntegerLiteral(_) | UnitTypeKind::Deferred(_) | UnitTypeKind::Error => None,
    }
}

pub(super) fn resolve_nominal_type_spelling(
    target_id: DeclarationId,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    visible_types: &[(String, DeclarationId)],
) -> Option<String> {
    // Prefer an unambiguous visible name (including explicit alias like `import model.Point as P`).
    for (visible_name, id) in visible_types {
        if *id == target_id {
            let unique = visible_types
                .iter()
                .filter(|(n, _)| n == visible_name)
                .all(|(_, other)| *other == target_id);
            if unique {
                return Some(visible_name.clone());
            }
        }
    }
    // Otherwise fall back to fully qualified `pkg.Name` when non-default package.
    let decl = names
        .index()
        .declarations()
        .iter()
        .find(|d| d.id() == target_id)?;
    if !crate::scope_query::declaration_accessible(names, source_unit, decl) {
        return None;
    }
    if Some(decl.name_span().source_id()) == names.builtin_display_source()
        && !visible_types
            .iter()
            .any(|(n, id)| n == decl.name() && *id != target_id)
    {
        return Some(decl.name().to_owned());
    }
    let pkg = names
        .index()
        .packages()
        .get(decl.package().index())
        .and_then(|p| p.name())?;
    if pkg.is_default() {
        None
    } else {
        Some(format!("{}.{}", pkg.segments().join("."), decl.name()))
    }
}
