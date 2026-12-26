//! 从 leaf 的字段与 wrapper 的全部返回读取来源。第三个布尔形参只能作为分支条件。
mod caller;
mod initializer;
mod project;
pub(super) use caller::{ArmLocalPaths, arm_local_paths, branch_outcomes, with_straight_caller};
pub(super) use initializer::initializer_origin;
pub(super) use project::{
    from_project, project_branch_outcomes, project_caller_in, project_caller_outcome,
};

use crate::host::{bytes, function, message, type_class, with_source};
use lang_frontend::{
    ast::{AstNode, ExpressionId, ItemId, StatementId},
    name_resolution::{
        CompilationUnitNames, SourceUnitId, UnitDeclaration, UnitReferenceTarget, UnitSymbolId,
    },
    parser::{
        Expression, FunctionBody, FunctionForm, Item, LiteralKind, NameMarker, Statement,
        SyntaxAst, VariableKind,
    },
    source::Span,
    type_checking::{
        BorrowReturnOrigin, BuiltinType, CompilationUnitTypes, ParameterMode,
        UnitAggregateProjectionReceiver, UnitCallTarget, UnitCallableSignature, UnitExpressionId,
        UnitTypeId, UnitTypeKind,
    },
};
use lang_frontend_kernel::{
    input::Mode,
    return_origin::{
        Field, FieldReturn, Formal, Forward, Input, Proof, Signature, UnitLengths,
        caller::ArgumentOrder,
    },
};

struct BoundArguments {
    by_parameter: [(UnitSymbolId, Span); 2],
    order: ArgumentOrder,
}

struct Source<'a> {
    ast: &'a SyntaxAst,
    names: &'a CompilationUnitNames,
    typed: &'a CompilationUnitTypes,
    unit: SourceUnitId,
}

fn type_index(types: &mut Vec<UnitTypeId>, ty: UnitTypeId) -> usize {
    types
        .iter()
        .position(|&found| found == ty)
        .unwrap_or_else(|| {
            types.push(ty);
            types.len() - 1
        })
}

struct Callee<'a> {
    declaration: &'a UnitDeclaration,
    signature: &'a UnitCallableSignature,
    body: FunctionBody,
    /// 仅双文件 caller 的初始化调用持有已核对全部返回出口的证明。
    project_proof: Option<&'a Proof<'a, UnitLengths>>,
}

