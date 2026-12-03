//! 共享资源声明和槽表，投影根槽上的移交与重初始化。是否占用由内核判断。
use super::{Block, Input, Mode, Op, Parameter, Source, Span, Step};
use crate::host::{bytes, message, type_class};
use koven_offline_kernel::input::{Argument, Local, TypeClass};
use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    parser::{AssignmentOperator, Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallTarget, UnitConstructionTarget,
        UnitTypeId, UnitTypeKind, UnitTypeRefId,
    },
};

pub(super) enum Initializer {
    Construct { literal: Span },
    Transfer(Argument),
}

impl Initializer {
    pub(super) fn into_step(self, slot: usize, span: Span) -> Step {
        match self {
            Self::Construct { .. } => Step {
                op: Op::Init(slot),
                span,
            },
            Self::Transfer(source) => Step {
                op: Op::Transfer {
                    from: source.local,
                    to: slot,
                },
                span: source.span,
            },
        }
    }
}

/// 移空的槽也要关闭存储寿命，是否析构由内核按路径判断。
pub(super) fn close_slots(active: &[usize], span: Span, steps: &mut Vec<Step>) {
    steps.extend(active.iter().rev().map(|&slot| Step {
        op: Op::StorageDead(slot),
        span,
    }));
}

#[derive(Default)]
pub(super) struct Slots {
    types: Vec<(UnitTypeId, TypeClass)>,
    locals: Vec<(UnitSymbolId, Local)>,
    callees: Vec<(DeclarationId, Parameter)>,
}

impl Slots {
    pub(super) fn into_input(self, source_len: usize, blocks: Vec<Block>) -> Input {
        Input {
            source_len,
            entry: 0,
            types: self.types.into_iter().map(|(_, class)| class).collect(),
            locals: self.locals.into_iter().map(|(_, local)| local).collect(),
            callees: self
                .callees
                .into_iter()
                .map(|(_, param)| vec![param])
                .collect(),
            blocks,
        }
    }
}

/// 写入顺序也是内核使用的稳定编号。
fn intern<K: PartialEq, V>(rows: &mut Vec<(K, V)>, key: K, value: V) -> usize {
    if let Some(index) = rows.iter().position(|(k, _)| *k == key) {
        return index;
    }
    rows.push((key, value));
    rows.len() - 1
}

