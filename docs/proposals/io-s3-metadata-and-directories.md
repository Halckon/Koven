# IO-S3 文件元数据与目录创建：接口与宿主映射论证

> **性质**：非规范候选设计 · **状态**：接口已按 Guide v0.108 实施；本页论证本身未启用（2026-12-31 随 SPEC-1594 提出；§4 五项已裁定，合同与验收见 [SPEC-1595](../archive/specs/1595-io-s3-file-metadata-and-directories.md)） · **读取时机**：起草 IO-S3 的 Spec 与 Guide 增量时 · **唯一真源**：本页的候选接口、宿主映射与待裁定项；现行语义以 [Guide](../guide/README.md) 为准

本文不修改或启用任何 Guide 规则，不批准 Spec，不授权实现。来源：《Koven V1 独立标准库能力开发交接》§5（IO-S3），
基线为 SPEC-1594（Guide v0.107）。下文的接口名、字段与错误归类都是候选。

## 1. 真实程序需要什么

| 程序 | 现在的绕路 | 最小需求 |
|---|---|---|
| xsv index | 宿主脚本比较 CSV 与 `.idx` 新旧 | 两个路径的修改时间，跟随链接 |
| xsv partition | 预先代建输出目录 | 创建单级目录；已存在的目录视为成功 |
| wc | 宿主给出文件大小 | 普通文件大小；已打开读流的大小（避免二次按路径查询的竞态） |
| rg | 宿主预先展开路径与链接 | 区分文件、目录、链接，查询时可选不跟随末段链接；判断两个路径是否同一文件 |

SPEC-1594 已交付的 `StreamInfo` 只覆盖标准流，`Directory.list` 只给条目种类与普通文件大小，都不能替代上表。

## 2. 候选接口

| 候选 | 宿主映射 | 说明 |
|---|---|---|
| `File.metadata(path: String): Result<FileMetadata, IoError>` | `stat`（跟随末段链接） | 便利文件读写都跟随链接，默认一致 |
| `File.linkMetadata(path: String): Result<FileMetadata, IoError>` | `lstat` | 末段是链接时报 Symlink，不跟随 |
| `FileSource.metadata()`／`FileSink.metadata()`：`Result<FileMetadata, IoError>` | `fstat` 同一描述符 | wc 用已打开的读流查大小，无路径竞态 |
| `FileMetadata(kind, size: Long?, modified: …?, …)` | `st_mode`、`st_size`、修改时间 | 普通 MoveOnly class，同 `DirectoryEntry`、`StreamInfo` |
| `File.isSameFile(a: String, b: String): Result<Boolean, IoError>` | 两次 `stat`，比较 `st_dev` 与 `st_ino` | 硬链接与软链接身份；不公开 inode 数字 |
| `Directory.create(path: String): Result<Unit, IoError>` | `mkdir(path, 0777)` 受 umask 约束 | 单级，父目录必须存在 |
| `Directory.createAll(path: String): Result<Unit, IoError>` | 逐级 `mkdir`，已存在的目录跳过 | 对应 `mkdir -p`，与单级分开裁决 |

`kind` 复用 `DirectoryEntryKind`（File、Directory、Symlink、Other），跟随模式下不会出现 Symlink；`size` 只对 File 有值，
与 `DirectoryEntry`、`StreamInfo` 一致。路径检查顺序、NUL、空路径与宿主原因表沿用便利文件读写。

## 3. 宿主映射与差异

- **时间**：Linux `st_mtim`、Darwin `st_mtimespec`，字段偏移取自构建时 `libc`（与 `Directory.list` 取 `st_mode` 相同做法）。
  精度由文件系统决定，不承诺纳秒精度，也不承诺单调。
- **大小**：只对普通文件可靠；目录、设备、FIFO 的 `st_size` 在两宿主含义不同，报 null 而不是伪造 0。
- **链接**：跟随与不跟随分成两个入口，不把 `writeBytesAt` 拒绝末段链接的限制推广到元数据。循环链接为 ELOOP，按现表归 Other。
- **身份**：`(st_dev, st_ino)` 在同一次比较内有效；文件删除后 inode 可能复用，所以只提供「此刻是否同一文件」，不提供可保存的身份值。
- **mkdir**：新目录权限 0777 受 umask 约束；EEXIST 无论已存在的是目录、文件还是链接都报同一码，`createAll` 需要再 `stat`
  一次区分「已是目录」（成功）与「是文件」（失败）。中间级创建失败时，已建的上级目录保留，不回滚。
- **TOCTOU**：检查与使用之间的竞争不消除，同 Guide 13 现有表述；需要无竞态的大小请用已打开流的 `metadata()`。
- **负例副作用**：任何失败都不得创建、截断或改写目标；`createAll` 失败只可能留下已建成的上级目录。

## 4. 待裁定项（2026-12-31 已裁定：Q1 选 B、字段 `modifiedTimeNanos`；Q2 选 B；Q3 选 A；Q4 暂缓；Q5 选 A。边界写入 SPEC-1595 §3.1）

| # | 问题 | 选项 | 建议 |
|---|---|---|---|
| Q1 | 修改时间的类型 | A：`koven.time.Instant?`，B：纪元纳秒 `Long?` | A 读起来清楚，但 `koven.io` 会按需带上 `koven.time` 与 `koven.math`（检查耗时增加）；B 无依赖。建议 B，并在 `koven.time` 侧补 `Instant` 转换 |
| Q2 | 「已存在」的错误归类 | A：新增 `IoErrorKind.AlreadyExists`，B：归 Other 并在描述里写明 | A 会让用户已有的穷尽 `when` 失效；建议 B，`createAll` 对已是目录的情况直接成功，大多数程序不需要区分 |
| Q3 | 单级 `create` 遇到已存在的目录 | A：报错，B：成功 | 建议 A（与 `mkdir` 一致），需要幂等时用 `createAll` |
| Q4 | 是否同时提供只读权限位与所有者 | 本批不提供 | 真实程序没有需求，权限模型两宿主差异大 |
| Q5 | 已打开流的 `metadata()` 是否进入首批 | A：进入，B：后置 | 建议 A，wc 的大小判断需要它，实现只是一次 `fstat` |

## 5. 不在 S3

同句柄 sync、定位、截断、改名与删除归 IO-S4；访问时间、创建时间、扩展属性、ACL、目录遍历递归与通配展开不做。
