//! Integer intrinsics, prefix `+`/`-`, `IntRange`/`LongRange` value operations, `String.clone()`,
//! and trusted text primitives in the refined CFG (SPEC-0371).
use lang_frontend::{
    ast::ExpressionId,
    ownership_checking::{UnitConditionalOwnerEdge as Edge, UnitDropPoint},
    parser::{Expression, LiteralKind, PrefixOperator},
    source::Span,
    type_checking::{
        BuiltinType, CheckedIntegerOperator, FileOperation, IntegerOperationKind,
        IntegerRangeOperationKind, ParameterMode, StandardPrimitiveKind, StringOperationKind,
        UnitTypeKind,
    },
};

mod integer;

use super::{Builder, Lowered};
use crate::ssa::{
    lowering_support::{LoweringError, LoweringErrorKind, error},
    model::{CheckedArithmeticOperator, EntityType, FileCall, LoanKind, NetCall, ScalarConstant},
    refine::body::{RAbort, ROp, RTerm, Slot},
};

impl Builder<'_, '_> {
    pub(super) fn prefix(
        &mut self,
        operator: PrefixOperator,
        operand: ExpressionId,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        if operator == PrefixOperator::Not {
            let Some(operand) = self.required(operand)? else {
                return Ok(Lowered::Diverged);
            };
            return Ok(Lowered::Value(
                self.typed_value(ROp::BooleanNot { operand }, expression)?,
            ));
        }
        let ty = self.ssa_type(self.expression_type(expression)?, span)?;
        if operator == PrefixOperator::Minus {
            let (payload, operand_span) = self.node(operand)?;
            if let Expression::Literal(LiteralKind::Integer(kind)) = payload {
                let text = self
                    .inputs
                    .sources
                    .slice(operand_span)
                    .map_err(|_| error(LoweringErrorKind::MismatchedSource, span))?;
                let magnitude = lang_frontend::type_checking::integer_literal_magnitude(text, kind)
                    .ok_or_else(|| error(LoweringErrorKind::InvalidLiteral, span))?;
                let value = if magnitude == (1u128 << 127) {
                    i128::MIN
                } else {
                    i128::try_from(magnitude)
                        .ok()
                        .and_then(i128::checked_neg)
                        .ok_or_else(|| error(LoweringErrorKind::InvalidLiteral, span))?
                };
                return Ok(Lowered::Value(self.value(
                    ROp::Constant(ScalarConstant::Integer(value)),
                    EntityType::Value(ty),
                    span,
                )?));
            }
        }
        let Some(value) = self.required(operand)? else {
            return Ok(Lowered::Diverged);
        };
        match operator {
            // Unary plus produces a value even when a later operand rewrites its source.
            PrefixOperator::Plus => self
                .snapshot_binding_if_name(operand, value)
                .map(Lowered::Value),
            PrefixOperator::Minus => {
                if matches!(
                    self.types.ssa_types.get(ty.index()),
                    Some(
                        crate::ssa::model::SsaTypeKind::Float32
                            | crate::ssa::model::SsaTypeKind::Float64
                    )
                ) {
                    return Ok(Lowered::Value(self.typed_value(
                        ROp::FloatArithmetic {
                            operator: crate::ssa::model::FloatOperator::Negate,
                            left: value,
                            right: None,
                        },
                        expression,
                    )?));
                }
                let zero = self.value(
                    ROp::Constant(ScalarConstant::Integer(0)),
                    EntityType::Value(ty),
                    span,
                )?;
                let boolean = self
                    .inputs
                    .typed
                    .types()
                    .builtin(BuiltinType::Boolean)
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let boolean = self.ssa_type(boolean, span)?;
                let result = self.body.slot(EntityType::Value(ty));
                let failed = self.body.slot(EntityType::Value(boolean));
                self.push(
                    ROp::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Subtract,
                        left: zero,
                        right: value,
                    },
                    vec![result, failed],
                    span,
                )?;
                let abort = self.body.block();
                let success = self.body.block();
                self.terminate(
                    RTerm::Branch {
                        condition: failed,
                        when_true: abort,
                        when_false: success,
                    },
                    span,
                )?;
                self.block = Some(abort);
                self.terminate(
                    RTerm::Abort(RAbort::CheckedArithmetic {
                        operator: CheckedArithmeticOperator::Subtract,
                        divisor: value,
                    }),
                    span,
                )?;
                self.block = Some(success);
                Ok(Lowered::Value(result))
            }
            PrefixOperator::Not => unreachable!("handled above"),
        }
    }

    pub(super) fn integer_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .integer_operation(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let safe = descriptor.safe();
        let kind = descriptor.kind();
        let receiver_expr = descriptor.receiver().expression();
        let receiver_unit_ty = descriptor.receiver_type();
        let argument = descriptor.argument();
        let Some(operand) = self.required(receiver_expr)? else {
            return Ok(Lowered::Diverged);
        };
        let result_type = self.expression_type(expression)?;
        let ty = self.ssa_type(result_type, span)?;
        if safe {
            return self.safe_integer_operation(
                kind,
                operand,
                receiver_unit_ty,
                result_type,
                ty,
                span,
            );
        }

        match kind {
            IntegerOperationKind::Invert | IntegerOperationKind::CheckedConvert => {
                self.emit_unary_integer_op(kind, operand, ty, ty, span)
            }
            IntegerOperationKind::ConvertOrNull => {
                let Some(UnitTypeKind::Nullable(inner)) =
                    self.inputs.typed.types().get(result_type)
                else {
                    return Err(error(LoweringErrorKind::MissingFact, span));
                };
                let payload = self.ssa_type(*inner, span)?;
                self.nullable_checked_integer_operation(
                    ROp::CheckedIntegerConvert { operand },
                    payload,
                    ty,
                    span,
                )
            }
            IntegerOperationKind::CheckedArithmetic(operator) => {
                let argument =
                    argument.ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                let operand = self.snapshot_binding_if_name(receiver_expr, operand)?;
                let Some(right) = self.required(argument.expression())? else {
                    return Ok(Lowered::Diverged);
                };
                let payload = self.ssa_type(self.expression_type(receiver_expr)?, span)?;
                let operator = match operator {
                    CheckedIntegerOperator::Add => CheckedArithmeticOperator::Add,
                    CheckedIntegerOperator::Subtract => CheckedArithmeticOperator::Subtract,
                    CheckedIntegerOperator::Multiply => CheckedArithmeticOperator::Multiply,
                    CheckedIntegerOperator::Divide => CheckedArithmeticOperator::Divide,
                    CheckedIntegerOperator::Remainder => CheckedArithmeticOperator::Remainder,
                };
                self.nullable_checked_integer_operation(
                    ROp::CheckedArithmetic {
                        operator,
                        left: operand,
                        right,
                    },
                    payload,
                    ty,
                    span,
                )
            }
        }
    }

    pub(super) fn integer_range_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .integer_range_operation(id)
            .copied()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let Some((left, right)) = self.required_binary_operands(
            descriptor.left().expression(),
            descriptor.right().expression(),
        )?
        else {
            return Ok(Lowered::Diverged);
        };
        let (op, negate) = match descriptor.kind() {
            IntegerRangeOperationKind::Inclusive | IntegerRangeOperationKind::Exclusive => (
                ROp::IntegerRangeConstruct {
                    first: left,
                    bound: right,
                    inclusive: descriptor.kind() == IntegerRangeOperationKind::Inclusive,
                },
                false,
            ),
            IntegerRangeOperationKind::Contains | IntegerRangeOperationKind::NotContains => (
                ROp::IntegerRangeContains {
                    value: left,
                    range: right,
                },
                descriptor.kind() == IntegerRangeOperationKind::NotContains,
            ),
            IntegerRangeOperationKind::Equal | IntegerRangeOperationKind::NotEqual => (
                ROp::IntegerRangeEqual { left, right },
                descriptor.kind() == IntegerRangeOperationKind::NotEqual,
            ),
        };
        let mut result = self.typed_value(op, expression)?;
        if negate {
            result = self.typed_value(ROp::BooleanNot { operand: result }, expression)?;
        }
        Ok(Lowered::Value(result))
    }

    pub(super) fn string_operation(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let descriptor = self
            .inputs
            .typed
            .string_operation(id)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if descriptor.kind() != StringOperationKind::Clone
            || descriptor.receiver_mode() != ParameterMode::Borrow
            || descriptor.result_mode() != ParameterMode::Value
            || descriptor.receiver().source_unit() != self.inputs.source_unit
        {
            return Err(error(LoweringErrorKind::MissingFact, span));
        }
        let receiver = descriptor.receiver().expression();
        let receiver_ty = self.c(descriptor.receiver_type());
        if descriptor.is_safe() {
            let result_ty = self.c(descriptor.result_type());
            return self.clone_safe_string(expression, receiver, receiver_ty, result_ty, span);
        }
        self.clone_borrowed_string(expression, receiver, receiver_ty, span)
    }

    pub(super) fn clone_borrowed_string(
        &mut self,
        expression: ExpressionId,
        receiver: ExpressionId,
        receiver_ty: lang_frontend::type_checking::UnitTypeId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let id = self.unit(expression);
        let ty = self.ssa_type(receiver_ty, span)?;
        let mut ungrouped = receiver;
        while let (Expression::Group { expression: inner }, _) = self.node(ungrouped)? {
            ungrouped = inner;
        }
        let (source, created_loans, view_reads) =
            if let Some((loan, created)) = self.shared_borrowed_string_loan(receiver)? {
                (loan, created.into_iter().collect(), vec![receiver])
            } else if let Some(view) = self.narrowed_view(receiver)? {
                (view, Vec::new(), vec![receiver])
            } else if let Some((loan, created, read)) =
                self.borrowed_rc_payload_loan(receiver, receiver_ty, span)?
            {
                (loan, created, read)
            } else if let Some((loan, created, read)) =
                self.borrowed_container_element_loan(receiver, receiver_ty, span)?
            {
                (loan, created, read)
            } else if self.block.is_none() {
                return Ok(Lowered::Diverged);
            } else if self
                .inputs
                .typed
                .aggregate_projection(self.unit(ungrouped))
                .is_some()
            {
                let (loan, created, mut drops) = self
                    .borrowed_string_field_loan(receiver, receiver_ty, span)?
                    .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
                drops.push(receiver);
                (loan, created, drops)
            } else {
                let Some(owner) = self.required(receiver)? else {
                    return Ok(Lowered::Diverged);
                };
                let receiver_span = self.span(receiver);
                let place = self.value(
                    ROp::RootPlace { owner },
                    EntityType::Place(ty),
                    receiver_span,
                )?;
                let loan = self.value(
                    ROp::BorrowBegin {
                        place,
                        kind: LoanKind::Shared,
                    },
                    EntityType::Loan {
                        kind: LoanKind::Shared,
                        target: ty,
                    },
                    receiver_span,
                )?;
                (loan, vec![loan], Vec::new())
            };
        let result = self.value(ROp::StringClone { source }, EntityType::Value(ty), span)?;
        for loan in created_loans.into_iter().rev() {
            self.push(ROp::BorrowEnd { loan }, Vec::new(), span)?;
        }
        self.drops(UnitDropPoint::CallReturn(id))?;
        for read in view_reads {
            self.drops(UnitDropPoint::AfterExpression(self.unit(read)))?;
        }
        Ok(Lowered::Value(result))
    }

    pub(super) fn text_primitive_call(
        &mut self,
        expression: ExpressionId,
        kind: StandardPrimitiveKind,
        lowered: &[Slot],
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let op = match (kind, lowered) {
            (StandardPrimitiveKind::CopyBytes, [source]) => {
                ROp::StringCopyBytes { source: *source }
            }
            (StandardPrimitiveKind::CopySlice, [source, start, end]) => {
                let start = self.text_index_slot(*start, span)?;
                let end = self.text_index_slot(*end, span)?;
                ROp::StringCopySlice {
                    source: *source,
                    start,
                    end,
                }
            }
            (StandardPrimitiveKind::Utf8ErrorOffset, [source]) => {
                ROp::Utf8ErrorOffset { source: *source }
            }
            (StandardPrimitiveKind::ByteLength, [source]) => {
                ROp::StringByteLength { source: *source }
            }
            (StandardPrimitiveKind::StdoutWrite, [source]) => ROp::StdoutWrite { source: *source },
            (StandardPrimitiveKind::StderrWrite, [source]) => ROp::StderrWrite { source: *source },
            (StandardPrimitiveKind::StdoutWriteBytes, [source]) => ROp::StreamWriteBytes {
                source: *source,
                stderr: false,
            },
            (StandardPrimitiveKind::StderrWriteBytes, [source]) => ROp::StreamWriteBytes {
                source: *source,
                stderr: true,
            },
            (StandardPrimitiveKind::ByteAt, [source, index]) => {
                let index = self.text_index_slot(*index, span)?;
                ROp::StringByteAt {
                    source: *source,
                    index,
                }
            }
            // SPEC-0926：String 与字节数组保持 shared loan，标量实参读出为值。
            (StandardPrimitiveKind::File(operation), operands) => {
                ROp::File(self.file_call(operation, operands, span)?)
            }
            // SPEC-0927：标量实参读出为值；`netClose` 的句柄是按值交付的 owned slot。
            (StandardPrimitiveKind::NetTcpOpen, [high, low, family_port]) => {
                ROp::Net(NetCall::TcpOpen {
                    high: self.text_index_slot(*high, span)?,
                    low: self.text_index_slot(*low, span)?,
                    family_port: self.text_index_slot(*family_port, span)?,
                })
            }
            (StandardPrimitiveKind::NetAdopt, [descriptor]) => ROp::Net(NetCall::Adopt {
                descriptor: self.text_index_slot(*descriptor, span)?,
            }),
            (StandardPrimitiveKind::NetClose, [handle]) => {
                ROp::Net(NetCall::Close { handle: *handle })
            }
            // token 与地址数组都以 loan 交付，不读出为值。
            (StandardPrimitiveKind::NetLocalAddr, [handle, raw]) => ROp::Net(NetCall::LocalAddr {
                handle: *handle,
                raw: *raw,
            }),
            // NET1：connect 的标量实参读出为值；accept 的监听 token 以 loan 交付。
            (StandardPrimitiveKind::NetTcpConnect, [high, low, family_port]) => {
                ROp::Net(NetCall::TcpConnect {
                    high: self.text_index_slot(*high, span)?,
                    low: self.text_index_slot(*low, span)?,
                    family_port: self.text_index_slot(*family_port, span)?,
                })
            }
            (StandardPrimitiveKind::NetAccept, [handle]) => {
                ROp::Net(NetCall::Accept { handle: *handle })
            }
            // NET1：token 与字节数组都以 loan 交付；write 的偏移读出为值。
            (StandardPrimitiveKind::NetRead, [handle, raw]) => ROp::Net(NetCall::Read {
                handle: *handle,
                raw: *raw,
            }),
            (StandardPrimitiveKind::NetWrite, [handle, bytes, offset]) => {
                ROp::Net(NetCall::Write {
                    handle: *handle,
                    bytes: *bytes,
                    offset: self.text_index_slot(*offset, span)?,
                })
            }
            (StandardPrimitiveKind::NetShutdownWrite, [handle]) => {
                ROp::Net(NetCall::ShutdownWrite { handle: *handle })
            }
            (StandardPrimitiveKind::NetPeerAddr, [handle, raw]) => ROp::Net(NetCall::PeerAddr {
                handle: *handle,
                raw: *raw,
            }),
            // NET2：地址标量读出为值；token 与数组以 loan 交付（receive 的两个数组均为独占 loan）。
            (StandardPrimitiveKind::NetUdpOpen, [high, low, family_port]) => {
                ROp::Net(NetCall::UdpOpen {
                    high: self.text_index_slot(*high, span)?,
                    low: self.text_index_slot(*low, span)?,
                    family_port: self.text_index_slot(*family_port, span)?,
                })
            }
            (StandardPrimitiveKind::NetSendTo, [handle, bytes, high, low, family_port]) => {
                ROp::Net(NetCall::SendTo {
                    handle: *handle,
                    bytes: *bytes,
                    high: self.text_index_slot(*high, span)?,
                    low: self.text_index_slot(*low, span)?,
                    family_port: self.text_index_slot(*family_port, span)?,
                })
            }
            (StandardPrimitiveKind::NetReceiveFrom, [handle, buffer, raw]) => {
                ROp::Net(NetCall::ReceiveFrom {
                    handle: *handle,
                    buffer: *buffer,
                    raw: *raw,
                })
            }
            // NET3：区间端点与地址标量读出为值；token 与数组以 loan 交付（区间读的数组为独占 loan）。
            (StandardPrimitiveKind::NetWriteRange, [handle, bytes, start, end]) => {
                ROp::Net(NetCall::WriteRange {
                    handle: *handle,
                    bytes: *bytes,
                    start: self.text_index_slot(*start, span)?,
                    end: self.text_index_slot(*end, span)?,
                })
            }
            (StandardPrimitiveKind::NetReadRange, [handle, buffer, start, end]) => {
                ROp::Net(NetCall::ReadRange {
                    handle: *handle,
                    buffer: *buffer,
                    start: self.text_index_slot(*start, span)?,
                    end: self.text_index_slot(*end, span)?,
                })
            }
            (
                StandardPrimitiveKind::NetSendToRange,
                [handle, bytes, start, end, high, low, family_port],
            ) => ROp::Net(NetCall::SendToRange {
                handle: *handle,
                bytes: *bytes,
                start: self.text_index_slot(*start, span)?,
                end: self.text_index_slot(*end, span)?,
                high: self.text_index_slot(*high, span)?,
                low: self.text_index_slot(*low, span)?,
                family_port: self.text_index_slot(*family_port, span)?,
            }),
            (StandardPrimitiveKind::NetUdpConnect, [high, low, family_port]) => {
                ROp::Net(NetCall::UdpConnect {
                    high: self.text_index_slot(*high, span)?,
                    low: self.text_index_slot(*low, span)?,
                    family_port: self.text_index_slot(*family_port, span)?,
                })
            }
            (StandardPrimitiveKind::NetSend, [handle, bytes, start, end]) => {
                ROp::Net(NetCall::Send {
                    handle: *handle,
                    bytes: *bytes,
                    start: self.text_index_slot(*start, span)?,
                    end: self.text_index_slot(*end, span)?,
                })
            }
            // NET3：主机名与地址数组都以 loan 交付（String 共享、数组独占）。
            (StandardPrimitiveKind::NetResolve, [host, raw]) => ROp::Net(NetCall::Resolve {
                host: *host,
                raw: *raw,
            }),
            // SPEC-1045：loan 同 `NetResolve`，截止时间读出为 Long 值。
            (StandardPrimitiveKind::NetResolveTimed, [host, raw, deadline]) => {
                ROp::Net(NetCall::ResolveTimed {
                    host: *host,
                    raw: *raw,
                    deadline: self.text_index_slot(*deadline, span)?,
                })
            }
            // SPEC-1034：时长与截止时间读出为 Long 值；loan 同各自的无时限形态。
            (StandardPrimitiveKind::NetDeadline, [timeout]) => ROp::Net(NetCall::Deadline {
                timeout: self.text_index_slot(*timeout, span)?,
            }),
            (StandardPrimitiveKind::NetTcpConnectTimed, [high, low, family_port, deadline]) => {
                ROp::Net(NetCall::TcpConnectTimed {
                    high: self.text_index_slot(*high, span)?,
                    low: self.text_index_slot(*low, span)?,
                    family_port: self.text_index_slot(*family_port, span)?,
                    deadline: self.text_index_slot(*deadline, span)?,
                })
            }
            (StandardPrimitiveKind::NetAcceptTimed, [handle, deadline]) => {
                ROp::Net(NetCall::AcceptTimed {
                    handle: *handle,
                    deadline: self.text_index_slot(*deadline, span)?,
                })
            }
            (StandardPrimitiveKind::NetReadTimed, [handle, buffer, start, end, deadline]) => {
                ROp::Net(NetCall::ReadTimed {
                    handle: *handle,
                    buffer: *buffer,
                    start: self.text_index_slot(*start, span)?,
                    end: self.text_index_slot(*end, span)?,
                    deadline: self.text_index_slot(*deadline, span)?,
                })
            }
            (StandardPrimitiveKind::NetWriteTimed, [handle, bytes, start, end, deadline]) => {
                ROp::Net(NetCall::WriteTimed {
                    handle: *handle,
                    bytes: *bytes,
                    start: self.text_index_slot(*start, span)?,
                    end: self.text_index_slot(*end, span)?,
                    deadline: self.text_index_slot(*deadline, span)?,
                })
            }
            (StandardPrimitiveKind::NetReceiveFromTimed, [handle, buffer, raw, deadline]) => {
                ROp::Net(NetCall::ReceiveFromTimed {
                    handle: *handle,
                    buffer: *buffer,
                    raw: *raw,
                    deadline: self.text_index_slot(*deadline, span)?,
                })
            }
            // SPEC-1044：UDP 发送的带时限形态，loan 同 `NetSendToRange`／`NetSend`。
            (
                StandardPrimitiveKind::NetSendToTimed,
                [handle, bytes, start, end, high, low, family_port, deadline],
            ) => ROp::Net(NetCall::SendToTimed {
                handle: *handle,
                bytes: *bytes,
                start: self.text_index_slot(*start, span)?,
                end: self.text_index_slot(*end, span)?,
                high: self.text_index_slot(*high, span)?,
                low: self.text_index_slot(*low, span)?,
                family_port: self.text_index_slot(*family_port, span)?,
                deadline: self.text_index_slot(*deadline, span)?,
            }),
            (StandardPrimitiveKind::NetSendTimed, [handle, bytes, start, end, deadline]) => {
                ROp::Net(NetCall::SendTimed {
                    handle: *handle,
                    bytes: *bytes,
                    start: self.text_index_slot(*start, span)?,
                    end: self.text_index_slot(*end, span)?,
                    deadline: self.text_index_slot(*deadline, span)?,
                })
            }
            // SPEC-0879：浮点数学原语的借用实参读出为值，落到同位宽 FloatArithmetic。
            (StandardPrimitiveKind::Math { operation, .. }, operands) => {
                let operator = math_operator(operation);
                match operands {
                    [left] if !operation.is_binary() => ROp::FloatArithmetic {
                        operator,
                        left: self.text_index_slot(*left, span)?,
                        right: None,
                    },
                    [left, right] if operation.is_binary() => ROp::FloatArithmetic {
                        operator,
                        left: self.text_index_slot(*left, span)?,
                        right: Some(self.text_index_slot(*right, span)?),
                    },
                    _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
                }
            }
            _ => return Err(error(LoweringErrorKind::UnsupportedNode, span)),
        };
        Ok(Lowered::Value(self.typed_value(op, expression)?))
    }

    /// 按 `FileOperation` 的签名把实参 loan 排成 `FileCall`；形态不符即模型错误。
    fn file_call(
        &mut self,
        operation: FileOperation,
        operands: &[Slot],
        span: Span,
    ) -> Result<FileCall<Slot, Slot>, LoweringError> {
        Ok(match (operation, operands) {
            (FileOperation::Load, [path, limit]) => FileCall::Load {
                path: *path,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::LoadedSize, [handle]) => FileCall::LoadedSize {
                handle: self.text_index_slot(*handle, span)?,
            },
            (FileOperation::LoadedByte, [handle, index]) => FileCall::LoadedByte {
                handle: self.text_index_slot(*handle, span)?,
                index: self.text_index_slot(*index, span)?,
            },
            (FileOperation::Release, [handle]) => FileCall::Release {
                handle: self.text_index_slot(*handle, span)?,
            },
            (FileOperation::Write, [path, bytes]) => FileCall::Write {
                path: *path,
                bytes: *bytes,
            },
            (FileOperation::WriteAt, [path, offset, bytes]) => FileCall::WriteAt {
                path: *path,
                offset: self.text_index_slot(*offset, span)?,
                bytes: *bytes,
            },
            (FileOperation::Sync, [path]) => FileCall::Sync { path: *path },
            (FileOperation::DirectorySync, [path]) => FileCall::DirectorySync { path: *path },
            (FileOperation::ReadLine, [limit]) => FileCall::ReadLine {
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::DirectoryLoad, [path, limit]) => FileCall::DirectoryLoad {
                path: *path,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::ProcessExit, [status]) => FileCall::ProcessExit {
                status: self.text_index_slot(*status, span)?,
            },
            (FileOperation::TimeMonotonicNanos, [unused]) => FileCall::TimeMonotonicNanos {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::TimeWallNanos, [unused]) => FileCall::TimeWallNanos {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::TimeSleepNanos, [nanos]) => FileCall::TimeSleepNanos {
                nanos: self.text_index_slot(*nanos, span)?,
            },
            // SPEC-1593：append 与描述符读出为值；凭据以 shared loan 借给写入，`fileClose` 的凭据
            // 与 `netClose` 一样是按值交付的 owned slot。
            (FileOperation::SinkOpen, [path, append]) => FileCall::SinkOpen {
                path: *path,
                append: self.text_index_slot(*append, span)?,
            },
            (FileOperation::Adopt, [descriptor]) => FileCall::Adopt {
                descriptor: self.text_index_slot(*descriptor, span)?,
            },
            (FileOperation::SinkWrite, [handle, bytes]) => FileCall::SinkWrite {
                handle: *handle,
                bytes: *bytes,
            },
            (FileOperation::Close, [handle]) => FileCall::Close { handle: *handle },
            // SPEC-1594：凭据与名字以 shared loan 借用，上限与流编号读出为值。
            (FileOperation::SourceOpen, [path]) => FileCall::SourceOpen { path: *path },
            (FileOperation::ReadLink, [path]) => FileCall::ReadLink { path: *path },
            (FileOperation::SourceRead, [handle, limit]) => FileCall::SourceRead {
                handle: *handle,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::SourceReadAt, [handle, offset, limit]) => FileCall::SourceReadAt {
                handle: *handle,
                offset: self.text_index_slot(*offset, span)?,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::SinkSync, [handle]) => FileCall::SinkSync { handle: *handle },
            (FileOperation::StdinReadBytes, [limit]) => FileCall::StdinReadBytes {
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::StreamInfo, [stream]) => FileCall::StreamInfo {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamIsTerminal, [stream]) => FileCall::StreamIsTerminal {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamTerminalSize, [stream]) => FileCall::StreamTerminalSize {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamRawEnter, [stream]) => FileCall::StreamRawEnter {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::StreamRawRestore, [stream, saved]) => FileCall::StreamRawRestore {
                stream: self.text_index_slot(*stream, span)?,
                saved: self.text_index_slot(*saved, span)?,
            },
            (FileOperation::StreamWaitReadable, [stream]) => FileCall::StreamWaitReadable {
                stream: self.text_index_slot(*stream, span)?,
            },
            (FileOperation::EnvironmentRead, [name]) => FileCall::EnvironmentRead { name: *name },
            // SPEC-1600：占位实参读出为值。
            (FileOperation::ProcessInvocationName, [unused]) => FileCall::InvocationName {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::ProcessCurrentDirectory, [unused]) => FileCall::CurrentDirectory {
                unused: self.text_index_slot(*unused, span)?,
            },
            (FileOperation::ProcessStatus, [argc, packed]) => FileCall::ProcessStatus {
                argc: self.text_index_slot(*argc, span)?,
                packed: *packed,
            },
            (FileOperation::ProcessOutput, [argc, packed, limit]) => FileCall::ProcessOutput {
                argc: self.text_index_slot(*argc, span)?,
                packed: *packed,
                limit: self.text_index_slot(*limit, span)?,
            },
            (FileOperation::ProcessStatusWith, [packed]) => {
                FileCall::ProcessStatusWith { packed: *packed }
            }
            (FileOperation::ProcessOutputWith, [packed, limit]) => FileCall::ProcessOutputWith {
                packed: *packed,
                limit: self.text_index_slot(*limit, span)?,
            },
            // SPEC-1595：路径与凭据以 shared loan 借用，follow／all 标志读出为值。
            (FileOperation::Metadata, [path, follow]) => FileCall::Metadata {
                path: *path,
                follow: self.text_index_slot(*follow, span)?,
            },
            (FileOperation::HandleMetadata, [handle]) => {
                FileCall::HandleMetadata { handle: *handle }
            }
            (FileOperation::DirectoryCreate, [path, all]) => FileCall::DirectoryCreate {
                path: *path,
                all: self.text_index_slot(*all, span)?,
            },
            (FileOperation::Remove, [path]) => FileCall::Remove { path: *path },
            (FileOperation::Rename, [from, to, replace]) => FileCall::Rename {
                from: *from,
                to: *to,
                replace: self.text_index_slot(*replace, span)?,
            },
            (FileOperation::Create, [path]) => FileCall::Create { path: *path },
            (FileOperation::CreateSymbolicLink, [target, link_path]) => {
                FileCall::CreateSymbolicLink {
                    target: *target,
                    link_path: *link_path,
                }
            }
            // STD-MAP：只读 FileMapping 原语。
            (FileOperation::MappingOpen, [path]) => FileCall::MappingOpen { path: *path },
            (FileOperation::MappingSize, [slot]) => FileCall::MappingSize {
                slot: self.text_index_slot(*slot, span)?,
            },
            (FileOperation::MappingReadSlice, [slot, offset, count]) => {
                FileCall::MappingReadSlice {
                    slot: self.text_index_slot(*slot, span)?,
                    offset: self.text_index_slot(*offset, span)?,
                    count: self.text_index_slot(*count, span)?,
                }
            }
            (FileOperation::MappingClose, [slot]) => FileCall::MappingClose {
                slot: self.text_index_slot(*slot, span)?,
            },
            _ => return Err(error(LoweringErrorKind::InvalidModel, span)),
        })
    }

    fn text_index_slot(&mut self, loan: Slot, span: Span) -> Result<Slot, LoweringError> {
        let EntityType::Loan { target, .. } = self.body.slots[loan.0] else {
            return Err(error(LoweringErrorKind::InvalidModel, span));
        };
        self.value(ROp::ReadLoan { loan }, EntityType::Value(target), span)
    }

    pub(super) fn numeric_for(
        &mut self,
        statement: lang_frontend::ast::StatementId,
        source: ExpressionId,
        loop_body: lang_frontend::ast::StatementId,
        span: Span,
    ) -> Result<Lowered, LoweringError> {
        let statement_id =
            lang_frontend::type_checking::UnitStatementId::new(self.inputs.source_unit, statement);
        let plan = self
            .inputs
            .owned
            .iteration(statement_id)
            .cloned()
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let descriptor = plan.descriptor();
        let endpoint = self.ssa_type(self.c(descriptor.element_type()), span)?;
        let boolean = self
            .inputs
            .typed
            .types()
            .builtin(BuiltinType::Boolean)
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        let boolean = self.ssa_type(boolean, span)?;
        let Some(range) = self.required(source)? else {
            return Ok(Lowered::Diverged);
        };
        self.end_reassigned_loop_views(span)?;
        let first = self.value(
            ROp::AggregateProject {
                aggregate: range,
                field: 0,
            },
            EntityType::Value(endpoint),
            span,
        )?;
        let last = self.value(
            ROp::AggregateProject {
                aggregate: range,
                field: 1,
            },
            EntityType::Value(endpoint),
            span,
        )?;
        let empty = self.value(
            ROp::AggregateProject {
                aggregate: range,
                field: 2,
            },
            EntityType::Value(boolean),
            span,
        )?;
        let current = self.value(
            ROp::Alias { source: first },
            EntityType::Value(endpoint),
            span,
        )?;
        let header = self.body.block();
        let continuation = self.body.block();
        let increment = self.body.block();
        let exhausted = self.body.block();
        let exit = self.body.block();
        self.conditional_owner_edge(Edge::LoopEntry(statement_id), span)?;
        self.terminate(
            RTerm::Branch {
                condition: empty,
                when_true: exhausted,
                when_false: header,
            },
            span,
        )?;
        let mark = self.enter(header);
        if let lang_frontend::type_checking::UnitSequentialIterationBinding::Name(symbol) =
            descriptor.binding()
        {
            let item = self.value(
                ROp::Alias { source: current },
                EntityType::Value(endpoint),
                span,
            )?;
            self.bindings.insert(*symbol, item);
        }
        self.loops.push(super::LoopFrame {
            statement: statement_id,
            continue_target: continuation,
            exit,
            loans: self.pending_call_loans.len(),
            index_loans: self.index_receiver_loans.len(),
            broken: false,
            seq_for: None,
            map_for: None,
        });
        let exit_temporaries = self.temporaries.clone();
        let outer_views = self.active_views[..mark].to_vec();
        let reached = self.statement(loop_body)? != Lowered::Diverged;
        self.loops.pop();
        self.leave(mark, span)?;
        self.active_views = outer_views;
        if reached {
            self.conditional_owner_edge(Edge::LoopBackedge(statement_id), span)?;
            self.goto(continuation, span)?;
        }
        let mark = self.enter(continuation);
        self.leave_unclaimed(mark, span)?;
        let terminal = self.value(
            ROp::Compare {
                operator: crate::ssa::model::ComparisonOperator::Equal,
                left: current,
                right: last,
            },
            EntityType::Value(boolean),
            span,
        )?;
        self.terminate(
            RTerm::Branch {
                condition: terminal,
                when_true: exhausted,
                when_false: increment,
            },
            span,
        )?;
        let mark = self.enter(increment);
        self.leave_unclaimed(mark, span)?;
        let one = self.value(
            ROp::Constant(ScalarConstant::Integer(1)),
            EntityType::Value(endpoint),
            span,
        )?;
        let next = self.value(
            ROp::Binary {
                operator: crate::ssa::model::BinaryOperator::Add,
                left: current,
                right: one,
            },
            EntityType::Value(endpoint),
            span,
        )?;
        self.push(ROp::Alias { source: next }, vec![current], span)?;
        self.goto(header, span)?;

        self.temporaries = exit_temporaries;
        let facts = self.collect_drops(UnitDropPoint::LoopExit(statement_id));
        let mark = self.enter(exhausted);
        self.leave_unclaimed(mark, span)?;
        self.emit_drops(&facts)?;
        self.conditional_owner_edge(Edge::LoopExit(statement_id), span)?;
        self.goto(exit, span)?;
        self.finish_drops(&facts);
        let mark = self.enter(exit);
        self.leave_unclaimed(mark, span)?;
        Ok(Lowered::Unit)
    }

    pub(super) fn constant_materialization(
        &mut self,
        expression: ExpressionId,
        span: Span,
    ) -> Result<Option<Lowered>, LoweringError> {
        let id = self.unit(expression);
        let Some(facts) = self.inputs.typed.constants() else {
            return Ok(None);
        };
        let Ok(index) = facts
            .uses()
            .binary_search_by_key(&id, |use_| use_.expression())
        else {
            return Ok(None);
        };
        let descriptor = &facts.uses()[index];
        let plan = self
            .inputs
            .constant_owned
            .and_then(|owned| owned.materialization_at(id))
            .ok_or_else(|| error(LoweringErrorKind::MissingFact, span))?;
        if plan.descriptor() != descriptor {
            return Err(error(LoweringErrorKind::MismatchedAnalysis, span));
        }
        let ty = self.ssa_type(self.expression_type(expression)?, span)?;
        let op = match (plan.kind(), descriptor.value()) {
            (
                lang_frontend::ownership_checking::ConstantMaterializationKind::InlineCopy,
                lang_frontend::type_checking::ConstValue::Boolean(value),
            ) => ROp::Constant(ScalarConstant::Boolean(*value)),
            (
                lang_frontend::ownership_checking::ConstantMaterializationKind::InlineCopy,
                lang_frontend::type_checking::ConstValue::Integer { value, .. },
            ) => ROp::Constant(ScalarConstant::Integer(*value)),
            (
                lang_frontend::ownership_checking::ConstantMaterializationKind::InlineCopy,
                lang_frontend::type_checking::ConstValue::Char(value),
            ) => ROp::Constant(ScalarConstant::Char(u32::from(*value))),
            (
                lang_frontend::ownership_checking::ConstantMaterializationKind::InlineCopy,
                lang_frontend::type_checking::ConstValue::Float(bits),
            ) => ROp::Constant(ScalarConstant::Float32(*bits)),
            (
                lang_frontend::ownership_checking::ConstantMaterializationKind::InlineCopy,
                lang_frontend::type_checking::ConstValue::Double(bits),
            ) => ROp::Constant(ScalarConstant::Float64(*bits)),
            (
                lang_frontend::ownership_checking::ConstantMaterializationKind::StringTemporary,
                lang_frontend::type_checking::ConstValue::String(bytes),
            ) => ROp::StringLiteral {
                string: ty,
                bytes: bytes.to_vec(),
            },
            _ => return Err(error(LoweringErrorKind::MismatchedAnalysis, span)),
        };
        self.value(op, EntityType::Value(ty), span)
            .map(Lowered::Value)
            .map(Some)
    }
}

pub(in crate::ssa::refine::build) mod replacement;
mod safe_clone;

/// 前端数学运算到 SSA 浮点运算符的一一对应。
fn math_operator(
    operation: lang_frontend::type_checking::MathOperation,
) -> crate::ssa::model::FloatOperator {
    use crate::ssa::model::FloatOperator;
    use lang_frontend::type_checking::MathOperation as M;
    match operation {
        M::Abs => FloatOperator::Abs,
        M::Sqrt => FloatOperator::Sqrt,
        M::Floor => FloatOperator::Floor,
        M::Ceil => FloatOperator::Ceil,
        M::RoundHalfEven => FloatOperator::RoundHalfEven,
        M::Minimum => FloatOperator::Minimum,
        M::Maximum => FloatOperator::Maximum,
        M::Pow => FloatOperator::Pow,
    }
}
