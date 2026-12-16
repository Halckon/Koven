//! A synchronous callback can lend its own ordinary entry parameter to a child.
//! This is not a projection of the enclosing thunk's captured environment.
use super::*;
use lang_frontend::{
    ownership_checking::LoanKind as CheckedLoanKind,
    parser::ParsedFile,
    type_checking::{CompilationUnitTypes, UnitCallTarget},
};
use std::collections::BTreeSet;

pub(super) struct Arguments(BTreeSet<UnitExpressionId>);

impl Arguments {
    /// Index once per layout pass, not once per nested closure or specialization.
    pub(super) fn index(
        files: &[&ParsedFile],
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
    ) -> Self {
        let mut direct = BTreeSet::new();
        for call in typed.calls() {
            let id = call.expression();
            if !matches!(call.target(), UnitCallTarget::Declaration(_))
                || owned.call_may_dispatch(id) != Some(true)
            {
                continue;
            }
            let Some(ast) = files.get(id.source_unit().index()).map(|file| file.ast()) else {
                continue;
            };
            let Ok(node) = ast.expressions().get(id.expression()) else {
                continue;
            };
            let Expression::Call { arguments, .. } = node.payload() else {
                continue;
            };
            for mapping in call.arguments() {
                if mapping.mode() != ParameterMode::Borrow || mapping.crosses_thread() {
                    continue;
                }
                let Some(arg) = arguments.get(mapping.argument_index()) else {
                    continue;
                };
                let child = UnitExpressionId::new(id.source_unit(), arg.value);
                if ast
                    .expressions()
                    .get(arg.value)
                    .is_ok_and(|expr| matches!(expr.payload(), Expression::Lambda { .. }))
                    && owned.call_argument_completed(child)
                {
                    direct.insert(child);
                }
            }
        }
        Self(direct)
    }

    pub(super) fn admits(
        &self,
        parsed: &ParsedFile,
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        inner: UnitExpressionId,
        outer: UnitExpressionId,
    ) -> bool {
        let check = || {
            if !self.0.contains(&inner)
                || !self.0.contains(&outer)
                || owned.closure(inner)?.move_owned()
                || owned.closure(outer)?.move_owned()
            {
                return None;
            }
            let mut captures = owned.captures_of(inner);
            let field = captures.next()?;
            let UnitClosureCaptureSource::Symbol(source) = field.source() else {
                return None;
            };
            if captures.next().is_some()
                || field.mode() != ClosureCaptureMode::Shared
                || field.effect() != ClosureCaptureEffect::Borrow
                || field.borrow_kind() != Some(CheckedLoanKind::Shared)
                || source.source_unit() != outer.source_unit()
                || inner.source_unit() != outer.source_unit()
            {
                return None;
            }
            let unit = names
                .names()
                .source_units()
                .get(source.source_unit().index())?;
            let symbol = unit.resolution().symbols().get(source.symbol().index())?;
            let parent = parsed.ast().expressions().get(outer.expression()).ok()?;
            let Expression::Lambda { parameters, .. } = parent.payload() else {
                return None;
            };
            let [formal] = parameters.as_slice() else {
                return None;
            };
            let UnitTypeKind::Function { parameters, .. } =
                typed.types().get(typed.expression_type(outer)?)?
            else {
                return None;
            };
            let [parameter] = parameters.as_slice() else {
                return None;
            };
            (symbol.kind() == SymbolKind::LambdaParameter
                && symbol.span() == *formal
                && parameter.mode() == ParameterMode::Borrow
                && parameter.ty() == field.ty()
                && typed.body_symbol_types().get(&source) == Some(&field.ty())
                && typed.copyability(field.ty()) == Copyability::Copyable
                && matches!(
                    typed.types().get(field.ty()),
                    Some(UnitTypeKind::Builtin(_))
                )
                && !matches!(
                    builtin_type(typed, field.ty()),
                    Some(BuiltinType::Unit | BuiltinType::Nothing | BuiltinType::Any)
                ))
            .then_some(())
        };
        check().is_some()
    }
}
