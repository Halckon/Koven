//! SPEC-0392 §927–§928 共享模块：闭合域 `when` 表达式缺失分支分析。

use std::collections::BTreeSet;

use lang_frontend::{
    ast::ExpressionId,
    name_resolution::{
        CompilationUnitNames, DeclarationId, Namespace, SourceUnitId, UnitReferenceTarget,
        UnitSymbolId,
    },
    parser::{Expression, LiteralKind, ParsedFile, WhenCondition, WhenEntry},
    source::Span,
    type_checking::{
        BuiltinType, CompilationUnitTypes, NominalKind, UnitExpressionId, UnitTypeId, UnitTypeKind,
        UnitTypeRefId,
    },
};

use crate::code_actions::resolve_nominal_type_spelling;

/// 一条尚未被 `when` 覆盖的闭合域分支。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MissingWhenBranch {
    /// 无载荷枚举变体（`Sig.Wait`）。
    UnitEnumCase {
        enum_spelling: String,
        case_name: String,
    },
    /// 带载荷枚举变体（`is Sig.Hold`）。
    PayloadEnumCase {
        enum_spelling: String,
        case_name: String,
    },
    /// 布尔字面量（`true` / `false`）。
    Bool(bool),
    /// 空值字面量（`null`）。
    Null,
}

