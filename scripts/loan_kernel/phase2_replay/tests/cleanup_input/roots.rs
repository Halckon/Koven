//! 共享资源声明和槽表，投影根槽上的移交与重初始化。是否占用由内核判断。
mod factory;

use super::output::Outputs;
use super::{Block, Input, Mode, Op, Parameter, Source, Span, Step};
use crate::host::{bytes, message, type_class};
use koven_offline_kernel::cleanup::ResourceId;
use koven_offline_kernel::input::{Argument, BlockId, Local, TypeClass};
use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    parser::{AssignmentOperator, Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallTarget, UnitConstructionTarget,
        UnitTypeId, UnitTypeKind, UnitTypeRefId,
    },
};

#[derive(PartialEq)]
enum SlotKey {
    Named(UnitSymbolId),
    CallResult(ExpressionId),
}

pub(super) enum Initializer {
    Construct { literal: Span },
    Transfer(Argument),
}

impl Initializer {
    /// 仅构造创建实例。整值移交保留原构造点，诊断指向实际读取的名称。
    pub(super) fn emit(
        self,
        slot: usize,
        span: Span,
        block: BlockId,
        steps: &mut Vec<Step>,
        outputs: &mut Outputs,
    ) {
        let step = match self {
            Self::Construct { literal } => {
                outputs.constructors.insert(
                    ResourceId {
                        block,
                        init_index: steps.len(),
                    },
                    literal,
                );
                Step {
                    op: Op::Init(slot),
                    span,
                }
            }
            Self::Transfer(source) => Step {
                op: Op::Transfer {
                    from: source.local,
                    to: slot,
                },
                span: source.span,
            },
        };
        steps.push(step);
    }
}

#[derive(Default)]
pub(super) struct Slots {
    types: Vec<(UnitTypeId, TypeClass)>,
    locals: Vec<(SlotKey, Local)>,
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
    fn constructor(&self, expr: ExpressionId) -> Result<(UnitTypeId, Span), String> {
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
            let (ty, literal) = self.constructor(*initializer)?;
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
        let local = intern(
            &mut slots.locals,
            SlotKey::Named(symbol),
            Local {
                ty,
                mutable,
                scoped,
            },
        );
        Ok((local, initializer))
    }

    fn local(&self, expr: ExpressionId, slots: &Slots) -> Result<(usize, UnitTypeId), String> {
        let symbol = self.named_symbol(expr)?;
        let index = slots
            .locals
            .iter()
            .position(|(key, _)| *key == SlotKey::Named(symbol))
            .ok_or("operand must refer to a declared root slot")?;
        let ty = slots.types[slots.locals[index].1.ty].0;
        if self.typed.symbol_type(symbol) != Some(ty)
            || self.typed.expression_type(self.id(expr)) != Some(ty)
        {
            return Err("root operand type differs from the declared slot".into());
        }
        Ok((index, ty))
    }

    fn assignment_operand(
        &self,
        value: ExpressionId,
        slots: &Slots,
        ty: UnitTypeId,
    ) -> Result<Argument, String> {
        let (local, rhs_type) = self.local(value, slots)?;
        if rhs_type != ty
            || self.typed.expression_category(self.id(value)) != Some(ExpressionCategory::Place)
        {
            return Err("requires a source place of the target resource type".into());
        }
        Ok(Argument {
            local,
            span: bytes(self.expression(value)?.span()),
        })
    }

    fn replacement_target(
        &self,
        expr: ExpressionId,
        target: ExpressionId,
        value: ExpressionId,
        slots: &Slots,
    ) -> Result<(usize, UnitTypeId), String> {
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
            || self.typed.expression_type(self.id(value)) != Some(ty)
        {
            return Err("requires a direct same-type replacement on a root slot".into());
        }
        Ok((local, ty))
    }

    fn call_step(
        &self,
        expr: ExpressionId,
        slots: &mut Slots,
        block: BlockId,
        index: usize,
        outputs: &mut Outputs,
    ) -> Result<Option<Op>, String> {
        let (call, value) = self.unary_call(expr)?;
        match call.target() {
            UnitCallTarget::External(_) if self.is_string_print(call)? => {
                let literal = self.literal_text(value)?;
                outputs
                    .prints
                    .entry(block)
                    .or_default()
                    .push((index, literal));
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
                let callee = intern(
                    &mut slots.callees,
                    target,
                    Parameter {
                        ty: slots.locals[local].1.ty,
                        mode: Mode::Own,
                    },
                );
                if let std::collections::btree_map::Entry::Vacant(entry) =
                    outputs.sinks.entry(callee)
                {
                    entry.insert(self.sink(target, ty)?);
                }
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
        block: BlockId,
        steps: &mut Vec<Step>,
        outputs: &mut Outputs,
    ) -> Result<(), String> {
        let node = self.statement(id)?;
        let span = bytes(node.span());
        let (op, literal) = match node.payload() {
            Statement::LocalVariable { declaration } if root_scope => {
                let (slot, Initializer::Construct { literal }) =
                    self.declare(*declaration, false, slots)?
                else {
                    return Err("root cleanup requires a directly constructed local".into());
                };
                (Op::Init(slot), literal)
            }
            Statement::Expression { expression } => match self.expression(*expression)?.payload() {
                Expression::Assignment {
                    target,
                    operator: AssignmentOperator::Assign,
                    value,
                    ..
                } => {
                    let (local, ty) =
                        self.replacement_target(*expression, *target, *value, slots)?;
                    if matches!(self.expression(*value)?.payload(), Expression::Name) {
                        // 槽间移交沿用原构造点，不登记新的构造字面量。
                        steps.push(Step {
                            op: Op::ReplaceFrom {
                                source: self.assignment_operand(*value, slots, ty)?,
                                to: local,
                            },
                            span,
                        });
                        return Ok(());
                    }
                    let (constructed_ty, literal) =
                        if self.typed.construction(self.id(*value)).is_some() {
                            self.constructor(*value)?
                        } else {
                            match self.factory(*value, local, slots, block, steps, outputs)? {
                                factory::ResultValue::Fresh(ty, literal) => (ty, literal),
                                factory::ResultValue::Restored => return Ok(()),
                                factory::ResultValue::Returned(source) => {
                                    steps.push(Step {
                                        op: Op::ReplaceFrom { source, to: local },
                                        span,
                                    });
                                    steps.push(Step {
                                        op: Op::StorageDead(source.local),
                                        span: source.span,
                                    });
                                    return Ok(());
                                }
                            }
                        };
                    if constructed_ty != ty {
                        return Err("replacement must construct the exact target type".into());
                    }
                    (Op::ReplaceFresh(local), literal)
                }
                Expression::Call { .. } => {
                    if let Some(op) =
                        self.call_step(*expression, slots, block, steps.len(), outputs)?
                    {
                        steps.push(Step { op, span });
                    }
                    return Ok(());
                }
                _ => return Err("unsupported expression in a normal cleanup path".into()),
            },
            _ => {
                return Err(
                    "only root declarations and direct cleanup operations are supported".into(),
                );
            }
        };
        outputs.constructors.insert(
            ResourceId {
                block,
                init_index: steps.len(),
            },
            literal,
        );
        steps.push(Step { op, span });
        Ok(())
    }
}
