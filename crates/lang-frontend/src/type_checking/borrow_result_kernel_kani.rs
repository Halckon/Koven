use super::borrow_result_kernel::{
    ParameterBorrowDecision, ParameterBorrowStep, receiver_allows_borrow_return,
    run_parameter_borrow_return, step_parameter_borrow_return,
};
use super::text_primitive::{
    FileOperation, MathOperation, PrimitiveOperandType, StandardPrimitiveKind,
};
use super::{BuiltinType, ParameterMode};

fn param_mode_opt_from_tag(tag: u8) -> Option<ParameterMode> {
    match tag {
        0 => None,
        1 => Some(ParameterMode::Borrow),
        2 => Some(ParameterMode::Inout),
        _ => Some(ParameterMode::Value),
    }
}

/// 覆盖全部 67 个原语：9 个文本/流原语，`MathOperation::ALL` 前 7 种运算的 Double/Float 各 7 个，
/// 加 SPEC-0926 的 5 个文件原语、SPEC-0927 的 4 个 socket 原语、SPEC-0942 的 `stdinReadLine`
/// 与 NET1 的 `netTcpConnect`、`netAccept`、`netRead`、`netWrite`、`netShutdownWrite`、`netPeerAddr`，
/// 以及 SPEC-0965 的 `directoryLoad`、SPEC-0969 的 `processExit`、SPEC-0974 的 Double/Float `Pow`
/// 与 SPEC-0992（NET2）的 `netUdpOpen`、`netSendTo`、`netReceiveFrom`，以及 SPEC-1031（NET3）的
/// `netWriteRange`、`netReadRange`、`netSendToRange`、`netUdpConnect`、`netSend`（标签 44–48）
/// 与 SPEC-1032（NET3）的 `netResolve`（标签 49），以及 SPEC-1034（NET3 超时运行时）的 `netDeadline`、
/// `netTcpConnectTimed`、`netAcceptTimed`、`netReadTimed`、`netWriteTimed`、`netReceiveFromTimed`
/// （标签 50–55），以及 L6b `koven.time` 的 `timeMonotonicNanos`、`timeWallNanos`、`timeSleepNanos`
/// （标签 56–58），以及 SPEC-1044（NET3 其余超时）的 `netSendToTimed`、`netSendTimed`（标签 59–60），
/// 以及 SPEC-1045（NET3 解析超时）的 `netResolveTimed`（标签 61）。
/// SPEC-1033（NET3 scope）不新增原语，只把七个端点原语（含 `netTcpConnectTimed`）的
/// 端点字由 Int 改为 Long（高 32 位携带 IPv6 scope id）。
fn text_primitive_from_tag(tag: u8) -> StandardPrimitiveKind {
    match tag {
        0 => StandardPrimitiveKind::ByteLength,
        1 => StandardPrimitiveKind::ByteAt,
        2 => StandardPrimitiveKind::Utf8ErrorOffset,
        3 => StandardPrimitiveKind::CopyBytes,
        4 => StandardPrimitiveKind::CopySlice,
        5 => StandardPrimitiveKind::StdoutWrite,
        6 => StandardPrimitiveKind::StderrWrite,
        21..=25 => StandardPrimitiveKind::File(FileOperation::ALL[(tag - 21) as usize]),
        26 => StandardPrimitiveKind::NetTcpOpen,
        27 => StandardPrimitiveKind::NetAdopt,
        28 => StandardPrimitiveKind::NetLocalAddr,
        29 => StandardPrimitiveKind::NetClose,
        30 => StandardPrimitiveKind::File(FileOperation::ReadLine),
        31 => StandardPrimitiveKind::NetTcpConnect,
        32 => StandardPrimitiveKind::NetAccept,
        33 => StandardPrimitiveKind::NetRead,
        34 => StandardPrimitiveKind::NetWrite,
        35 => StandardPrimitiveKind::NetShutdownWrite,
        36 => StandardPrimitiveKind::NetPeerAddr,
        37 => StandardPrimitiveKind::File(FileOperation::DirectoryLoad),
        38 => StandardPrimitiveKind::File(FileOperation::ProcessExit),
        39 | 40 => StandardPrimitiveKind::Math {
            operation: MathOperation::Pow,
            double: tag == 39,
        },
        41 => StandardPrimitiveKind::NetUdpOpen,
        42 => StandardPrimitiveKind::NetSendTo,
        43 => StandardPrimitiveKind::NetReceiveFrom,
        44 => StandardPrimitiveKind::NetWriteRange,
        45 => StandardPrimitiveKind::NetReadRange,
        46 => StandardPrimitiveKind::NetSendToRange,
        47 => StandardPrimitiveKind::NetUdpConnect,
        48 => StandardPrimitiveKind::NetSend,
        49 => StandardPrimitiveKind::NetResolve,
        50 => StandardPrimitiveKind::NetDeadline,
        51 => StandardPrimitiveKind::NetTcpConnectTimed,
        52 => StandardPrimitiveKind::NetAcceptTimed,
        53 => StandardPrimitiveKind::NetReadTimed,
        54 => StandardPrimitiveKind::NetWriteTimed,
        55 => StandardPrimitiveKind::NetReceiveFromTimed,
        56 => StandardPrimitiveKind::File(FileOperation::TimeMonotonicNanos),
        57 => StandardPrimitiveKind::File(FileOperation::TimeWallNanos),
        58 => StandardPrimitiveKind::File(FileOperation::TimeSleepNanos),
        59 => StandardPrimitiveKind::NetSendToTimed,
        60 => StandardPrimitiveKind::NetSendTimed,
        61 => StandardPrimitiveKind::NetResolveTimed,
        62 => StandardPrimitiveKind::StdoutWriteBytes,
        63 => StandardPrimitiveKind::StderrWriteBytes,
        64 => StandardPrimitiveKind::File(FileOperation::WriteAt),
        65 => StandardPrimitiveKind::File(FileOperation::Sync),
        66 => StandardPrimitiveKind::File(FileOperation::DirectorySync),
        _ => {
            let math = tag - 7;
            StandardPrimitiveKind::Math {
                operation: MathOperation::ALL[(math % 7) as usize],
                double: math < 7,
            }
        }
    }
}

