//! 从同一份被调方证明和 caller 初始化开始，重放直线和单层分支的完整路径。
mod branches;
use super::{Callee, Source, initializer::Binding, type_index, with_origin};
use crate::host::{bytes, function, message, type_class};
pub(crate) use branches::{ArmLocalPaths, arm_local_paths, branch_outcomes};
use koven_offline_kernel::{
    input::{Argument, Mode, Span, TypeClass},
    return_origin::{
        self,
        caller::{self, ArgumentOrder, Event, Outcome, ValueParameter},
    },
};
use lang_frontend::{
    ast::{ExpressionId, StatementId},
    name_resolution::{SymbolKind, UnitDeclaration, UnitSymbolId},
    parser::{Expression, Item, NameMarker, Statement, StringPart, VariableKind},
    source::Span as SourceSpan,
    type_checking::{
        BuiltinType, CallableResultSource, ParameterMode, UnitAggregateProjectionReceiver,
        UnitCallArgumentDescriptor, UnitCallDescriptor, UnitCallTarget, UnitConstructionTarget,
        UnitExpressionId, UnitTypeId,
    },
};

/// 源构造器的声明名及本次来源证明类型表内的实例化类型。
struct Owner {
    name: SourceSpan,
    ty: usize,
}

struct Unary<'a> {
    call: &'a UnitCallDescriptor,
    formal: UnitCallArgumentDescriptor,
    value: ExpressionId,
}

impl Unary<'_> {
    fn prints(&self) -> bool {
        matches!(self.call.target(), UnitCallTarget::External(_))
            && self.call.prints_line()
            && self.formal.mode() == ParameterMode::Borrow
    }
}

