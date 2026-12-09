# SPEC-0856：Preview 依赖安装先核对支持的 Ubuntu 版本

> **性质**：实施合同和验收账本 · **状态**：in-progress · **读取时机**：维护 Preview 依赖安装与宿主边界时 · **唯一真源**：本片实施及验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 前置 Spec | [SPEC-0272](../../archive/specs/0272-preview-candidate-package.md)、[SPEC-0805](0805-preview-offline-verification.md) |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |

Preview 的 Linux 依赖入口确认宿主是 Ubuntu 24.04 x86_64 后，再委派给包内 LLVM 安装器。
宿主版本取系统 os-release。其他发行版或版本在初始检查处返回现行平台诊断。
Core CI 的安装器自行维护其更广的发行版支持。

## 验收

将两个实际生产脚本按 Preview 的结构放入临时目录。模拟 Ubuntu 26.04 时，原入口
尝试调用包中没有的脚本并退出 127。修改后在委派前返回平台诊断与退出码 1。
模拟 Ubuntu 24.04 时，入口继续调用共享安装器并刷新缓存。
Python 定向检查 4 项通过。断网的真实 Ubuntu 26.04 容器也在委派前退出 1，
并输出当前 Preview 的平台诊断。支持宿主的完整安装待正式 CI。
