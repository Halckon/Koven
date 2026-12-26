//! 已初始化的独立根必须来自一次无附带行为的普通 class 构造。
use super::{Facts, Root};
use crate::host::type_class;
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::SymbolKind,
    parser::{ClassifierKind, Expression, Item, LiteralKind, NameMarker, Statement, VariableKind},
    type_checking::{
        BuiltinType, ExpressionCategory, UnitConstructionTarget, UnitTypeId, UnitTypeKind,
        UnitTypeRefId,
    },
};
use lang_frontend_kernel::input::TypeClass;

impl Facts<'_> {
    pub(super) fn declare(&self, id: StatementId) -> Result<Root, String> {
        let Statement::LocalVariable { declaration } = self.statement(id)?.payload() else {
            return Err("only fresh root declarations may precede the method call".into());
        };
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            type_ref,
            ..
        } = self.item(*declaration)?
        else {
            return Err("requires a named root variable".into());
        };
        let mutable = match kind {
            VariableKind::Val => false,
            VariableKind::Var => true,
            VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_) => {
                return Err("requires an owning root declaration".into());
            }
        };
        let symbol = self.symbol_at(*name, SymbolKind::Variable)?;
        let ty = self.constructor(*initializer)?;
        if self.typed.symbol_type(symbol) != Some(ty)
            || type_ref.is_some_and(|r| {
                self.typed.type_ref_type(UnitTypeRefId::new(self.unit, r)) != Some(ty)
            })
        {
            return Err("root type differs from its constructed value".into());
        }
        Ok(Root {
            symbol,
            mutable,
            ty,
        })
    }

    fn constructor(&self, expr: ExpressionId) -> Result<UnitTypeId, String> {
        let Expression::Call {
            callee,
            arguments,
            type_arguments,
            ..
        } = self.expression(expr)?.payload()
        else {
            return Err("requires a fresh nominal constructor".into());
        };
        let [arg] = arguments.as_slice() else {
            return Err("requires one literal constructor operand".into());
        };
        let literal = self.expression(arg.value)?;
        if !matches!(self.expression(*callee)?.payload(), Expression::Name)
            || !type_arguments.is_empty()
            || arg.named_prefix.is_some()
            || arg.mode_marker.is_some()
            || arg.span != literal.span()
            || !matches!(
                literal.payload(),
                Expression::Literal(LiteralKind::Integer(_))
            )
        {
            return Err("requires a direct constructor with one positional Int literal".into());
        }
        let ctor = self
            .typed
            .construction(self.id(expr))
            .ok_or("missing nominal construction")?;
        let UnitConstructionTarget::Nominal(owner) = ctor.target() else {
            return Err("expected a nominal class".into());
        };
        let ty = ctor.result_type();
        let int = self.builtin(BuiltinType::Int)?;
        let [mapping] = ctor.arguments() else {
            return Err("missing constructor field mapping".into());
        };
        if !matches!(self.typed.types().get(ty), Some(UnitTypeKind::Nominal { declaration, arguments })
            if *declaration == owner && arguments.is_empty())
            || self.typed.expression_type(self.id(expr)) != Some(ty)
            || self.typed.expression_type(self.id(arg.value)) != Some(int)
            || mapping.argument() != self.id(arg.value)
            || mapping.parameter_index() != 0
            || mapping.evaluation_index() != 0
            || mapping.parameter_type() != int
            || mapping.category() != ExpressionCategory::Temporary
            || type_class(self.typed, ty)? != TypeClass::PureMoveOnly
        {
            return Err("constructor must produce an ordinary MoveOnly root from Int".into());
        }
        let declaration = self
            .names
            .index()
            .declarations()
            .get(owner.index())
            .ok_or("missing constructor declaration")?;
        if declaration.source_unit() != self.unit {
            return Err("constructor belongs to another source".into());
        }
        let Item::Classifier(class) = self.item(declaration.root())? else {
            return Err("expected a source class".into());
        };
        let signature = self
            .typed
            .signatures()
            .declaration(owner)
            .and_then(|s| s.nominal())
            .ok_or("missing nominal signature")?;
        if !matches!(class.kind, ClassifierKind::Class { .. })
            || !class.type_parameters.is_empty()
            || !class.supertypes.is_empty()
            || signature.has_deinit()
            || !matches!(signature.fields(), [field] if field.ty() == int && Some(field.symbol()) == mapping.parameter_symbol())
        {
            return Err(
                "requires an ordinary class with a single Int field and no deinit or supertypes"
                    .into(),
            );
        }
        if let Some(body) = &class.body {
            for &member in &body.members {
                if !matches!(self.item(member)?, Item::Function { .. }) {
                    return Err("only methods may accompany the constructor field".into());
                }
            }
        }
        Ok(ty)
    }
}
