use super::ParameterMode;
use super::borrow_result_kernel::{
    ParameterBorrowDecision, receiver_allows_borrow_return, run_parameter_borrow_return,
};
use super::text_primitive::{PrimitiveOperandType, StandardPrimitiveKind};

#[test]
fn borrow_return_receiver_and_first_match_parameter_selection() {
    assert!(!receiver_allows_borrow_return(None));
    assert!(!receiver_allows_borrow_return(Some(ParameterMode::Value)));
    assert!(receiver_allows_borrow_return(Some(ParameterMode::Borrow)));
    assert!(receiver_allows_borrow_return(Some(ParameterMode::Inout)));

    assert_eq!(
        run_parameter_borrow_return(&[false, false], &[false, true]),
        ParameterBorrowDecision::NotFound
    );
    assert_eq!(
        run_parameter_borrow_return(&[false, true, true], &[true, false, true]),
        ParameterBorrowDecision::Selected(1)
    );
    assert_eq!(
        run_parameter_borrow_return(&[false, true, true], &[false, true, false]),
        ParameterBorrowDecision::OwnedParameter
    );
}

#[test]
fn text_primitive_signatures_never_return_raw_bytes() {
    for kind in [
        StandardPrimitiveKind::ByteLength,
        StandardPrimitiveKind::ByteAt,
        StandardPrimitiveKind::Utf8ErrorOffset,
        StandardPrimitiveKind::CopyBytes,
        StandardPrimitiveKind::CopySlice,
        StandardPrimitiveKind::StdoutWrite,
        StandardPrimitiveKind::StderrWrite,
        StandardPrimitiveKind::StdoutWriteBytes,
        StandardPrimitiveKind::StderrWriteBytes,
    ]
    .into_iter()
    .chain(super::FileOperation::ALL.map(StandardPrimitiveKind::File))
    {
        let (params, result) = kind.signature();
        assert!(!params.is_empty() && params.len() <= 3);
        assert!(!matches!(result, PrimitiveOperandType::Bytes));
    }
}

/// SPEC-0879：每个数学原语的参数与结果同为其位宽的浮点类型，min/max 为二元。
#[test]
fn math_primitive_signatures_keep_their_float_width() {
    use super::{BuiltinType, MathOperation};
    for double in [true, false] {
        let width = if double {
            BuiltinType::Double
        } else {
            BuiltinType::Float
        };
        for operation in MathOperation::ALL {
            let (params, result) = StandardPrimitiveKind::Math { operation, double }.signature();
            assert_eq!(params.len(), if operation.is_binary() { 2 } else { 1 });
            assert!(params.iter().all(
                |param| matches!(param, PrimitiveOperandType::Builtin(builtin) if *builtin == width)
            ));
            assert!(matches!(result, PrimitiveOperandType::Builtin(builtin) if builtin == width));
        }
    }
}

/// SPEC-0926：文件原语只交换标量句柄与借用的 String/字节数组；`fileWrite` 与 `fileWriteAt` 读取字节数组，
/// 只有 `fileLoadedByte` 产出 UByte，`fileLoad`、`stdinReadLine` 与 `directoryLoad` 产出 Long 句柄，
/// 其余结果都是 Int。
#[test]
fn file_primitive_signatures_exchange_only_scalars_and_borrowed_inputs() {
    use super::{BuiltinType, FileOperation};
    use PrimitiveOperandType::{Builtin as B, Bytes};
    for operation in FileOperation::ALL {
        let (params, result) = StandardPrimitiveKind::File(operation).signature();
        let reads_bytes = params.iter().any(|param| matches!(param, Bytes));
        assert_eq!(
            reads_bytes,
            matches!(
                operation,
                FileOperation::Write
                    | FileOperation::WriteAt
                    | FileOperation::SinkWrite
                    | FileOperation::ProcessStatus
                    | FileOperation::ProcessOutput
                    | FileOperation::ProcessStatusWith
                    | FileOperation::ProcessOutputWith
            )
        );
        // SPEC-1593：只有 `fileAdopt` 产出 `FileHandle`，只有 `fileClose` 消费它。
        assert_eq!(
            StandardPrimitiveKind::File(operation).consumes_operands(),
            operation == FileOperation::Close
        );
        if operation == FileOperation::Adopt {
            assert!(matches!(result, PrimitiveOperandType::FileHandle));
            continue;
        }
        let expected = match operation {
            FileOperation::LoadedByte => BuiltinType::UByte,
            FileOperation::Load
            | FileOperation::ReadLine
            | FileOperation::DirectoryLoad
            | FileOperation::SinkOpen
            | FileOperation::TimeMonotonicNanos
            | FileOperation::TimeWallNanos
            // SPEC-1594：读流打开与四个打包句柄原语同样产出 Long。
            | FileOperation::SourceOpen
            | FileOperation::Create
            | FileOperation::ReadLink
            | FileOperation::SourceRead
            | FileOperation::SourceReadAt
            | FileOperation::StdinReadBytes
            | FileOperation::StreamInfo
            | FileOperation::StreamTerminalSize
            | FileOperation::StreamRawEnter
            | FileOperation::EnvironmentRead
            // SPEC-1595：两个元数据原语同样产出打包句柄。
            | FileOperation::Metadata
            | FileOperation::HandleMetadata
            // SPEC-1600：进程信息同样产出打包句柄。
            | FileOperation::ProcessInvocationName
            | FileOperation::ProcessCurrentDirectory
            | FileOperation::ProcessOutput
            | FileOperation::ProcessOutputWith
            // STD-MAP：打开、长度与切片读取产出 Long（控制块/字节数/打包句柄）。
            | FileOperation::MappingOpen
            | FileOperation::MappingSize
            | FileOperation::MappingReadSlice => BuiltinType::Long,
            _ => BuiltinType::Int,
        };
        assert!(matches!(result, B(builtin) if builtin == expected));
    }
}