impl<'a> Source<'a> {
    fn item(&self, mut id: ItemId) -> Result<&'a Item, String> {
        loop {
            match self.ast.items().get(id).map_err(message)?.payload() {
                Item::Modified { declaration, .. } => id = *declaration,
                item => return Ok(item),
            }
        }
    }

    fn expression(&self, id: ExpressionId) -> Result<&AstNode<Expression>, String> {
        self.ast.expressions().get(id).map_err(message)
    }

    fn statement(&self, id: StatementId) -> Result<&Statement, String> {
        Ok(self.ast.statements().get(id).map_err(message)?.payload())
    }

    fn callee(&self, decl: &'a UnitDeclaration) -> Result<Callee<'a>, String> {
        let Item::Function {
            form: FunctionForm::Explicit { body, .. },
            extension_receiver: None,
            ..
        } = self.item(decl.root())?
        else {
            return Err("requires an ordinary function with an explicit result".into());
        };
        let signature = self
            .typed
            .signatures()
            .declaration(decl.id())
            .and_then(|d| d.callable())
            .ok_or("missing function signature")?;
        if !signature.type_parameters().is_empty()
            || signature.receiver().is_some()
            || signature.borrow_return().is_none()
        {
            return Err("requires a concrete top-level borrow-return function".into());
        }
        Ok(Callee {
            declaration: decl,
            signature,
            body: *body,
            project_proof: None,
        })
    }

    fn symbol(&self, expr: ExpressionId) -> Result<UnitSymbolId, String> {
        let node = self.expression(expr)?;
        if let Expression::Name = node.payload()
            && let [reference] = self.names.references_at(self.unit, node.span())
            && let UnitReferenceTarget::Symbol(symbol) = reference.target()
        {
            return Ok(*symbol);
        }
        Err("operand must be a resolved name".into())
    }

    fn symbol_span(&self, symbol: UnitSymbolId) -> Result<Span, String> {
        self.names
            .source_units()
            .get(symbol.source_unit().index())
            .and_then(|unit| unit.resolution().symbols().get(symbol.symbol().index()))
            .map(|s| s.span())
            .ok_or_else(|| "missing symbol declaration".into())
    }

    fn signature(
        &self,
        callee: &Callee<'_>,
        flag: Option<UnitSymbolId>,
        types: &mut Vec<UnitTypeId>,
    ) -> Result<(Signature, [UnitSymbolId; 2]), String> {
        let s = callee.signature;
        let Some(BorrowReturnOrigin::Parameter(from)) = s.borrow_return().map(|c| c.origin())
        else {
            return Err("borrow result must declare a parameter source".into());
        };
        let declared = s
            .parameters()
            .get(from)
            .and_then(|p| p.symbol())
            .ok_or("missing declared source")?;
        // Proof 和诊断沿用源码形参下标，只有尾部 guard 可从内核签名省略。
        if let Some(guard) = flag
            && s.parameters().get(2).and_then(|p| p.symbol()) != Some(guard)
        {
            return Err("requires the guard after both origin parameters".into());
        }
        let mut roles = Vec::new();
        let mut formals = Vec::new();
        for p in s.parameters() {
            let sym = p.symbol().ok_or("missing formal symbol")?;
            if p.mode() != ParameterMode::Borrow {
                return Err("requires Shared parameters".into());
            }
            if Some(sym) == flag {
                if Some(p.ty()) != self.typed.types().builtin(BuiltinType::Boolean) {
                    return Err("guard parameter must have Boolean type".into());
                }
                continue;
            }
            roles.push(sym);
            formals.push(Formal {
                mode: Mode::Shared,
                ty: type_index(types, p.ty()),
                span: bytes(self.symbol_span(sym)?),
            });
        }
        if s.parameters().len() != 2 + usize::from(flag.is_some()) {
            return Err("requires two origin parameters and only the selected guard".into());
        }
        let from = roles
            .iter()
            .position(|&sym| sym == declared)
            .ok_or("declared origin is not an operand parameter")?;
        Ok((
            Signature {
                parameters: formals
                    .try_into()
                    .map_err(|_| "expected two Shared operands")?,
                from,
                result: type_index(types, s.return_type()),
            },
            roles
                .try_into()
                .map_err(|_| "expected two source symbols")?,
        ))
    }

    fn leaf_field(
        &self,
        leaf: &Callee<'_>,
        roles: &[UnitSymbolId; 2],
        types: &mut Vec<UnitTypeId>,
    ) -> Result<(Field, FieldReturn), String> {
        let FunctionBody::Expression { expression, .. } = leaf.body else {
            return Err("leaf must return one field expression".into());
        };
        let node = self.expression(expression)?;
        let Expression::Member {
            receiver,
            safe: false,
            ..
        } = node.payload()
        else {
            return Err("leaf must return an ordinary field".into());
        };
        let sym = self.symbol(*receiver)?;
        let root = roles
            .iter()
            .position(|&p| p == sym)
            .ok_or("field root must be a leaf parameter")?;
        let receiver = UnitExpressionId::new(self.unit, *receiver);
        let owner = self
            .typed
            .expression_type(receiver)
            .ok_or("unresolved field owner")?;
        let projection = self
            .typed
            .aggregate_projection(UnitExpressionId::new(self.unit, expression))
            .ok_or("missing resolved field projection")?;
        if projection.receiver() != UnitAggregateProjectionReceiver::Expression(receiver)
            || projection.ty() != leaf.signature.return_type()
        {
            return Err("requires an exact receiver and result type".into());
        }
        let Some(UnitTypeKind::Nominal { declaration, .. }) = self.typed.types().get(owner) else {
            return Err("requires a nominal field owner".into());
        };
        let owner_decl = self
            .names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == *declaration)
            .ok_or("missing owner declaration")?;
        if owner_decl.source_unit() != self.unit || projection.field().source_unit() != self.unit {
            return Err("field owner and field must be declared in the leaf source unit".into());
        }
        let Item::Classifier(owner_ast) = self.item(owner_decl.root())? else {
            return Err("missing classifier syntax".into());
        };
        let field_name = self.symbol_span(projection.field())?;
        let field = owner_ast
            .primary_constructor
            .as_ref()
            .and_then(|ctor| {
                ctor.fields
                    .iter()
                    .find(|f| f.name == NameMarker::Present(field_name))
            })
            .ok_or("not a constructor field of the resolved owner")?;
        let stable = match field.kind {
            VariableKind::Val => true,
            VariableKind::Var => false,
            VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_) => {
                return Err("unexpected field mode".into());
            }
        };
        Ok((
            Field {
                owner: type_index(types, owner),
                ty: type_index(types, projection.ty()),
                stable,
                span: bytes(field_name),
            },
            FieldReturn {
                root,
                field: 0,
                span: bytes(node.span()),
            },
        ))
    }

    fn statement_expression(&self, id: StatementId) -> Result<&Expression, String> {
        let Statement::Expression { expression } = self.statement(id)? else {
            return Err("expected expression statement".into());
        };
        Ok(self.expression(*expression)?.payload())
    }

    fn returned_value(&self, id: StatementId) -> Result<ExpressionId, String> {
        let Expression::Return {
            value: Some(value), ..
        } = self.statement_expression(id)?
        else {
            return Err("expected explicit value return".into());
        };
        Ok(*value)
    }

    fn wrapper_exits(
        &self,
        body: FunctionBody,
    ) -> Result<(Option<UnitSymbolId>, Vec<ExpressionId>), String> {
        match body {
            FunctionBody::Expression { expression, .. } => Ok((None, vec![expression])),
            FunctionBody::Block(block) => {
                let Statement::Block { elements } = self.statement(block)? else {
                    return Err("missing wrapper block".into());
                };
                let [guard, last] = elements[..] else {
                    return Err("expected guarded return followed by final return".into());
                };
                let Expression::If {
                    condition,
                    then_branch,
                    else_branch: None,
                    ..
                } = self.statement_expression(guard)?
                else {
                    return Err("expected if without else".into());
                };
                let Statement::ControlBody { elements } = self.statement(*then_branch)? else {
                    return Err("missing guard body".into());
                };
                let [early] = elements[..] else {
                    return Err("guard must contain exactly one return".into());
                };
                Ok((
                    Some(self.symbol(*condition)?),
                    vec![self.returned_value(early)?, self.returned_value(last)?],
                ))
            }
            FunctionBody::Absent => Err("missing wrapper body".into()),
        }
    }

    /// 按形参顺序保留每个实际名称及其本次出现位置，两个位置可绑定同一 symbol。
    fn direct_arguments(
        &self,
        id: ExpressionId,
        target: &Callee<'_>,
    ) -> Result<BoundArguments, String> {
        let Expression::Call {
            callee, arguments, ..
        } = self.expression(id)?.payload()
        else {
            return Err("expected a direct borrow-return call".into());
        };
        let call = self
            .typed
            .call(UnitExpressionId::new(self.unit, id))
            .ok_or("missing selected call")?;
        if !matches!(self.expression(*callee)?.payload(), Expression::Name)
            || call.receiver().is_some()
            || call.target() != UnitCallTarget::Declaration(target.declaration.id())
            || call.borrow_return() != target.signature.borrow_return()
            || call.return_type() != target.signature.return_type()
        {
            return Err("expected a direct call to the selected borrow-return function".into());
        }
        let guard_type = target
            .project_proof
            .and_then(|proof| {
                target
                    .signature
                    .parameters()
                    .get(proof.signature().parameters.len())
            })
            .map(|parameter| parameter.ty());
        let arity = 2 + usize::from(guard_type.is_some());
        if target.signature.parameters().len() != arity
            || arguments.len() != arity
            || call.arguments().len() != arity
        {
            if guard_type.is_some() {
                return Err("expected two Shared arguments and a literal guard".into());
            }
            return Err("expected two Shared arguments".into());
        }
        let mut mapping = [None; 2];
        for arg in call.arguments() {
            let actual = arguments
                .get(arg.argument_index())
                .ok_or("missing source argument")?
                .value;
            if let Some(guard) = guard_type
                && arg.parameter_index() == 2
            {
                if arg.mode() != ParameterMode::Borrow
                    || arg.parameter_type() != guard
                    || self
                        .typed
                        .expression_type(UnitExpressionId::new(self.unit, actual))
                        != Some(guard)
                    || !matches!(
                        self.expression(actual)?.payload(),
                        Expression::Literal(LiteralKind::Boolean(_))
                    )
                {
                    return Err("guard argument must be a Boolean literal".into());
                }
                continue;
            }
            let sym = self.symbol(actual)?;
            let slot = mapping
                .get_mut(arg.parameter_index())
                .ok_or("invalid parameter index")?;
            if slot
                .replace(((sym, self.expression(actual)?.span()), arg.argument_index()))
                .is_some()
                || arg.mode() != ParameterMode::Borrow
                || self.typed.symbol_type(sym) != Some(arg.parameter_type())
            {
                return Err("requires a unique exact typed Shared argument mapping".into());
            }
        }
        let [Some((first, first_index)), Some((second, second_index))] = mapping else {
            return Err("unmapped Shared argument".into());
        };
        let order = match first_index.cmp(&second_index) {
            std::cmp::Ordering::Less => ArgumentOrder::Declaration,
            std::cmp::Ordering::Greater => ArgumentOrder::Reversed,
            std::cmp::Ordering::Equal => {
                return Err("each formal must bind its own source argument".into());
            }
        };
        Ok(BoundArguments {
            by_parameter: [first, second],
            order,
        })
    }

    fn forward(
        &self,
        id: ExpressionId,
        leaf: &Callee<'_>,
        wrapper_roles: &[UnitSymbolId; 2],
    ) -> Result<Forward, String> {
        let [first, second] = self.direct_arguments(id, leaf)?.by_parameter;
        let role = |symbol| {
            wrapper_roles
                .iter()
                .position(|&p| p == symbol)
                .ok_or("forwarded argument must be a wrapper origin parameter")
        };
        Ok(Forward {
            arguments: [role(first.0)?, role(second.0)?],
            span: bytes(self.expression(id)?.span()),
        })
    }
}

