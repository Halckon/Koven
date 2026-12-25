//! A synchronous callback can lend its own bindings and shared captures to a child
//! callback that is itself lent for one call (SPEC-1360).
use super::*;
use lang_frontend::{
    ownership_checking::{LoanKind as CheckedLoanKind, UnitClosureCaptureDescriptor},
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

    /// Both literals are lent synchronously, so the child only borrows values that outlive
    /// its call: names the parent declares itself, or what the parent already borrows.
    /// The child environment stores its own reborrow, never the parent's environment.
    pub(super) fn admits(
        &self,
        parsed: &ParsedFile,
        names: &ValidatedCompilationUnitNames,
        typed: &CompilationUnitTypes,
        owned: &dyn UnitLoweringFacts,
        inner: UnitExpressionId,
        outer: UnitExpressionId,
    ) -> bool {
        let borrowed = |id| {
            owned
                .closure(id)
                .is_some_and(|closure| !closure.move_owned())
        };
        if !self.0.contains(&inner)
            || !self.0.contains(&outer)
            || inner.source_unit() != outer.source_unit()
            || !borrowed(inner)
            || !borrowed(outer)
        {
            return false;
        }
        let lent = |field: &UnitClosureCaptureDescriptor| {
            field.mode() == ClosureCaptureMode::Shared
                && field.effect() == ClosureCaptureEffect::Borrow
                && match field.source() {
                    UnitClosureCaptureSource::Symbol(_) => {
                        field.borrow_kind() == Some(CheckedLoanKind::Shared)
                    }
                    UnitClosureCaptureSource::This => true,
                }
        };
        let Ok(parent) = parsed.ast().expressions().get(outer.expression()) else {
            return false;
        };
        // A mutating parent is lowered as a private worker without an environment.
        owned.captures_of(outer).all(&lent)
            && owned.captures_of(inner).all(|field| {
                lent(field)
                    && plain_storage(typed, field.ty())
                    && (owned
                        .captures_of(outer)
                        .any(|held| held.source() == field.source() && held.ty() == field.ty())
                        || declared_within(names, parent.span(), field.source()))
            })
    }
}

/// Callable values and range descriptors keep their own capture proofs, and a type parameter
/// could stand for either. A nullable capture may be read through the parent's non-null
/// proof, which a child body cannot rebuild yet.
fn plain_storage(typed: &CompilationUnitTypes, ty: UnitTypeId) -> bool {
    use lang_frontend::type_checking::IntrinsicTypeConstructor;
    match typed.types().get(ty) {
        Some(UnitTypeKind::Builtin(builtin)) => !matches!(
            builtin,
            BuiltinType::Unit | BuiltinType::Nothing | BuiltinType::Any
        ),
        Some(UnitTypeKind::Nominal { .. }) => true,
        Some(UnitTypeKind::Intrinsic { constructor, .. }) => matches!(
            constructor,
            IntrinsicTypeConstructor::Array
                | IntrinsicTypeConstructor::List
                | IntrinsicTypeConstructor::MutableList
                | IntrinsicTypeConstructor::Map
                | IntrinsicTypeConstructor::MutableMap
                | IntrinsicTypeConstructor::Box
                | IntrinsicTypeConstructor::Rc
        ),
        _ => false,
    }
}

/// The parent's own formal, local, or loop binding.
fn declared_within(
    names: &ValidatedCompilationUnitNames,
    parent: Span,
    source: UnitClosureCaptureSource,
) -> bool {
    let UnitClosureCaptureSource::Symbol(symbol) = source else {
        return false;
    };
    names
        .names()
        .source_units()
        .get(symbol.source_unit().index())
        .and_then(|unit| unit.resolution().symbols().get(symbol.symbol().index()))
        .is_some_and(|declaration| strictly_contains(parent, declaration.span()))
}
