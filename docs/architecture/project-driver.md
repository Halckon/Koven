# 项目工具与编译器的交付边界

> **性质**：当前实现事实 · **状态**：current · **读取时机**：检查项目工具入口和归档身份时 · **唯一真源**：项目驱动、预览验包器与各自的测试

## `koven` 本地项目入口

[项目工具](../../crates/lang-cli/src/koven.rs)与 `kovenc` 同属 `lang-cli`。构建整个包会生成两个文件，
原来的 `cargo run -p lang-cli` 默认运行 `kovenc`。在两个受支持的 Unix 宿主上，`koven` 通过
`exec` 将原始参数、标准流和进程交给同目录的 `kovenc`，不搜索 PATH。启动失败或发现自身
被误装为编译器时退出 2。帮助、项目选取、源码图、编译与诊断继续由同一份编译器实现提供。
此入口没有新增远程包命令，现行 Preview 仍只安装 `kovenc`。

[进程用例](../../crates/lang-cli/tests/koven_cli.rs)复用本地工作区。即使 PATH 中存在可用的
编译器，缺少同目录编译器也必须报错。项目工具与编译器的原始输出和退出状态按相同输入核对。

## 双工具归档的离线检查

[验包器](../../scripts/check_preview_install.py)的 `verify_dual_tool_candidate` 只检查
`koven.preview.v2` 候选，不解包、执行、安装或激活。两个格式共用路径、文件清单、内容与权限校验。

- v1 只声明 `bin/kovenc`，使用 `binary_sha256`，拒绝双工具字段。
- v2 要求 `bin/koven` 与 `bin/kovenc` 都能执行。清单的 `binaries` 以这两个路径为键，
  每项记录 `source_commit`、`target` 和 `sha256`。两项的源码与目标一致，内容摘要不同。
- v2 还需与 `provenance/build.json` 核对身份，要求同一条 release 构建命令选中两个目标。
  [协议测试](../../scripts/tests/test_preview_install.py)验证缺件、内容损坏、相同二进制与版本错配。

该检查证明输入归档和清单内部一致。实际产物来源、宿主依赖以及双宿主安装验收仍需独立证据。
现有[安装和版本管理](../development/preview-candidate.md)只接受 v1。

## 离线源码包解析

[工具库](../../crates/lang-cli/src/lib.rs)与两个可执行文件同属 lang-cli。
以下均为库调用，不改变 kovenc 的清单语法、LSP 或项目命令。当前没有 Registry 客户端联网、
Git 分支解析、自动下载或安装新格式的入口。

### 按构建根锁定

[解析器](../../crates/lang-cli/src/package/resolve.rs)消费已固定的 Git 提交和已知版本目录。
每个项目名在同一根只选一个实例。直接声明才能改变已有来源，撤回的版本仅可沿用同一根的原锁。
冲突报告保留依赖链。多个版本均可用时优先保留原锁，定向更新优先尝试指定库可行的高版本，
其余已锁节点尽量少动。Git 提交没有版本顺序。循环检测与稳定分层排序和本地项目[共用实现](../../crates/lang-cli/src/package/order.rs)。

[Lock](../../crates/lang-cli/src/package/lock.rs) 的 TOML 图以文件内编号记录直接边，
精确来源放在节点上。Registry 边另保留版本约束。解析拒绝错名、错序、未引用节点、未知字段和无效来源。
`check_root` 在不读取目录的前提下核对当前根、直接边和版本兼容性。兼容的约束变化无须移动版本。
`update` 独占创建同目录的 `koven.lock.tmp`，完成解析、验证与同步后才替换 `koven.lock`。
预先存在的暂存文件使本次更新停止，由调用者核实是否有其他写入者。没有自动删除陌生文件的逻辑。

### 本地 Git 快照

[Git 读取器](../../crates/lang-cli/src/package/git_cache.rs)支持普通本地仓库和裸仓库，
从完整提交读取对象，不取工作树内容。不支持以 .git 指针文件定位对象库的关联工作树。
清单按 UTF-8 相对路径的字节排序。SHA-256 输入从 `koven.git.snapshot.v1` 与一个零字节开始，
每个普通文件依次追加路径长度、路径、内容长度、原始内容，两种长度都是 64 位大端无符号数。
排除主机元数据和执行权限，拒绝符号链接和子模块。路径清单驻留内存，文件体按 32 KiB 分块处理。

缓存目录由提交与预期摘要标识。冷读在私有目录构建并复验后发布，竞争写入者复核胜者。
缓存命中时不访问 Git，仍复验整树。仅在快照内解析项目子目录和相对 path，
逐段核对真实大小写。`fetch_catalog` 将这些边绑定到同一提交和不同子目录，供解析器消费。
[固定字节向量和多库用例](../../crates/lang-cli/tests/package_git.rs)覆盖离线复用、半途失败、并发、损坏与路径边界。

### Registry 源码包协议

[离线索引](../../crates/lang-cli/src/package/registry.rs)接收绑定到指定 HTTPS 来源的
`koven.registry` v1 TOML。每条 release 记录包含 name、精确 version、language-version、
sha256、download、yanked、dependencies。依赖只允许显式 registry 和 SemVer 约束。
同一来源的既有名称和版本不可删除或覆盖，只允许改变撤回状态。新来源另建索引。

[验证样例](../../crates/lang-cli/tests/package_registry.rs)以独立固定摘要核对未压缩 tar。
下载位置与字节摘要均须一致。只读取普通文件，拒绝重复路径、文件与目录冲突、附加归档或链接。
根清单必须声明项目版本和语言版本。核对依赖表后以原有清单读取器验证其余字段。
禁止 workspace、path 和 Git 依赖。所有逻辑根需互不重叠，生产根均需存在，
至少一个生产根中有 .ko 文件。验证不解包、不执行源码，通过的条目可交给解析器。
