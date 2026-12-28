//! SPEC-1442、SPEC-1455：核对两次调用与最后交付的实际值。原生输出不能证明独占结束动作已发布。
#[path = "../../../../scripts/loan_kernel/phase2_replay/tests/k03_cases/input.rs"]
mod input;

use super::TestDirectory;
use input::SecondCall;

#[test]
fn consecutive_inout_calls_consume_the_second_updated_packet() {
    assert_updated_packet(SecondCall::Positional);
}

#[test]
fn reversed_named_arguments_consume_the_second_updated_packet() {
    assert_updated_packet(SecondCall::ReversedNamed);
}

fn assert_updated_packet(style: SecondCall) {
    let directory = TestDirectory::create();
    for (exchange, expected) in [
        (false, "write=1 read=2\nwrite=12 read=2\nconsume=122\n"),
        (true, "write=1 read=2\nwrite=2 read=12\nconsume=32\n"),
    ] {
        let source = input::source(exchange, style);
        directory.assert_native(&source, expected);
    }
}
