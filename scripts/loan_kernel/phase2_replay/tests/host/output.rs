//! 字段与清理宿主共用同一份源码视图和输出校验。每个测试或示例只装载一次。
pub(crate) mod main_output;
mod print;
#[path = "../cleanup_input/resource.rs"]
mod resource;
mod resource_constructor;
mod source;

pub(crate) use source::Source;