/// 共享类型表按同一快照的类型身份编号，表达式与声明从各自函数的语法树读取。
fn assemble<S>(
    leaf_source: &Source<'_>,
    leaf: &Callee<'_>,
    wrapper_source: &Source<'_>,
    wrapper: &Callee<'_>,
    source_len: S,
) -> Result<(Input<S>, Vec<UnitTypeId>), String> {
    if leaf.signature.return_type() != wrapper.signature.return_type() {
        return Err("wrapper and leaf must return the same type".into());
    }
    let (flag, exit_ids) = wrapper_source.wrapper_exits(wrapper.body)?;
    let mut types = Vec::new();
    let (leaf_sig, leaf_roles) = leaf_source.signature(leaf, None, &mut types)?;
    let (wrapper_sig, wrapper_roles) = wrapper_source.signature(wrapper, flag, &mut types)?;
    let (field, returned) = leaf_source.leaf_field(leaf, &leaf_roles, &mut types)?;
    let exits = exit_ids
        .into_iter()
        .map(|id| wrapper_source.forward(id, leaf, &wrapper_roles))
        .collect::<Result<_, _>>()?;
    let input = Input {
        source_len,
        types: types
            .iter()
            .map(|&ty| type_class(leaf_source.typed, ty))
            .collect::<Result<_, _>>()?,
        fields: vec![field],
        leaf: leaf_sig,
        returned,
        wrapper: wrapper_sig,
        exits,
    };
    Ok((input, types))
}

fn with_origin<T>(
    source: &str,
    leaf: &str,
    wrapper: &str,
    project: impl FnOnce(&Source<'_>, &Callee<'_>, Input, Vec<UnitTypeId>) -> Result<T, String>,
) -> Result<T, String> {
    with_source(source, |ast, names, typed| {
        let leaf_decl = function(names, leaf)?;
        let wrapper_decl = function(names, wrapper)?;
        if leaf_decl.id() == wrapper_decl.id() {
            return Err("leaf and wrapper must be distinct".into());
        }
        let facts = Source {
            ast,
            names,
            typed,
            unit: leaf_decl.source_unit(),
        };
        let leaf = facts.callee(leaf_decl)?;
        let wrapper = facts.callee(wrapper_decl)?;
        let (input, types) = assemble(&facts, &leaf, &facts, &wrapper, source.len())?;
        project(&facts, &wrapper, input, types)
    })
}

/// 仅提取两个具名函数的来源，与调用方借用存活期无关。
pub(super) fn from_source(source: &str, leaf: &str, wrapper: &str) -> Result<Input, String> {
    with_origin(source, leaf, wrapper, |_, _, input, _| Ok(input))
}
