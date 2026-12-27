# 项目工具与编译器的交付边界

> **性质**：当前实现事实 · **状态**：current · **读取时机**：检查项目工具入口和归档身份时 · **唯一真源**：项目驱动、预览验包器与各自的测试

## `koven` 项目入口

[项目工具](../../crates/lang-cli/src/koven.rs)与 `kovenc` 同属 `lang-cli`。
`cargo build --locked -p lang-cli` 会在同一目录生成两个工具。Preview v2 从同一次 release 构建打包两者。
版本选择与获取由 `koven` 执行，两个入口共用[项目加载器](../../crates/lang-cli/src/project/mod.rs)。
编译和运行用 `exec` 调用同目录的 `kovenc`，保留标准流与退出码，不搜索 PATH。
同目录缺编译器或解析到驱动自身时退出 2。[入口测试](../../crates/lang-cli/tests/koven_cli.rs)核对这一约定。

### 将第三方源码加入项目

沿用 version 1 的 `project.toml`，在声明方选择依赖来源。下面的地址仅示意，需换成实际仓库或配置镜像。

```toml
[dependencies]
textkit = { git = "https://example.org/tools.git", subdir = "libs/textkit", branch = "main" }
```

Git 选择器在 `branch`、`tag`、`commit` 中选一项。提交必须是完整小写对象 ID。
省略 `subdir` 表示仓库根。切到私有源时把这条边换成
`textkit = { registry = "https://packages.example.org/team", version = "1" }`，
显式更新锁。项目名与公开包名不变时，原来的 import 仍然有效。

```sh
koven resolve --project project.toml
koven update textkit --project project.toml
koven fetch --project project.toml
koven check --project project.toml
koven source-set --project project.toml --graph
koven build --offline --project project.toml --entry report.main -o report
```

同一项目可把 `--project project.toml` 换成 `--workspace <工作区清单> --member report`。
每个构建根独立使用旁边的 `koven.lock`。全是 path 的项目不需要锁或缓存。

| 操作 | 行为 |
|---|---|
| `resolve` | 首次解析或清单变化后重算依赖图，尽量保留匹配的旧选择。确认完整源码图后原子替换锁。 |
| `update <name>` | 显式重选指定依赖。Git 树内相对路径固定同一提交，沿旧图找使用者、按新清单确认仍需同时移动的库。 |
| `fetch`、普通 `build` | 先核对根和可变本地路径项目，再补齐锁内实例。普通构建随后交给编译器。缺锁或本地声明失配时先运行 `resolve`。 |
| `build --offline`、`check`、`source-set`、`run`、`test`、直接调用 `kovenc` | 仅读取锁与已校验源码。缺缓存时先显式 `fetch`。编译、测试和程序自身的输出仍遵守各自约定。 |

[加载流程](../../crates/lang-cli/src/project/locked.rs)从本地声明沿直接边访问已锁定内容。
每次都核对真实的远程清单，避免仅删除传递节点及其入边就可以构建。
新增声明方时，在同一根的旧锁中按项目名、仓库、子目录和选择器查找已有提交。
本地项目删除依赖后，该边不再限制换源。构建前两个入口共用[入口与输出预检](../../crates/lang-cli/src/project_preflight.rs)，
预检失败时由编译器报告原始错误，驱动不获取包。编译器在自己的进程内重验本地输入，用户项目不会被改写成生成的路径清单。
[进程联验](../../crates/lang-cli/tests/package_driver_cli.rs)覆盖工作区选择、菱形更新、可见性与私有源迁移。

### 缓存与传输

默认使用 `$HOME/.koven`，也可设置绝对目录 `KOVEN_HOME`。Git 与 Registry 缓存分别在
`git/`、`registry/` 下。可在工具主目录的 `sources.toml` 中为完整 HTTPS 地址指定本地镜像。
镜像缺失时直接失败。未配置镜像的来源使用 HTTPS，禁止自动跟随重定向。

```toml
[git]
"https://example.org/tools.git" = "/srv/mirrors/tools.git"
[registry]
"https://packages.example.org/team" = "/srv/mirrors/team"
```

只使用自己信任的来源和镜像。镜像由使用者绑定，不从依赖清单选择本机目录。
锁内摘要用于复核已选字节，不提供作者身份认证。当前客户端没有登录或发布命令。

### 离线项目交付

在有网络或镜像的机器先执行 `koven fetch --project project.toml`，再执行
`koven vendor --project project.toml -o vendor`。后者只读本地锁和缓存，也支持选定工作区成员。
目标目录必须尚不存在，父目录必须存在。随项目携带本地 path、原锁及导出目录。
接收方从构建根运行以下命令。

```sh
export KOVEN_HOME="$PWD/vendor"
koven check --project project.toml
koven build --offline --project project.toml --entry report.main -o report
koven test --project project.toml
```