impl Source<'_> {
    fn owner_constructor(
        &self,
        statement: StatementId,
    ) -> Result<(SourceSpan, UnitTypeId), String> {
        let Statement::LocalVariable { declaration } = self.statement(statement)? else {
            return Err("expected owner initialization before borrow val".into());
        };
        let Item::Variable {
            kind: VariableKind::Val,
            name: NameMarker::Present(name),
            initializer,
            ..
        } = self.item(*declaration)?
        else {
            return Err("owner must be an immutable named local".into());
        };
        let expr = UnitExpressionId::new(self.unit, *initializer);
        let ctor = self
            .typed
            .construction(expr)
            .ok_or("owner requires a resolved nominal constructor")?;
        let Expression::Call {
            callee, arguments, ..
        } = self.expression(*initializer)?.payload()
        else {
            return Err("expected direct constructor syntax".into());
        };
        if !matches!(self.expression(*callee)?.payload(), Expression::Name)
            || !matches!(ctor.target(), UnitConstructionTarget::Nominal(_))
        {
            return Err("requires a direct nominal construction".into());
        }
        for arg in arguments {
            let literal = match self.expression(arg.value)?.payload() {
                Expression::Literal(_) => true,
                Expression::String { parts } => {
                    parts.iter().all(|p| matches!(p, StringPart::Text(_)))
                }
                _ => false,
            };
            if !literal {
                return Err("constructor operands must be plain literals".into());
            }
        }
        let symbol = self.names.source_units()[self.unit.index()]
            .resolution()
            .symbols()
            .iter()
            .find(|s| s.span() == *name && s.kind() == SymbolKind::Variable)
            .ok_or("missing owner symbol")?;
        let ty = ctor.result_type();
        if self
            .typed
            .symbol_type(UnitSymbolId::new(self.unit, symbol.id()))
            != Some(ty)
            || type_class(self.typed, ty)? != TypeClass::PureMoveOnly
        {
            return Err("requires an exact MoveOnly owner without user destruction".into());
        }
        Ok((*name, ty))
    }

    fn statement_id(&self, statement: StatementId) -> Result<ExpressionId, String> {
        match self.statement(statement)? {
            Statement::Expression { expression } => Ok(*expression),
            _ => Err("expected a direct caller or sink expression statement".into()),
        }
    }

    /// 这里的每个读或消费都只有一个实参，且静态指向正常交付 Unit 的普通调用。
    fn unary(&self, expr: ExpressionId) -> Result<Unary<'_>, String> {
        let Expression::Call {
            callee, arguments, ..
        } = self.expression(expr)?.payload()
        else {
            return Err("expected a direct call".into());
        };
        let call = self
            .typed
            .call(UnitExpressionId::new(self.unit, expr))
            .ok_or("missing selected call")?;
        let ([arg], [formal]) = (arguments.as_slice(), call.arguments()) else {
            return Err("requires one call argument".into());
        };
        if !matches!(self.expression(*callee)?.payload(), Expression::Name)
            || call.receiver().is_some()
            || call.aborts()
            || formal.crosses_thread()
            || call.result_source() != CallableResultSource::Owned
            || self.typed.types().builtin(BuiltinType::Unit) != Some(call.return_type())
            || self
                .typed
                .expression_type(UnitExpressionId::new(self.unit, arg.value))
                != Some(formal.parameter_type())
        {
            return Err("requires an exact synchronous unary Unit call".into());
        }
        Ok(Unary {
            call,
            formal: *formal,
            value: arg.value,
        })
    }

    /// 消费者只允许空体或可信 println 直接读取其 Own 形参的一个字段。
    fn consume_parameter(&self, call: &Unary<'_>) -> Result<Span, String> {
        let UnitCallTarget::Declaration(target) = call.call.target() else {
            return Err("consumer must be a source function".into());
        };
        let signature = self
            .typed
            .signatures()
            .declaration(target)
            .and_then(|d| d.callable())
            .ok_or("missing consumer signature")?;
        let [parameter] = signature.parameters() else {
            return Err("requires one Own consumer parameter".into());
        };
        if !signature.type_parameters().is_empty()
            || call.formal.mode() != ParameterMode::Value
            || parameter.mode() != ParameterMode::Value
            || parameter.ty() != call.formal.parameter_type()
        {
            return Err("requires a concrete Own consumer".into());
        }
        let declaration = self
            .names
            .index()
            .declarations()
            .iter()
            .find(|d| d.id() == target)
            .ok_or("missing consumer body")?;
        match self.block_statements(declaration)? {
            [] => (),
            [statement] => {
                let print = self.unary(self.statement_id(*statement)?)?;
                let Expression::Member {
                    receiver,
                    safe: false,
                    ..
                } = self.expression(print.value)?.payload()
                else {
                    return Err("consumer may only print one direct field".into());
                };
                let projection = self
                    .typed
                    .aggregate_projection(UnitExpressionId::new(self.unit, print.value))
                    .ok_or("missing consumer field projection")?;
                if !print.prints()
                    || Some(self.symbol(*receiver)?) != parameter.symbol()
                    || projection.receiver()
                        != UnitAggregateProjectionReceiver::Expression(UnitExpressionId::new(
                            self.unit, *receiver,
                        ))
                    || projection.ty() != print.formal.parameter_type()
                {
                    return Err("consumer must print its own parameter field".into());
                }
            }
            _ => return Err("consumer body is outside known normal calls".into()),
        }
        Ok(bytes(parameter.span()))
    }

    fn caller_guard(&self, declaration: &UnitDeclaration) -> Result<Option<UnitSymbolId>, String> {
        let signature = self
            .typed
            .signatures()
            .declaration(declaration.id())
            .and_then(|d| d.callable())
            .ok_or("missing caller signature")?;
        if signature.borrow_return().is_some()
            || !signature.type_parameters().is_empty()
            || self.typed.types().builtin(BuiltinType::Unit) != Some(signature.return_type())
        {
            return Err("requires a concrete caller returning owned Unit".into());
        }
        Ok(match signature.parameters() {
            [] => None,
            [p] if p.mode() == ParameterMode::Borrow
                && Some(p.ty()) == self.typed.types().builtin(BuiltinType::Boolean) =>
            {
                Some(p.symbol().ok_or("missing Boolean guard symbol")?)
            }
            _ => return Err("caller requires zero parameters or one Boolean guard".into()),
        })
    }

    fn caller_owners(
        &self,
        statements: &[StatementId],
        origin: &mut return_origin::Input,
        types: &mut Vec<UnitTypeId>,
    ) -> Result<Vec<Owner>, String> {
        let mut owners = Vec::new();
        for &statement in statements {
            let (name, ty) = self.owner_constructor(statement)?;
            let slot = type_index(types, ty);
            if slot == origin.types.len() {
                origin.types.push(type_class(self.typed, ty)?)
            }
            owners.push(Owner { name, ty: slot });
        }
        Ok(owners)
    }

    fn caller_input(
        &self,
        wrapper: &Callee<'_>,
        binding: &Binding,
        statement: StatementId,
        owners: &[Owner],
    ) -> Result<(caller::Input, ArgumentOrder), String> {
        let actuals = self.resolved_binding_arguments(wrapper, binding)?;
        let [first, second] = actuals.by_parameter;
        let argument = |(symbol, span)| -> Result<Argument, String> {
            let name = self.symbol_span(symbol)?;
            let local = owners
                .iter()
                .position(|o| o.name == name)
                .ok_or("argument must be an initialized owner")?;
            Ok(Argument {
                local,
                span: bytes(span),
            })
        };
        let initializer = bytes(
            self.ast
                .statements()
                .get(statement)
                .map_err(message)?
                .span(),
        );
        let input = caller::Input {
            owners: owners.iter().map(|o| o.ty).collect(),
            parameters: vec![],
            initializer,
            call: bytes(self.expression(binding.initializer)?.span()),
            arguments: [argument(first)?, argument(second)?],
            events: vec![],
        };
        Ok((input, actuals.order))
    }

    fn caller_event(
        &self,
        statement: StatementId,
        view: Option<UnitSymbolId>,
        owners: &[Owner],
        parameters: &mut Vec<ValueParameter>,
    ) -> Result<Event, String> {
        let unary = self.unary(self.statement_id(statement)?)?;
        let symbol = self.symbol(unary.value)?;
        if self.typed.symbol_type(symbol) != Some(unary.formal.parameter_type()) {
            return Err("caller operand binding must have the selected parameter type".into());
        }
        let operand = bytes(self.expression(unary.value)?.span());
        let statement = bytes(
            self.ast
                .statements()
                .get(statement)
                .map_err(message)?
                .span(),
        );
        if unary.prints() {
            if Some(symbol) != view {
                return Err("read must use the selected borrow val".into());
            }
            return Ok(Event::Use { operand, statement });
        }
        let name = self.symbol_span(symbol)?;
        let local = owners
            .iter()
            .position(|o| o.name == name)
            .ok_or("consume requires an initialized caller owner")?;
        let span = self.consume_parameter(&unary)?;
        let parameter = parameters
            .iter()
            .position(|p| p.span == span)
            .unwrap_or_else(|| {
                parameters.push(ValueParameter {
                    ty: owners[local].ty,
                    mode: Mode::Own,
                    span,
                });
                parameters.len() - 1
            });
        Ok(Event::Consume {
            argument: Argument {
                local,
                span: operand,
            },
            parameter,
            statement,
        })
    }
}

