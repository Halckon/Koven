//! Match a checked non-null use against a whole owned local, never a projection.
use super::RefineInputs;
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::UnitSymbolId,
    parser::Expression,
    type_checking::{
        BuiltinType, Copyability, IntrinsicTypeConstructor, NominalKind, UnitExpressionId,
        UnitStatementId, UnitTypeId, UnitTypeKind,
    },
};

pub(super) fn source(
    inputs: &RefineInputs<'_>,
    expression: ExpressionId,
    declared: UnitTypeId,
) -> Option<(UnitSymbolId, UnitTypeId)> {
    let ast = inputs.parsed.ast();
    let mut root = expression;
    let node = loop {
        let node = ast.expressions().get(root).ok()?;
        match node.payload() {
            Expression::Group { expression } => root = *expression,
            Expression::Name => break node,
            _ => return None,
        }
    };
    let span = node.span();
    let symbol = *inputs.references.get(&(span.start(), span.end()))?;
    if inputs.parameters.contains(&symbol)
        || inputs
            .owned
            .formed_owned_locals()
            .binary_search(&symbol)
            .is_err()
    {
        return None;
    }
    let at = |id| UnitExpressionId::new(inputs.source_unit, id);
    let fact = inputs.typed.non_null_use(at(root))?;
    if inputs.typed.nullable_when_use(at(root)).is_some() {
        return None;
    }
    let inner = inputs.concrete(declared)?;
    let wrapper = inputs.concrete(inputs.typed.symbol_type(symbol)?)?;
    let types = inputs.typed.types();
    let UnitTypeKind::Nominal {
        declaration,
        arguments,
    } = types.get(inner)?
    else {
        return None;
    };
    (symbol == fact.symbol()
        && inputs.concrete(fact.declared_type())? == wrapper
        && inputs.concrete(fact.narrowed_type())? == inner
        && inputs.concrete(inputs.typed.expression_type(at(expression))?)? == inner
        && types.get(wrapper) == Some(&UnitTypeKind::Nullable(inner))
        && inputs.typed.copyability(inner) == Copyability::MoveOnly
        && inputs.typed.is_resource_type(inner) == Some(false)
        && arguments.is_empty()
        && inputs
            .typed
            .signatures()
            .declaration(*declaration)?
            .nominal()?
            .kind()
            == NominalKind::Class)
        .then_some((symbol, inner))
}

impl RefineInputs<'_> {
    /// 是否为普通 class；其可空形式与内值共用同一句柄，可在非空边整体移出。
    pub(super) fn is_class_kind(&self, kind: &UnitTypeKind) -> bool {
        let UnitTypeKind::Nominal { declaration, .. } = kind else {
            return false;
        };
        self.typed
            .signatures()
            .declaration(*declaration)
            .and_then(|signature| signature.nominal())
            .is_some_and(|nominal| nominal.kind() == NominalKind::Class)
    }

    /// SPEC-1334：捕获在 lambda 形成时已收窄且 body 依赖该收窄时，返回其内值类型。
    /// 只覆盖有共享视图表示的 MoveOnly 内值；其余形状留在明确的不支持诊断。
    pub(super) fn thunk_entry_narrowing(
        &self,
        thunk: &super::RefineThunk,
        capture: &super::RefineThunkCapture,
    ) -> Option<UnitTypeId> {
        let body = UnitStatementId::new(self.source_unit, thunk.body);
        if capture.captured_view
            || capture.callable_view.is_some()
            || !self.typed.lambda_entry_non_null(body, capture.symbol)
        {
            return None;
        }
        let nullable = self.concrete(capture.ty)?;
        let UnitTypeKind::Nullable(inner) = *self.typed.types().get(nullable)? else {
            return None;
        };
        let kind = self.typed.types().get(inner)?;
        (self.typed.copyability(inner) == Copyability::Copyable
            || matches!(
                kind,
                UnitTypeKind::Builtin(BuiltinType::String)
                    | UnitTypeKind::Intrinsic {
                        constructor: IntrinsicTypeConstructor::Rc,
                        ..
                    }
            )
            || self.is_class_kind(kind))
        .then_some(inner)
    }
}