按锁去重复制 Git 提交的完整文件树，包含已跟踪的非源码文件，转交前应检查分发权限与内容。
私有源只复制选定记录、原归档及校验树。不复制访问配置。发布前用新目录重读闭包，缺件或损坏即失败。
纯 path 项目可导出空目录。复现目标是依赖图、程序行为和锁，不承诺产物逐字节一致。

### 为私有源准备候选

```sh
koven package --project project.toml --registry https://packages.example.org/team --version 1.0.0 -o candidate
```

[打包器](../../crates/lang-cli/src/package/registry/publish.rs)接受单项目和精确 SemVer。
清单必须显式声明语言版本，依赖只能指向同一私有源的其他包。生产源码使用项目发现器的排序与路径检查。
只写入去掉测试根并补入版本的清单和生产 .ko。新目录包含单条发布记录的 `index.toml` 和
`<sha256>.tar`，二者通过现有私有源读取器复核。该命令不解析依赖、不编译、不上传。
候选索引只描述本次提交，不可覆盖已有仓库索引。

## 双工具归档和安装

[验包器](../../scripts/check_preview_install.py)的 `verify_dual_tool_candidate` 只检查
`koven.preview.v2` 候选，不解包、执行、安装或激活。两个格式共用路径、文件清单、内容与权限校验。

- v1 只声明 `bin/kovenc`，使用 `binary_sha256`，拒绝双工具字段。
- v2 要求 `bin/koven` 与 `bin/kovenc` 都能执行。清单的 `binaries` 以这两个路径为键，
  每项记录 `source_commit`、`target` 和 `sha256`。两项的源码与目标一致，内容摘要不同。
- v2 还需与 `provenance/build.json` 核对身份，要求同一条 release 构建命令选中两个目标。
  [协议测试](../../scripts/tests/test_preview_install.py)验证缺件、内容损坏、相同二进制与版本错配。

该检查证明输入归档和清单内部一致。实际产物来源、宿主依赖以及双宿主安装验收仍需独立证据。
[安装和版本管理](../development/preview-candidate.md)按清单选择单工具或双工具流程。激活前核对所声明的入口、来源和宿主依赖。

## 锁图和源码核验

[工具库](../../crates/lang-cli/src/lib.rs)与两个可执行文件同属 lang-cli。
[ADR-0051](../adr/accepted/0051-locked-source-projects.md)约定了准备和消费的边界。

### 按构建根锁定

[解析器](../../crates/lang-cli/src/package/resolve.rs)消费已固定的 Git 提交和已知版本目录。
每个项目名在同一根只选一个实例。根显式换源时只释放该依赖独占的传递来源，其他仍在用的库继续受原来源约束，撤回的版本仅可沿用同一根的原锁。
冲突报告保留依赖链。多个版本均可用时优先保留原锁，定向更新优先尝试指定库可行的高版本，
其余已锁节点尽量少动。Git 提交没有版本顺序。循环检测与稳定分层排序和本地项目[共用实现](../../crates/lang-cli/src/package/order.rs)。

[Lock](../../crates/lang-cli/src/package/lock.rs) 的 TOML 图以文件内编号记录直接边，
精确来源放在节点上。Git 的移动选择器作为 ref 随边保存，Registry 边保留版本约束。
本地可变项目标记 local，入边保存相对 path，不为它伪造内容摘要。解析拒绝错名、错序、未引用节点、未知字段和无效来源。
`check_root` 在不读取目录的前提下核对当前根、直接边和版本兼容性。库接口允许兼容的 Registry 约束变化，路径或 Git 选择器变化则失效。
CLI 还逐项核对本地声明，改版本要求后需显式解析，仍兼容的版本可继续保留。
`update` 独占创建同目录的 `koven.lock.tmp`，完成解析、验证与同步后才替换 `koven.lock`。
预先存在的暂存文件使本次更新停止，由调用者核实是否有其他写入者。没有自动删除陌生文件的逻辑。

### Git 选择与本地快照

[来源读取](../../crates/lang-cli/src/package/git_cache/origin.rs)使用系统 Git，在私有裸仓库内读取明确的分支或标签，
按完整对象 ID 获取。按锁补齐时跳过选择器查询，直接读取锁中提交。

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

[私有读取器](../../crates/lang-cli/src/package/registry/client.rs)从来源基址读取 `index.toml`，
下载位置必须是同基址下的普通子路径，依赖必须显式指回该来源。镜像中使用
`index.toml` 和 `<sha256>.tar`。按来源和摘要组织缓存。冷获取先核对锁定的发布与
清单，再逐文件暂存并发布完整目录。命中时复验原始 tar 和整棵树的路径、类型与内容。
索引上限 8 MiB，未压缩源码归档上限 64 MiB。索引保留历史版本，不允许改写或删除，
撤回不阻止原锁复现。失败不自动切换来源。