struct CallerBody<'a> {
    owners: Vec<Owner>,
    view: UnitSymbolId,
    remaining: &'a [StatementId],
    scope: Span,
    guard: Option<UnitSymbolId>,
    order: ArgumentOrder,
    input: caller::Input,
}

impl CallerBody<'_> {
    fn push(&mut self, facts: &Source<'_>, statement: StatementId) -> Result<Event, String> {
        let event = facts.caller_event(
            statement,
            Some(self.view),
            &self.owners,
            &mut self.input.parameters,
        )?;
        self.input.events.push(event);
        Ok(event)
    }
}

fn with_caller<T>(
    source: &str,
    leaf: &str,
    wrapper: &str,
    caller: &str,
    binding: &str,
    project: impl FnOnce(&Source<'_>, &return_origin::Proof<'_>, CallerBody<'_>) -> Result<T, String>,
) -> Result<T, String> {
    with_origin(
        source,
        leaf,
        wrapper,
        |facts, wrapper, mut origin, mut types| {
            let declaration = function(facts.names, caller)?;
            let guard = facts.caller_guard(declaration)?;
            let (body, scope) = facts.function_block(declaration)?;
            let binding = facts.borrow_initializer(body, binding)?;
            let owners = facts.caller_owners(&body[..binding.index], &mut origin, &mut types)?;
            let proof =
                return_origin::check(&origin).map_err(|e| format!("callee origin: {e:?}"))?;
            let (input, order) =
                facts.caller_input(wrapper, &binding, body[binding.index], &owners)?;
            project(
                facts,
                &proof,
                CallerBody {
                    owners,
                    view: binding.symbol,
                    remaining: &body[binding.index + 1..],
                    scope,
                    guard,
                    order,
                    input,
                },
            )
        },
    )
}

/// 证明建立前只处理构造前缀，使 caller owner 和 callee 共用一份类型表。
pub(super) struct CallerPrefix<'a> {
    body: &'a [StatementId],
    owners: Vec<Owner>,
    binding: Binding,
}