impl MissingWhenBranch {
    /// 返回合法的 Koven `when` 条件模式文本。
    pub(crate) fn pattern(&self) -> String {
        match self {
            Self::UnitEnumCase {
                enum_spelling,
                case_name,
            } => format!("{enum_spelling}.{case_name}"),
            Self::PayloadEnumCase {
                enum_spelling,
                case_name,
            } => format!("is {enum_spelling}.{case_name}"),
            Self::Bool(true) => "true".to_owned(),
            Self::Bool(false) => "false".to_owned(),
            Self::Null => "null".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Atom {
    Bool(bool),
    Null,
    Case(UnitSymbolId),
}

enum ClosedDomain {
    Boolean {
        nullable: bool,
    },
    Enum {
        decl_id: DeclarationId,
        spelling: String,
        cases: Vec<(UnitSymbolId, UnitSymbolId, String, bool)>, // (type_sym, value_sym, name, is_unit)
        nullable: bool,
    },
}

/// 计算闭合域 `when (subject)` 尚未覆盖的分支列表；若已有 `else` 或主语非闭合域则返回空。
pub(crate) fn missing_when_branches(
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    parsed: &ParsedFile,
    source_unit: SourceUnitId,
    subject: ExpressionId,
    entries: &[WhenEntry],
    visible_types: &[(String, DeclarationId)],
) -> Vec<MissingWhenBranch> {
    if entries.iter().any(|e| e.else_span.is_some()) {
        return Vec::new();
    }
    let Some(subj_ty) = typed.expression_type(UnitExpressionId::new(source_unit, subject)) else {
        return Vec::new();
    };
    let Some(domain) =
        classify_closed_domain(subj_ty, typed, names, source_unit, visible_types, false)
    else {
        return Vec::new();
    };

    let mut covered: BTreeSet<Atom> = BTreeSet::new();
    for entry in entries {
        for cond in &entry.conditions {
            collect_condition_coverage(
                cond,
                &domain,
                typed,
                parsed,
                names,
                source_unit,
                &mut covered,
            );
        }
    }

    let mut missing = Vec::new();
    match domain {
        ClosedDomain::Boolean { nullable } => {
            for b in [true, false] {
                if !covered.contains(&Atom::Bool(b)) {
                    missing.push(MissingWhenBranch::Bool(b));
                }
            }
            if nullable && !covered.contains(&Atom::Null) {
                missing.push(MissingWhenBranch::Null);
            }
        }
        ClosedDomain::Enum {
            spelling,
            cases,
            nullable,
            ..
        } => {
            for (type_sym, _value_sym, case_name, is_unit) in cases {
                if covered.contains(&Atom::Case(type_sym)) {
                    continue;
                }
                if is_unit {
                    missing.push(MissingWhenBranch::UnitEnumCase {
                        enum_spelling: spelling.clone(),
                        case_name,
                    });
                } else {
                    missing.push(MissingWhenBranch::PayloadEnumCase {
                        enum_spelling: spelling.clone(),
                        case_name,
                    });
                }
            }
            if nullable && !covered.contains(&Atom::Null) {
                missing.push(MissingWhenBranch::Null);
            }
        }
    }
    missing
}

fn classify_closed_domain(
    ty: UnitTypeId,
    typed: &CompilationUnitTypes,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    visible_types: &[(String, DeclarationId)],
    nullable: bool,
) -> Option<ClosedDomain> {
    match typed.types().get(ty)? {
        UnitTypeKind::Nullable(inner) => {
            classify_closed_domain(*inner, typed, names, source_unit, visible_types, true)
        }
        UnitTypeKind::EnumCase { root, .. } => {
            classify_closed_domain(*root, typed, names, source_unit, visible_types, nullable)
        }
        UnitTypeKind::Builtin(BuiltinType::Boolean) => Some(ClosedDomain::Boolean { nullable }),
        UnitTypeKind::Nominal { declaration, .. } => {
            let nominal = typed
                .signatures()
                .declaration(*declaration)
                .and_then(|s| s.nominal())?;
            if nominal.kind() != NominalKind::EnumClass {
                return None;
            }
            let spelling =
                resolve_nominal_type_spelling(*declaration, names, source_unit, visible_types)?;
            let is_generic = !nominal.type_parameters().is_empty();
            let cases = nominal
                .enum_cases()
                .iter()
                .map(|c| {
                    (
                        c.type_symbol(),
                        c.value_symbol(),
                        c.name().to_owned(),
                        c.payloads().is_empty() && !is_generic,
                    )
                })
                .collect();
            Some(ClosedDomain::Enum {
                decl_id: *declaration,
                spelling,
                cases,
                nullable,
            })
        }
        _ => None,
    }
}

fn collect_condition_coverage(
    cond: &WhenCondition,
    domain: &ClosedDomain,
    typed: &CompilationUnitTypes,
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    covered: &mut BTreeSet<Atom>,
) {
    match cond {
        WhenCondition::Expression(expr_id) => {
            collect_expr_coverage(*expr_id, domain, parsed, names, source_unit, covered);
        }
        WhenCondition::TypeTest {
            negated: false,
            type_ref,
            ..
        } => {
            let Some(ty) = typed.type_ref_type(UnitTypeRefId::new(source_unit, *type_ref)) else {
                return;
            };
            match typed.types().get(ty) {
                Some(UnitTypeKind::EnumCase { case, .. }) => {
                    covered.insert(Atom::Case(*case));
                }
                Some(UnitTypeKind::Nominal { declaration, .. }) => {
                    if let ClosedDomain::Enum { decl_id, cases, .. } = domain
                        && decl_id == declaration
                    {
                        for (type_sym, ..) in cases {
                            covered.insert(Atom::Case(*type_sym));
                        }
                    }
                }
                Some(UnitTypeKind::Builtin(BuiltinType::Boolean)) => {
                    covered.insert(Atom::Bool(true));
                    covered.insert(Atom::Bool(false));
                }
                _ => {}
            }
        }
        WhenCondition::TypeTest { negated: true, .. } | WhenCondition::Contains { .. } => {}
    }
}

fn collect_expr_coverage(
    expr_id: ExpressionId,
    domain: &ClosedDomain,
    parsed: &ParsedFile,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    covered: &mut BTreeSet<Atom>,
) {
    let Ok(node) = parsed.ast().expressions().get(expr_id) else {
        return;
    };
    match node.payload() {
        Expression::Literal(LiteralKind::Boolean(b)) => {
            covered.insert(Atom::Bool(*b));
        }
        Expression::Literal(LiteralKind::Null) => {
            covered.insert(Atom::Null);
        }
        Expression::Group { expression } => {
            collect_expr_coverage(*expression, domain, parsed, names, source_unit, covered);
        }
        Expression::Name => {
            mark_value_ref_case(node.span(), domain, names, source_unit, covered);
        }
        Expression::Member { name_span, .. } => {
            mark_value_ref_case(*name_span, domain, names, source_unit, covered);
        }
        _ => {}
    }
}

fn mark_value_ref_case(
    span: Span,
    domain: &ClosedDomain,
    names: &CompilationUnitNames,
    source_unit: SourceUnitId,
    covered: &mut BTreeSet<Atom>,
) {
    let ClosedDomain::Enum { cases, .. } = domain else {
        return;
    };
    let Some(UnitReferenceTarget::Symbol(sym)) = names
        .references()
        .iter()
        .find(|r| {
            r.source_unit() == source_unit
                && r.span() == span
                && r.namespace() == Some(Namespace::Value)
        })
        .map(|r| r.target())
    else {
        return;
    };
    if let Some((type_sym, ..)) = cases
        .iter()
        .find(|(_, value_sym, _, is_unit)| *value_sym == *sym && *is_unit)
    {
        covered.insert(Atom::Case(*type_sym));
    }
}