impl Source<'_> {
    fn constructor(&self, expr: ExpressionId) -> Result<UnitTypeId, String> {
        self.constructor_with_literal(expr).map(|(ty, _)| ty)
    }

    fn constructor_with_literal(&self, expr: ExpressionId) -> Result<(UnitTypeId, Span), String> {
        let value = self.direct_operand(expr)?;
        let literal = self.literal_text(value)?;
        let ctor = self
            .typed
            .construction(self.id(expr))
            .ok_or("expected a resolved constructor")?;
        let UnitConstructionTarget::Nominal(owner) = ctor.target() else {
            return Err("expected direct nominal construction".into());
        };
        let [arg] = ctor.arguments() else {
            return Err("expected one constructor field argument".into());
        };
        let ty = ctor.result_type();
        let string = self.builtin(BuiltinType::String)?;
        if !matches!(self.typed.types().get(ty), Some(UnitTypeKind::Nominal { declaration, arguments })
            if *declaration == owner && arguments.is_empty())
            || self.typed.expression_type(self.id(expr)) != Some(ty)
            || arg.argument() != self.id(value)
            || arg.parameter_index() != 0
            || arg.evaluation_index() != 0
            || self.typed.expression_type(self.id(value)) != Some(string)
            || arg.parameter_type() != string
            || arg.category() != ExpressionCategory::Temporary
        {
            return Err("constructor type or literal field mapping differs from the source".into());
        }
        super::resource::check(self, owner)?;
        Ok((ty, literal))
    }

    pub(super) fn declare(
        &self,
        declaration: ItemId,
        scoped: bool,
        slots: &mut Slots,
    ) -> Result<(usize, Initializer), String> {
        let Item::Variable {
            kind,
            name: NameMarker::Present(name),
            initializer,
            type_ref,
            ..
        } = self
            .ast
            .items()
            .get(declaration)
            .map_err(message)?
            .payload()
        else {
            return Err("requires a named local variable".into());
        };
        let mutable = match kind {
            VariableKind::Var => true,
            VariableKind::Val => false,
            VariableKind::BorrowVal(_) => return Err("requires an owning local variable".into()),
        };
        let symbol = self.symbol_at(*name, SymbolKind::Variable)?;
        let init = self.expression(*initializer)?;
        let (ty, initializer) = if matches!(init.payload(), Expression::Name) {
            let (local, ty) = self.local(*initializer, slots)?;
            if self.typed.expression_category(self.id(*initializer))
                != Some(ExpressionCategory::Place)
            {
                return Err("requires a local resource place".into());
            }
            (
                ty,
                Initializer::Transfer(Argument {
                    local,
                    span: bytes(init.span()),
                }),
            )
        } else {
            let (ty, literal) = self.constructor_with_literal(*initializer)?;
            (ty, Initializer::Construct { literal })
        };
        let class = type_class(self.typed, ty)?;
        if class != TypeClass::LexicalResource
            || self.typed.symbol_type(symbol) != Some(ty)
            || type_ref.is_some_and(|r| {
                self.typed.type_ref_type(UnitTypeRefId::new(self.unit, r)) != Some(ty)
            })
        {
            return Err("requires a local of the exact lexical resource type".into());
        }
        let ty = intern(&mut slots.types, ty, class);
        let local = slots.locals.len();
        slots.locals.push((
            symbol,
            Local {
                ty,
                mutable,
                scoped,
            },
        ));
        Ok((local, initializer))
    }

    fn local(&self, expr: ExpressionId, slots: &Slots) -> Result<(usize, UnitTypeId), String> {
        let symbol = self.named_symbol(expr)?;
        let index = slots
            .locals
            .iter()
            .position(|(s, _)| *s == symbol)
            .ok_or("operand must refer to a declared root slot")?;
        let ty = slots.types[slots.locals[index].1.ty].0;
        if self.typed.symbol_type(symbol) != Some(ty)
            || self.typed.expression_type(self.id(expr)) != Some(ty)
        {
            return Err("root operand type differs from the declared slot".into());
        }
        Ok((index, ty))
    }

    fn assign(
        &self,
        expr: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        slots: &Slots,
    ) -> Result<Op, String> {
        let assignment = self
            .typed
            .assignment(self.id(expr))
            .ok_or("missing Phase 2 assignment")?;
        let (local, ty) = self.local(target, slots)?;
        if !slots.locals[local].1.mutable
            || assignment.target() != self.id(target)
            || assignment.value() != self.id(value)
            || assignment.operator() != AssignmentOperator::Assign
            || !assignment.falls_through()
            || assignment.target_type() != ty
        {
            return Err("requires a direct same-type replacement on a root slot".into());
        }
        if matches!(self.expression(value)?.payload(), Expression::Name) {
            let (source, rhs_type) = self.local(value, slots)?;
            if rhs_type != ty
                || self.typed.expression_category(self.id(value)) != Some(ExpressionCategory::Place)
            {
                return Err("requires a root place of the target resource type".into());
            }
            return Ok(Op::ReplaceFrom {
                source: Argument {
                    local: source,
                    span: bytes(self.expression(value)?.span()),
                },
                to: local,
            });
        }
        if self.constructor(value)? != ty {
            return Err("requires a constructor of the target resource type".into());
        }
        Ok(Op::ReplaceFresh(local))
    }

    fn call_step(&self, expr: ExpressionId, slots: &mut Slots) -> Result<Option<Op>, String> {
        let (call, value) = self.unary_call(expr)?;
        match call.target() {
            UnitCallTarget::External(_) => {
                self.literal_text(self.print_operand(expr)?)?;
                Ok(None)
            }
            UnitCallTarget::Declaration(target) => {
                let (local, ty) = self.local(value, slots)?;
                let arg = call.arguments()[0];
                if arg.mode() != ParameterMode::Value
                    || arg.parameter_type() != ty
                    || arg.category() != ExpressionCategory::Place
                {
                    return Err("requires a direct whole-root Own argument".into());
                }
                self.sink(target, ty)?;
                let callee = intern(
                    &mut slots.callees,
                    target,
                    Parameter {
                        ty: slots.locals[local].1.ty,
                        mode: Mode::Own,
                    },
                );
                Ok(Some(Op::CallUnit {
                    callee,
                    arguments: vec![Argument {
                        local,
                        span: bytes(self.expression(value)?.span()),
                    }],
                }))
            }
            _ => Err("expected a selected source sink or the standard println".into()),
        }
    }

    pub(super) fn project_statement(
        &self,
        id: StatementId,
        root_scope: bool,
        slots: &mut Slots,
        steps: &mut Vec<Step>,
    ) -> Result<(), String> {
        let node = self.statement(id)?;
        let op = match node.payload() {
            Statement::LocalVariable { declaration } if root_scope => {
                let (slot, Initializer::Construct { .. }) =
                    self.declare(*declaration, false, slots)?
                else {
                    return Err("root cleanup requires a directly constructed local".into());
                };
                Some(Op::Init(slot))
            }
            Statement::Expression { expression } => match self.expression(*expression)?.payload() {
                Expression::Assignment {
                    target,
                    operator: AssignmentOperator::Assign,
                    value,
                    ..
                } => Some(self.assign(*expression, *target, *value, slots)?),
                Expression::Call { .. } => self.call_step(*expression, slots)?,
                _ => return Err("unsupported expression in a normal cleanup path".into()),
            },
            _ => {
                return Err(
                    "only root declarations and direct cleanup operations are supported".into(),
                );
            }
        };
        if let Some(op) = op {
            steps.push(Step {
                op,
                span: bytes(node.span()),
            });
        }
        Ok(())
    }
}