impl Source<'_> {
    pub(super) fn caller_prefix(
        &self,
        declaration: &UnitDeclaration,
        binding: &str,
        types: &mut Vec<UnitTypeId>,
        classes: &mut Vec<TypeClass>,
    ) -> Result<CallerPrefix<'_>, String> {
        let signature = self
            .typed
            .signatures()
            .declaration(declaration.id())
            .and_then(|d| d.callable())
            .ok_or("missing caller signature")?;
        if !signature.parameters().is_empty()
            || !signature.type_parameters().is_empty()
            || self.typed.types().builtin(BuiltinType::Unit) != Some(signature.return_type())
        {
            return Err("requires a parameterless concrete Unit caller".into());
        }
        let body = self.block_statements(declaration)?;
        let binding = self.borrow_initializer(body, binding)?;
        let mut owners = Vec::new();
        for &statement in &body[..binding.index] {
            let (name, ty) = self.owner_constructor(statement)?;
            let slot = type_index(types, ty);
            if slot == classes.len() {
                classes.push(type_class(self.typed, ty)?)
            }
            owners.push(Owner { name, ty: slot });
        }
        Ok(CallerPrefix {
            body,
            owners,
            binding,
        })
    }
}

impl CallerPrefix<'_> {
    pub(super) fn caller_input(
        &self,
        facts: &Source<'_>,
        wrapper: &Callee<'_>,
    ) -> Result<(caller::Input, caller::ArgumentOrder), String> {
        let Self {
            body,
            owners,
            binding,
        } = self;
        let actuals = facts.binding_arguments(wrapper, binding)?;
        let [first, second] = actuals.by_parameter;
        let argument = |(symbol, span)| -> Result<Argument, String> {
            let name = facts.symbol_span(symbol)?;
            let local = owners
                .iter()
                .position(|o| o.name == name)
                .ok_or("argument must be an initialized owner")?;
            Ok(Argument {
                local,
                span: bytes(span),
            })
        };
        let initializer = bytes(
            facts
                .ast
                .statements()
                .get(body[binding.index])
                .map_err(message)?
                .span(),
        );
        let mut input = caller::Input {
            owners: owners.iter().map(|o| o.ty).collect(),
            parameters: vec![],
            initializer,
            call: bytes(facts.expression(binding.initializer)?.span()),
            arguments: [argument(first)?, argument(second)?],
            events: vec![],
        };
        let mut end = (0, initializer.end);
        for &statement in &body[binding.index + 1..] {
            let event =
                facts.caller_event(statement, Some(binding.symbol), owners, &mut input.parameters)?;
            input.events.push(event);
            if let Event::Use { statement, .. } = event {
                end = (input.events.len(), statement.end)
            }
        }
        input.events.insert(end.0, Event::End { at: end.1 });
        Ok((input, actuals.order))
    }
}

pub(crate) fn caller_outcome(
    source: &str,
    leaf: &str,
    wrapper: &str,
    caller: &str,
    binding: &str,
) -> Result<Outcome, String> {
    with_caller(
        source,
        leaf,
        wrapper,
        caller,
        binding,
        |facts, proof, mut body| {
            if body.guard.is_some() {
                return Err("requires a parameterless straight-line caller".into());
            }
            for &statement in body.remaining {
                body.push(facts, statement)?;
            }
            check_last_use(proof, body.input, body.order)
        },
    )
}

fn check_last_use(
    proof: &return_origin::Proof<'_>,
    mut input: caller::Input,
    order: ArgumentOrder,
) -> Result<Outcome, String> {
    let end = input
        .events
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, event)| match event {
            Event::Use { statement, .. } => Some((i + 1, statement.end)),
            _ => None,
        })
        .unwrap_or((0, input.initializer.end));
    input.events.insert(end.0, Event::End { at: end.1 });
    caller::check_with_order(proof, &input, order).map_err(|e| format!("caller: {e:?}"))
}