#[kani::proof]
fn verify_receiver_and_step_parameter_borrow_return_exhaustive() {
    let r_tag: u8 = kani::any();
    kani::assume(r_tag < 4);
    let receiver = param_mode_opt_from_tag(r_tag);
    let expected = matches!(receiver, Some(ParameterMode::Borrow | ParameterMode::Inout));
    assert_eq!(receiver_allows_borrow_return(receiver), expected);

    let index: usize = kani::any();
    let name_matches: bool = kani::any();
    let is_owned: bool = kani::any();
    let step = step_parameter_borrow_return(index, name_matches, is_owned);
    if !name_matches {
        assert_eq!(step, ParameterBorrowStep::Continue);
    } else if is_owned {
        assert_eq!(step, ParameterBorrowStep::RejectOwned);
    } else {
        assert_eq!(step, ParameterBorrowStep::Accept(index));
    }
}

#[kani::proof]
#[kani::unwind(8)]
fn verify_run_parameter_borrow_return_first_match_len_6() {
    let matches_buf: [bool; 6] = [
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
    ];
    let owned_buf: [bool; 6] = [
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
        kani::any(),
    ];
    let len: usize = kani::any();
    kani::assume(len <= 6);

    let matches = &matches_buf[..len];
    let owned = &owned_buf[..len];
    let decision = run_parameter_borrow_return(matches, owned);

    let mut first_match: Option<usize> = None;
    let mut i = 0;
    while i < len {
        if matches[i] && first_match.is_none() {
            first_match = Some(i);
        }
        i += 1;
    }

    match first_match {
        None => assert_eq!(decision, ParameterBorrowDecision::NotFound),
        Some(idx) => {
            assert!(idx < len);
            if owned[idx] {
                assert_eq!(decision, ParameterBorrowDecision::OwnedParameter);
            } else {
                assert_eq!(decision, ParameterBorrowDecision::Selected(idx));
            }
        }
    }
}

