//! SPEC-1600 D8：只有查询调用名的程序让 native 入口记录宿主 argc／argv；只查询工作目录的零参数
//! 入口保持 `i32 main()`，模块里没有进程参数全局，也没有对它们的存储。
use lang_frontend::source::SourceMap;

use crate::ssa::model::{
    EntityId, EntityType, FileCall, Operation, Origin, Program, ScalarConstant, SsaTypeKind,
    TerminatorKind,
};

use super::{PROCESS_ARGC, PROCESS_ARGV};

/// 零参数 `main` 只做一次给定的文件调用（占位实参为 Koven Int 0，结果为 Long 句柄，不使用）。
fn render(
    query: impl Fn(
        crate::ssa::model::ValueId,
    ) -> FileCall<crate::ssa::model::LoanId, crate::ssa::model::ValueId>,
) -> String {
    let mut sources = SourceMap::new();
    let source = sources.add_source("main.ko", "fun main").unwrap();
    let origin = Origin::Source(sources.span(source, 0, 8).unwrap());
    let mut program = Program::default();
    let module = program.add_module("process-info");
    let module = program.module_mut(module).unwrap();
    let int = module.intern_type(SsaTypeKind::Integer {
        bits: 32,
        signed: true,
    });
    let long = module.intern_type(SsaTypeKind::Integer {
        bits: 64,
        signed: true,
    });
    let entry = module.add_function("main", vec![], origin.clone()).unwrap();
    let function = module.function_mut(entry).unwrap();
    let block = function.add_block(vec![], origin.clone()).unwrap();
    let (_, zero) = function
        .append_instruction(
            block,
            Operation::Constant(ScalarConstant::Integer(0)),
            vec![EntityType::Value(int)],
            origin.clone(),
        )
        .unwrap();
    let EntityId::Value(zero) = zero[0] else {
        panic!("constant must produce a value")
    };
    function
        .append_instruction(
            block,
            Operation::File(query(zero)),
            vec![EntityType::Value(long)],
            origin.clone(),
        )
        .unwrap();
    function
        .set_terminator(block, TerminatorKind::Return { values: vec![] }, origin)
        .unwrap();
    crate::llvm::render_verified_program_with_entry(&program, entry)
        .expect("process query program lowers with its native entry")
}

fn main_definition(llvm: &str) -> &str {
    let start = llvm.find("define i32 @main(").expect("native main wrapper");
    let end = llvm[start..]
        .find("\n}\n")
        .map_or(llvm.len(), |end| start + end);
    &llvm[start..end]
}

#[test]
fn current_directory_alone_keeps_the_zero_argument_entry() {
    let llvm = render(|unused| FileCall::CurrentDirectory { unused });
    let main = main_definition(&llvm);
    assert!(main.starts_with("define i32 @main()"), "{main}");
    assert!(llvm.contains("@koven.system.current_directory"), "{llvm}");
    assert!(!llvm.contains(PROCESS_ARGC), "{llvm}");
    assert!(!llvm.contains(PROCESS_ARGV), "{llvm}");
    assert!(!llvm.contains("koven.system.invocation_name"), "{llvm}");
}

#[test]
fn invocation_name_records_argc_and_argv_before_the_entry() {
    let llvm = render(|unused| FileCall::InvocationName { unused });
    let main = main_definition(&llvm);
    assert!(main.starts_with("define i32 @main(i32 "), "{main}");
    assert!(
        main.contains(&format!("ptr @\"{PROCESS_ARGC}\""))
            || main.contains(&format!("ptr @{PROCESS_ARGC}")),
        "{main}"
    );
    assert!(
        main.contains(&format!("ptr @\"{PROCESS_ARGV}\""))
            || main.contains(&format!("ptr @{PROCESS_ARGV}")),
        "{main}"
    );
    assert_eq!(main.matches("store ").count(), 2, "{main}");
}
