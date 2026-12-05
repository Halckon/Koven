//! 临时值只在正常初始化后进入内核。这里核对来源，避免略过构造实参中的移动。
use super::{Replay, Span, bytes, message};
use lang_frontend::{
    ast::ExpressionId,
    name_resolution::SymbolKind,
    parser::{CallArgument, Expression, LiteralKind},
    type_checking::{
        BuiltinType, CallableResultSource, ExpressionCategory, NominalKind, UnitConstructionTarget,
        UnitDestructuringDescriptor, UnitExpressionId, UnitNominalSignature, UnitTypeId,
        UnitTypeKind,
    },
};

impl Replay<'_> {
    fn factory_type(&self, expr: ExpressionId) -> Result<UnitTypeId, String> {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.ast.expressions().get(expr).map_err(message)?.payload()
        else {
            return Err("expected a direct factory initializer".into());
        };
        let (call, decl) = self.direct_call(expr, *callee)?;
        let signature = self
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|d| d.callable())
            .ok_or("missing factory signature")?;
        let ty = call.return_type();
        if decl.source_unit() != self.unit
            || decl.kind() != SymbolKind::Function
            || !arguments.is_empty()
            || !type_arguments.is_empty()
            || !call.arguments().is_empty()
            || !signature.parameters().is_empty()
            || !signature.type_parameters().is_empty()
            || !signature.has_body()
            || signature.receiver().is_some()
            || call.aborts()
            || call.result_source() != CallableResultSource::Owned
            || signature.return_type() != ty
            || self
                .typed
                .expression_type(UnitExpressionId::new(self.unit, expr))
                != Some(ty)
        {
            return Err(
                "requires a concrete zero-argument source factory with an owned result".into(),
            );
        }
        Ok(ty)
    }

    pub(super) fn constructor_arguments(
        &self,
        expr: ExpressionId,
    ) -> Result<&[CallArgument], String> {
        let Expression::Call {
            callee, arguments, ..
        } = self.ast.expressions().get(expr).map_err(message)?.payload()
        else {
            return Err("expected direct construction".into());
        };
        let target = self.ast.expressions().get(*callee).map_err(message)?;
        if !matches!(target.payload(), Expression::Name) {
            return Err("expected a direct constructor name".into());
        }
        Ok(arguments)
    }

    fn int_literal(&self, expr: ExpressionId) -> Result<bool, String> {
        let node = self.ast.expressions().get(expr).map_err(message)?;
        Ok(
            matches!(node.payload(), Expression::Literal(LiteralKind::Integer(_)))
                && self
                    .typed
                    .expression_type(UnitExpressionId::new(self.unit, expr))
                    .is_some_and(|ty| Some(ty) == self.typed.types().builtin(BuiltinType::Int)),
        )
    }

    fn check_operand(&self, expr: ExpressionId) -> Result<(), String> {
        if self.int_literal(expr)? {
            return Ok(());
        }
        let id = UnitExpressionId::new(self.unit, expr);
        let Some(ctor) = self.typed.construction(id) else {
            self.factory_type(expr)?;
            return Ok(());
        };
        let UnitConstructionTarget::Nominal(owner) = ctor.target() else {
            return Err("expected an ordinary class constructor".into());
        };
        if self
            .typed
            .signatures()
            .declaration(owner)
            .and_then(|d| d.nominal())
            .map(|n| n.kind())
            != Some(NominalKind::Class)
        {
            return Err("expected a direct ordinary class constructor".into());
        }
        for arg in self.constructor_arguments(expr)? {
            if !self.int_literal(arg.value)? {
                return Err("nested class construction requires Int literals".into());
            }
        }
        Ok(())
    }

    pub(super) fn initializer_origins(
        &self,
        expr: ExpressionId,
        split: &UnitDestructuringDescriptor,
        nominal: &UnitNominalSignature,
    ) -> Result<Vec<Span>, String> {
        let ty = split.source_type();
        if let Some((_, root_type)) = self.root {
            self.require_root(expr)?;
            if root_type != ty {
                return Err("split source differs from the root".into());
            }
            return Ok(vec![]);
        }
        let id = UnitExpressionId::new(self.unit, expr);
        let Some(ctor) = self.typed.construction(id) else {
            if self.factory_type(expr)? != ty {
                return Err("split source differs from the factory result".into());
            }
            return Ok(vec![]);
        };
        let arguments = self.constructor_arguments(expr)?;
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.typed.types().get(ty) else {
            return Err("expected a nominal split source".into());
        };
        if ctor.target() != UnitConstructionTarget::Nominal(*declaration)
            || ctor.result_type() != ty
            || self.typed.expression_type(id) != Some(ty)
            || ctor.arguments().len() != nominal.fields().len()
            || arguments.len() != ctor.arguments().len()
        {
            return Err("expected a complete construction of the split value class".into());
        }
        // 描述符按声明排列。只用求值下标回到源码实参，同型字段也不能按位置猜测。
        let mut origins = Vec::new();
        for (field, mapping) in ctor.arguments().iter().enumerate() {
            let value = arguments
                .get(mapping.evaluation_index())
                .ok_or("missing constructor operand")?
                .value;
            if mapping.parameter_index() != field
                || mapping.parameter_symbol() != Some(nominal.fields()[field].symbol())
                || mapping.parameter_type() != split.components()[field].ty()
                || mapping.argument() != UnitExpressionId::new(self.unit, value)
                || mapping.category() != ExpressionCategory::Temporary
                || self.typed.expression_type(mapping.argument()) != Some(mapping.parameter_type())
            {
                return Err("constructor operand differs from its split field".into());
            }
            self.check_operand(value)?;
            origins.push(bytes(
                self.ast.expressions().get(value).map_err(message)?.span(),
            ));
        }
        Ok(origins)
    }
}