/// SPEC-0927/NET1：socket 原语只交换标量、`NetHandle` token 与 `netLocalAddr` 的地址数组；只有
/// `netAdopt` 产出 token，只有 `netClose` 消费 token；`netLocalAddr` 共享借用 token、独占借用
/// 地址数组，只返回状态码；`netAccept` 共享借用监听 token，只返回描述符或状态码。
#[test]
fn net_primitive_signatures_exchange_only_scalars_and_tokens() {
    use super::BuiltinType::{Int, Long, String};
    use PrimitiveOperandType::{Builtin as B, Bytes, NetHandle};
    for kind in [
        StandardPrimitiveKind::NetTcpOpen,
        StandardPrimitiveKind::NetAdopt,
        StandardPrimitiveKind::NetLocalAddr,
        StandardPrimitiveKind::NetClose,
        StandardPrimitiveKind::NetTcpConnect,
        StandardPrimitiveKind::NetAccept,
        StandardPrimitiveKind::NetRead,
        StandardPrimitiveKind::NetWrite,
        StandardPrimitiveKind::NetShutdownWrite,
        StandardPrimitiveKind::NetPeerAddr,
        StandardPrimitiveKind::NetUdpOpen,
        StandardPrimitiveKind::NetSendTo,
        StandardPrimitiveKind::NetReceiveFrom,
        StandardPrimitiveKind::NetWriteRange,
        StandardPrimitiveKind::NetReadRange,
        StandardPrimitiveKind::NetSendToRange,
        StandardPrimitiveKind::NetUdpConnect,
        StandardPrimitiveKind::NetSend,
        StandardPrimitiveKind::NetResolve,
        StandardPrimitiveKind::NetDeadline,
        StandardPrimitiveKind::NetTcpConnectTimed,
        StandardPrimitiveKind::NetAcceptTimed,
        StandardPrimitiveKind::NetReadTimed,
        StandardPrimitiveKind::NetWriteTimed,
        StandardPrimitiveKind::NetReceiveFromTimed,
        StandardPrimitiveKind::NetSendToTimed,
        StandardPrimitiveKind::NetSendTimed,
        StandardPrimitiveKind::NetResolveTimed,
    ] {
        let (params, result) = kind.signature();
        // SPEC-1044 的 `netSendToTimed` 取 token、数组、两个区间端点、三个地址标量与截止时间。
        assert!(!params.is_empty() && params.len() <= 8);
        let local_addr = matches!(
            kind,
            StandardPrimitiveKind::NetLocalAddr | StandardPrimitiveKind::NetPeerAddr
        );
        let read = matches!(
            kind,
            StandardPrimitiveKind::NetRead
                | StandardPrimitiveKind::NetReadRange
                | StandardPrimitiveKind::NetReadTimed
        );
        let receive = matches!(
            kind,
            StandardPrimitiveKind::NetReceiveFrom | StandardPrimitiveKind::NetReceiveFromTimed
        );
        // NET3 的 `netResolve` 与 SPEC-1045 的 `netResolveTimed` 是仅有的借用 String 的网络原语
        // （主机名），不取 token。
        let resolve = matches!(
            kind,
            StandardPrimitiveKind::NetResolve | StandardPrimitiveKind::NetResolveTimed
        );
        assert_eq!(
            params.iter().any(|param| matches!(param, B(String))),
            resolve
        );
        let send = matches!(
            kind,
            StandardPrimitiveKind::NetWrite
                | StandardPrimitiveKind::NetSendTo
                | StandardPrimitiveKind::NetWriteRange
                | StandardPrimitiveKind::NetSendToRange
                | StandardPrimitiveKind::NetSend
                | StandardPrimitiveKind::NetWriteTimed
                | StandardPrimitiveKind::NetSendToTimed
                | StandardPrimitiveKind::NetSendTimed
        );
        assert_eq!(
            params.iter().any(|param| matches!(param, Bytes)),
            local_addr || read || receive || send || resolve
        );
        assert_eq!(
            kind.exclusive_operand(1),
            local_addr || read || receive || resolve
        );
        // 只有 NET2 的接收原语（及其 SPEC-1034 带时限形态）有第二个独占数组。
        assert_eq!(kind.exclusive_operand(2), receive);
        assert!(!kind.exclusive_operand(0));
        assert!(!(3..8).any(|index| kind.exclusive_operand(index)));
        let takes_token = params.iter().any(|param| matches!(param, NetHandle));
        assert_eq!(
            takes_token,
            matches!(
                kind,
                StandardPrimitiveKind::NetClose
                    | StandardPrimitiveKind::NetLocalAddr
                    | StandardPrimitiveKind::NetAccept
                    | StandardPrimitiveKind::NetRead
                    | StandardPrimitiveKind::NetWrite
                    | StandardPrimitiveKind::NetShutdownWrite
                    | StandardPrimitiveKind::NetPeerAddr
                    | StandardPrimitiveKind::NetSendTo
                    | StandardPrimitiveKind::NetReceiveFrom
                    | StandardPrimitiveKind::NetWriteRange
                    | StandardPrimitiveKind::NetReadRange
                    | StandardPrimitiveKind::NetSendToRange
                    | StandardPrimitiveKind::NetSend
                    | StandardPrimitiveKind::NetAcceptTimed
                    | StandardPrimitiveKind::NetReadTimed
                    | StandardPrimitiveKind::NetWriteTimed
                    | StandardPrimitiveKind::NetReceiveFromTimed
                    | StandardPrimitiveKind::NetSendToTimed
                    | StandardPrimitiveKind::NetSendTimed
            )
        );
        assert_eq!(
            matches!(result, NetHandle),
            kind == StandardPrimitiveKind::NetAdopt
        );
        assert_eq!(
            kind.consumes_operands(),
            kind == StandardPrimitiveKind::NetClose
        );
        if matches!(
            kind,
            StandardPrimitiveKind::NetClose | StandardPrimitiveKind::NetShutdownWrite
        ) || local_addr
        {
            assert!(matches!(result, B(Int)));
        } else if kind != StandardPrimitiveKind::NetAdopt {
            assert!(matches!(result, B(Long)));
        }
    }
    // SPEC-1033 与 SPEC-1034 合流：带时限的 connect 与无时限形态取同一个 Long 端点字
    // （`scope << 32 | family << 16 | port`），末尾再取 Long 截止时间。
    let (plain, _) = StandardPrimitiveKind::NetTcpConnect.signature();
    let (timed, _) = StandardPrimitiveKind::NetTcpConnectTimed.signature();
    assert!(matches!(plain[2], B(Long)));
    assert!(matches!(timed[2], B(Long)) && matches!(timed[3], B(Long)));
    // SPEC-1044：UDP 发送的带时限形态是无时限区间形态加末尾的 Long 截止时间。
    for (plain, timed) in [
        (
            StandardPrimitiveKind::NetSendToRange,
            StandardPrimitiveKind::NetSendToTimed,
        ),
        (
            StandardPrimitiveKind::NetSend,
            StandardPrimitiveKind::NetSendTimed,
        ),
        // SPEC-1045：带时限解析同样是无时限形态加末尾的 Long 截止时间。
        (
            StandardPrimitiveKind::NetResolve,
            StandardPrimitiveKind::NetResolveTimed,
        ),
    ] {
        let (plain, _) = plain.signature();
        let (timed, _) = timed.signature();
        assert_eq!(timed.len(), plain.len() + 1);
        assert!(matches!(timed[plain.len()], B(Long)));
    }
}
