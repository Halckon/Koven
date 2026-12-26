# Koven 源码依赖与按构建根锁定

> **性质**：非规范工具合同候选 · **状态**：未启用 · **读取时机**：设计远程源码依赖、锁文件与离线装载时 · **唯一真源**：本文的 P01 候选输入与验收案例，现行行为见 [ADR-0046](../adr/accepted/0046-local-source-modules.md)

## 同一项目的两个入口

用 [report](../../crates/lang-cli/tests/fixtures/local-workspace/apps/report/project.toml)
和 [audit](../../crates/lang-cli/tests/fixtures/local-workspace/apps/audit/project.toml)
作为两个构建根。从工作区选中 report 和直接交给工具 report 的清单，读写的都是
`apps/report/koven.lock`。audit 的锁不受影响。库独立开发时可有自己的锁，作为依赖时
只提供清单约束。首版没有共享锁开关。把根标识与锁的存放位置分开，将来工作区可在
同一文件内按成员的相对清单路径保存多张图。

以下从已有 path 切换到 Git 的写法仅作合同示例，现行编译器仍拒绝未知依赖字段。
当前[离线工具库](../architecture/project-driver.md)从固定提交或本地索引开始，尚未接入分支选择器。
清单顶层 version 表示文件格式，language-version 表示语言版本，库发布版本单独记录。

```toml
schema = "koven.project"
version = 1

[project]
name = "report"
language-version = "1"
source-roots = ["src"]

[dependencies]
textkit = { git = "https://example.org/tools.git", subdir = "libs/textkit", branch = "main" }
```

来源只选一种。path 沿用现行相对目录语义。Git 的子目录相对仓库根，省略表示库在根目录。
分支、标签和固定提交互斥，远端仓库中的相对路径不得逃出已锁定的源码树。Registry
来源由显式来源标识、项目名和版本要求构成，私有源缺包时不得改用公共同名包。

## 实例与锁

锁文件保存根的直接边及每个节点的直接边，不能把传递依赖提升为可直接 import 的库。
下面的提交和摘要仅示意字段。codec 表示同一仓库内相对路径引用的库，继承锁定提交。
示例的节点编号只在这一份文件内有效。

```toml
schema = "koven.lock"
version = 1
root = "report"
dependencies = { textkit = { id = 1 } }

[[package]]
id = 0
name = "codec"
git = "https://example.org/tools.git"
commit = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
subdir = "libs/codec"
sha256 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
dependencies = {}

[[package]]
id = 1
name = "textkit"
git = "https://example.org/tools.git"
commit = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
subdir = "libs/textkit"
sha256 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
dependencies = { codec = { id = 0 } }
```

- Git 实例由来源、完整提交、子目录与项目名确定。内容校验覆盖整个已锁定的仓库源码快照，
  同一快照的两个子项目可共享内容。固定提交由边指向的节点提供。移动分支的原选择器
  及变化检测留给命令接入，不能从提交号推断升级顺序。
- Registry 实例由规范来源、项目名和精确发布版本确定，校验发布的不可变源码归档。
  来源别名必须绑定实际来源，不能随本机同名配置悄悄改变。锁和诊断不得记录凭据。
- 本地可变 path 在声明方目录解析。复用现有物理去重与越界规则，保存可移植的相对引用，
  不假定本地目录可从缓存恢复。纯 path 项目不强制生成锁。
- 先按完整身份去重，再按依赖层和身份稳定排序、赋予文件内编号。序列化顺序不取决于网络返回次序。
  每个引用必须存在、名称与项目匹配、无环且全部节点从根可达。相同身份不同摘要直接失败。
- 首版给同根同名库选择满足所有约束的唯一结果。来源不一致、固定提交互斥或版本无交集时，
  输出冲突双方的依赖链。解析所得源码继续遵守[跨项目可见性](../guide/02-names-files-packages.md#跨文件可见性)。
  即使项目不同名，也不能占用同一 package。

## 混合获取

先按选中的构建根检查本地依赖。整个闭包只有 path 边时，所有入口都沿用 ADR-0046，
无须锁文件、缓存或网络。下表只适用于从本地项目或本地路径库可达远程依赖的情况。

冷缓存分两步核对。第一步只读本地清单和锁，校验本地边、锁图结构与精确来源，
不能要求尚未取得的库先提供清单。第二步按操作权限取得锁定的内容，校验摘要，
再核对远端库清单中的项目名、直接边、来源和版本约束。远程清单不能引入锁外下载。
两步都成功才把整张本地图交给编译器。只读或离线入口缺少源码时停在第二步。

| 操作 | 允许的动作 | 失败条件 |
|---|---|---|
| 显式解析、定向更新 | 取版本信息，尽量保留仍满足条件的旧节点，校验完整图后原子写锁 | 冲突、获取失败或校验不符时保留旧锁 |
| 按锁预取 | 只补齐已锁定源码，先校验再发布缓存 | 缺锁、过期或远端缺少精确实例 |
| 普通项目构建 | 校验本地输入，按需预取并核对远程清单，再调用同目录 kovenc | 不得改锁、追踪移动分支或偷偷重选版本 |
| 严格离线构建 | 仅读取有效锁、缓存或已校验的随项目源码 | 不联网，缺项指出具体来源和实例 |
| check、source-set 与 IDE | 只读同一准备好的本地图 | 提示显式解析或预取，不写锁和缓存 |

锁是否过期按当前清单的依赖边、来源、选择器和版本约束核对。Git 分支向前移动、
上游发布新版本不改变已锁定结果。若选择器改变则需显式解析。缓存按内容复用，
不能因为本机存在另一版本就选用它。下载和更新只在 koven 侧进行。
编译器只消费已准备的本地图，保持 [Guide 13](../guide/13-program-runtime-standard-library.md) 的只读检查约定。

## 交接验收

| 输入变体 | 预期 |
|---|---|
| report 再直接依赖相同 codec | 根和 textkit 的 codec 边指向同一节点，根才可显式引用 codec |
| report 分别经 http 和 db 要求 json 1.x 和 2.x | 报出两条路径，停止交给前端 |
| report 与 audit 分别要求 json 1.x 和 2.x | 分别锁定，更新 report 后 audit 锁文件字节不变 |
| 清空缓存后以有效锁构建 | 联网时补同一实例，离线时失败，均不改锁 |
| 冷缓存，锁中同时移除 codec 节点和指向它的边，重排编号使剩余图自洽 | 本地预检通过。发现 textkit 清单仍依赖 codec 后停止，不得另行解析或获取锁外依赖 |
| 两个节点之间成环、名称不匹配或内容被替换 | 拒绝有问题的输入，不发布不完整的图 |

未来同名多版本进入编译器之前，须先明确包实例与声明身份、跨版本名义类型隔离、
链接符号、泛型特化、缓存和 LSP 的一致映射。相同字段或 import 别名不授予跨版本互换能力。
离线锁格式仍为候选。P05 再接入命令和只读加载流程。本片不增加远程命令、网络请求或服务。
