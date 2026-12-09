# SPEC-0770：损坏 Preview 包及 manifest 的管理器诊断

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：维护 Preview 安装和激活前的格式检查 · **唯一真源**：本片错误及管理状态验收

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 原实现基点 | `bb7b7b27592b1165b6481647180bbfb34285b37b` 的 v1 合流候选 |
| 本轮父候选 | `cfeffebcc6289fc7e0f2e3ebb07fa22058006cd4` |
| 路线图 | [V6](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0345](../../archive/specs/0345-preview-version-manager.md)、[SPEC-0766](0766-preview-archive-snapshot-path.md) |

## 合同

损坏的 tar、截断的 gzip 和无效的 DEFLATE 数据在 `preview_manager install` 返回退出码 1、
空 stdout 和 `preview manager: invalid preview archive`。`list` 或 `use` 发现已安装的 manifest
不是 JSON 对象时，返回退出码 1、空 stdout 和 `preview manager: installed manifest identity mismatch`。
失败安装保留已安装集合及当前版本，失败激活保留原 `current`。归档的摘要、清单与成员元数据继续由安装消费者校验。

## 验收

- 使用匹配的 SHA-256 让三类坏归档进入实际解析路径。父候选分别传播 `tarfile.ReadError`、`EOFError`、
  `zlib.error`，非对象已安装清单在 `list` 和 `use` 分别传播 `AttributeError`。
- 迁入后五个入口场景精确匹配退出码和 stderr。保留正常安装、激活与卸载、0766 的两个暂存文件名、
  无效 checksum 和编译器内容篡改对照。macOS 上六项管理器定向测试通过。
- 本轮复用已有双宿主归档回执。当前候选正式双宿主安装 CI 待验。
