//! 共享资源声明和槽表，投影根槽上的移交与重初始化。是否占用由内核判断。
mod factory;

use super::output::Outputs;
use super::{Block, Input, Mode, Op, Parameter, Source, Span, Step};
use crate::host::{bytes, message, type_class};
use lang_frontend::{
    ast::{ExpressionId, ItemId, StatementId},
    name_resolution::{DeclarationId, SymbolKind, UnitSymbolId},
    parser::{AssignmentOperator, Expression, Item, NameMarker, Statement, VariableKind},
    type_checking::{
        BuiltinType, ExpressionCategory, ParameterMode, UnitCallDescriptor, UnitCallTarget,
        UnitTypeId, UnitTypeRefId,
    },
};
use lang_frontend_kernel::cleanup::ResourceId;
use lang_frontend_kernel::input::{Argument, BlockId, Local, Root, TypeClass};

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

    /// 仅构造创建实例。整值移交保留原构造点，诊断指向实际读取的名称。
    pub(super) fn emit(
        self,
        slot: usize,
        span: Span,
        block: BlockId,
        steps: &mut Vec<Step>,
        outputs: &mut Outputs,
    ) {
        if let Self::Construct { literal } = self {
            outputs.constructors.insert(
                ResourceId {
                    block,
                    init_index: steps.len(),
                },
                literal,
            );
        }
        steps.push(self.into_step(slot, span));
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
    locals: Vec<(SlotKey, Local)>,
    callees: Vec<(DeclarationId, Parameter)>,
}

impl Slots {
    /// 按 callee 槽号排列的原声明，供宿主核对投影后的调用目标。
    pub(super) fn declarations(&self) -> Vec<DeclarationId> {
        self.callees
            .iter()
            .map(|(declaration, _)| *declaration)
            .collect()
    }

    pub(super) fn type_slot(&self, ty: UnitTypeId) -> Option<usize> {
        self.types.iter().position(|(id, _)| *id == ty)
    }

    /// 只查具名绑定；调用结果槽没有源码名称，不参与实参定位。
    pub(super) fn local_slot(&self, symbol: UnitSymbolId) -> Option<usize> {
        self.locals
            .iter()
            .position(|(id, _)| matches!(id, SlotKey::Named(named) if *named == symbol))
    }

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
        self.resource_constructor(expr, |value| self.literal_text(value))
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
            VariableKind::BorrowVal(_) | VariableKind::BorrowVar(_) => {
                return Err("requires an owning local variable".into());
            }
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
                    field: None,
                    element: None,
                    receiver: false,
                    name: None,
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
                root: Root::Owned,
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
            field: None,
            element: None,
            receiver: false,
            name: None,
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
        if self.is_string_print(call)? {
            let literal = self.literal_text(value)?;
            outputs
                .prints
                .entry(block)
                .or_default()
                .push((index, literal));
            return Ok(None);
        }
        self.handoff(call, value, slots, outputs).map(Some)
    }

    /// CallUnit 只记录已核实的一元实参交付。短路的 Boolean 结果不产生槽或 Unit 输出。
    pub(super) fn handoff(
        &self,
        call: &UnitCallDescriptor,
        value: ExpressionId,
        slots: &mut Slots,
        outputs: &mut Outputs,
    ) -> Result<Op, String> {
        let UnitCallTarget::Declaration(target) = call.target() else {
            return Err("expected a selected source sink or the standard println".into());
        };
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
        if call.return_type() == self.builtin(BuiltinType::Unit)?
            && let std::collections::btree_map::Entry::Vacant(entry) = outputs.sinks.entry(callee)
        {
            entry.insert(self.sink(target, ty)?);
        }
        Ok(Op::CallUnit {
            reserved_receiver: false,
            callee,
            arguments: vec![Argument {
                local,
                span: bytes(self.expression(value)?.span()),
                field: None,
                element: None,
                receiver: false,
                name: None,
            }],
        })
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