#[kani::proof]
// 参数切片至多 8 项（SPEC-1044 的 `netSendToTimed`），Math 臂的 `iter().all`、File 臂的 `iter().any`
// 与各臂的区间 `any` 需要显式展开界，否则 CBMC 无界展开。
#[kani::unwind(9)]
fn verify_text_primitive_signatures_exhaustive() {
    let tag: u8 = kani::any();
    // 标签 0–49、SPEC-1034 的 50–55、L6b `koven.time` 的 56–58、SPEC-1044 的 59–60 与 SPEC-1045 的 61。
    // SPEC-1431 的两个标准流字节写入追加在 62、63。
    // SPEC-1432 的定位写、文件与目录同步追加在 64–66。
    kani::assume(tag < 67);
    let kind = text_primitive_from_tag(tag);
    let (params, result) = kind.signature();

    assert!(!params.is_empty() && params.len() <= 8);
    assert!(!matches!(result, PrimitiveOperandType::Bytes));

    match kind {
        StandardPrimitiveKind::ByteLength
        | StandardPrimitiveKind::StdoutWrite
        | StandardPrimitiveKind::StderrWrite => {
            assert_eq!(params.len(), 1);
            assert!(matches!(
                params[0],
                PrimitiveOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
        }
        StandardPrimitiveKind::ByteAt => {
            assert_eq!(params.len(), 2);
            assert!(matches!(
                params[0],
                PrimitiveOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(
                params[1],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::UByte)
            ));
        }
        StandardPrimitiveKind::Utf8ErrorOffset
        | StandardPrimitiveKind::StdoutWriteBytes
        | StandardPrimitiveKind::StderrWriteBytes => {
            assert_eq!(params.len(), 1);
            assert!(matches!(params[0], PrimitiveOperandType::Bytes));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
        }
        StandardPrimitiveKind::CopyBytes => {
            assert_eq!(params.len(), 1);
            assert!(matches!(params[0], PrimitiveOperandType::Bytes));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::String)
            ));
        }
        StandardPrimitiveKind::CopySlice => {
            assert_eq!(params.len(), 3);
            assert!(matches!(
                params[0],
                PrimitiveOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(
                params[1],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::String)
            ));
        }
        StandardPrimitiveKind::Math { operation, double } => {
            let width = if double {
                BuiltinType::Double
            } else {
                BuiltinType::Float
            };
            assert_eq!(params.len(), if operation.is_binary() { 2 } else { 1 });
            assert!(params.iter().all(|param| matches!(
                param,
                PrimitiveOperandType::Builtin(builtin) if *builtin == width
            )));
            assert!(matches!(result, PrimitiveOperandType::Builtin(builtin) if builtin == width));
        }
        StandardPrimitiveKind::File(operation) => {
            let reads_bytes = params
                .iter()
                .any(|param| matches!(param, PrimitiveOperandType::Bytes));
            assert_eq!(
                reads_bytes,
                matches!(operation, FileOperation::Write | FileOperation::WriteAt)
            );
            let expected = match operation {
                FileOperation::LoadedByte => BuiltinType::UByte,
                FileOperation::Load
                | FileOperation::ReadLine
                | FileOperation::DirectoryLoad
                | FileOperation::TimeMonotonicNanos
                | FileOperation::TimeWallNanos => BuiltinType::Long,
                _ => BuiltinType::Int,
            };
            assert!(
                matches!(result, PrimitiveOperandType::Builtin(builtin) if builtin == expected)
            );
        }
        StandardPrimitiveKind::NetTcpOpen
        | StandardPrimitiveKind::NetTcpConnect
        | StandardPrimitiveKind::NetUdpOpen
        | StandardPrimitiveKind::NetUdpConnect => {
            // SPEC-1033：端点标量 `scope << 32 | family << 16 | port` 为 Long。
            assert_eq!(params.len(), 3);
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
        }
        StandardPrimitiveKind::NetAdopt => {
            assert_eq!(params.len(), 1);
            assert!(matches!(result, PrimitiveOperandType::NetHandle));
            assert!(!kind.consumes_operands());
        }
        StandardPrimitiveKind::NetLocalAddr | StandardPrimitiveKind::NetPeerAddr => {
            assert_eq!(params.len(), 2);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0) && kind.exclusive_operand(1));
        }
        StandardPrimitiveKind::NetRead => {
            assert_eq!(params.len(), 2);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0) && kind.exclusive_operand(1));
        }
        StandardPrimitiveKind::NetWrite => {
            assert_eq!(params.len(), 3);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0) && !kind.exclusive_operand(1));
        }
        StandardPrimitiveKind::NetShutdownWrite => {
            assert_eq!(params.len(), 1);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0));
        }
        StandardPrimitiveKind::NetAccept => {
            assert_eq!(params.len(), 1);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0));
        }
        StandardPrimitiveKind::NetClose => {
            assert_eq!(params.len(), 1);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(kind.consumes_operands());
        }
        StandardPrimitiveKind::NetSendTo => {
            assert_eq!(params.len(), 5);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                params[3],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                params[4],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0) && !kind.exclusive_operand(1));
        }
        // NET2：调用方数组与地址数组是两个独占借用；token 仍为共享借用。
        StandardPrimitiveKind::NetReceiveFrom => {
            assert_eq!(params.len(), 3);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(params[2], PrimitiveOperandType::Bytes));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0));
            assert!(kind.exclusive_operand(1) && kind.exclusive_operand(2));
        }
        // NET3：区间形态在 token 与数组之后取两个 Int 区间端点；只有读区间独占借用数组。
        StandardPrimitiveKind::NetWriteRange
        | StandardPrimitiveKind::NetReadRange
        | StandardPrimitiveKind::NetSend => {
            assert_eq!(params.len(), 4);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[3],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0));
            assert_eq!(
                kind.exclusive_operand(1),
                kind == StandardPrimitiveKind::NetReadRange
            );
            assert!(!kind.exclusive_operand(2) && !kind.exclusive_operand(3));
        }
        StandardPrimitiveKind::NetSendToRange => {
            assert_eq!(params.len(), 7);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[3],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[4],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                params[5],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                params[6],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0) && !kind.exclusive_operand(1));
        }
        // NET3：主机名为共享借用 String，地址数组独占借用；不取 token。
        StandardPrimitiveKind::NetResolve => {
            assert_eq!(params.len(), 2);
            assert!(matches!(
                params[0],
                PrimitiveOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0));
            assert!(kind.exclusive_operand(1));
        }
        // SPEC-1045：同 `NetResolve`，末尾再取 Long 截止时间；只有地址数组独占借用。
        StandardPrimitiveKind::NetResolveTimed => {
            assert_eq!(params.len(), 3);
            assert!(matches!(
                params[0],
                PrimitiveOperandType::Builtin(BuiltinType::String)
            ));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0) && !kind.exclusive_operand(2));
            assert!(kind.exclusive_operand(1));
        }
        // SPEC-1034：带时限形态都以 Long 绝对截止时间作为最后一个标量；只有读与接收独占借用数组。
        StandardPrimitiveKind::NetDeadline => {
            assert_eq!(params.len(), 1);
            assert!(matches!(
                params[0],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands() && !kind.exclusive_operand(0));
        }
        StandardPrimitiveKind::NetTcpConnectTimed => {
            // SPEC-1033 合流：端点字同 `NetTcpConnect`，为 Long。
            assert_eq!(params.len(), 4);
            assert!(matches!(
                params[0],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                params[1],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                params[3],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!(0..4).any(|index| kind.exclusive_operand(index)));
        }
        StandardPrimitiveKind::NetAcceptTimed => {
            assert_eq!(params.len(), 2);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(
                params[1],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0) && !kind.exclusive_operand(1));
        }
        StandardPrimitiveKind::NetReadTimed
        | StandardPrimitiveKind::NetWriteTimed
        | StandardPrimitiveKind::NetSendTimed => {
            assert_eq!(params.len(), 5);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[3],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[4],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0));
            assert_eq!(
                kind.exclusive_operand(1),
                kind == StandardPrimitiveKind::NetReadTimed
            );
            assert!(!(2..5).any(|index| kind.exclusive_operand(index)));
        }
        StandardPrimitiveKind::NetReceiveFromTimed => {
            assert_eq!(params.len(), 4);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(params[2], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[3],
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!kind.exclusive_operand(0));
            assert!(kind.exclusive_operand(1) && kind.exclusive_operand(2));
            assert!(!kind.exclusive_operand(3));
        }
        // SPEC-1044：同 `NetSendToRange` 的七个形参，末尾再取 Long 截止时间；token 与数组都共享借用。
        StandardPrimitiveKind::NetSendToTimed => {
            assert_eq!(params.len(), 8);
            assert!(matches!(params[0], PrimitiveOperandType::NetHandle));
            assert!(matches!(params[1], PrimitiveOperandType::Bytes));
            assert!(matches!(
                params[2],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(matches!(
                params[3],
                PrimitiveOperandType::Builtin(BuiltinType::Int)
            ));
            assert!(
                params[4..]
                    .iter()
                    .all(|param| matches!(param, PrimitiveOperandType::Builtin(BuiltinType::Long)))
            );
            assert!(matches!(
                result,
                PrimitiveOperandType::Builtin(BuiltinType::Long)
            ));
            assert!(!kind.consumes_operands());
            assert!(!(0..8).any(|index| kind.exclusive_operand(index)));
        }
    }
}
