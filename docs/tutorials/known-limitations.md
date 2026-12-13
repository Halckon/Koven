# 已知限制

> **性质**：教程辅助页 · **状态**：current · **读取时机**：程序通过 `kovenc check` 却在 `kovenc build`／`run` 失败时 · **唯一真源**：本页与 `known-limitations.json`

下列程序都符合[现行 Guide](../guide/README.md)，`kovenc check` 通过，但当前原生后端还不能编译，
`kovenc build`／`run` 以退出码 2 失败。每条给出可运行的绕行写法。`scripts/check_known_limitations.py`
逐条实测：限制不再复现或绕行写法输出不符时检查失败，本页随之删改，不会过期。

## 类带可空标量字段

字段类型为 `Int?`、`Long?` 等可空标量的普通 class，构造或读取都无法原生编译。

```koven limit-nullable-scalar-field
class Entry(val name: String, val size: Long?)
fun main() { val e = Entry("a", 7L); println(e.name) }
```

绕行：改用非空字段并单独记录是否存在。

```koven fix-nullable-scalar-field
class Entry(val name: String, val size: Long, val hasSize: Boolean)
fun main() { val e = Entry("a", 7L, true); if (e.hasSize) { println("size=${e.size}") } else { println("no size") } }
```

## 直接对标准库调用使用 `?`

对 `File.readText(...)`、`stdin.readLine(...)` 等标准库调用的结果直接写后缀 `?` 无法原生编译。

```koven limit-try-on-library-call
import koven.io.File
import koven.io.IoError
fun done(): Unit {}
fun show(): Result<Unit, IoError> { val text = File.readText("/nonexistent/x", 64)?; println(text); return Ok(done()) }
fun main() { val r = show(); when (r) { is Ok -> println("ok"); is Err -> println("err") } }
```

绕行：用普通函数原样返回库调用结果，再对该函数调用使用 `?`。

```koven fix-try-on-library-call
import koven.io.File
import koven.io.IoError
fun done(): Unit {}
fun load(path: String): Result<String, IoError> = File.readText(path, 64)
fun show(): Result<Unit, IoError> { val text = load("/nonexistent/x")?; println(text); return Ok(done()) }
fun main() { val r = show(); when (r) { is Ok -> println("ok"); is Err -> println("err") } }
```

## Elvis 作为调用实参

`?:` 表达式直接作为函数实参无法原生编译。

```koven limit-elvis-call-argument
fun find(k: Int): String? { if (k == 0) { return null }; return "found" }
fun main() { println(find(0) ?: "missing") }
```

绕行：先绑定到局部 `val`。

```koven fix-elvis-call-argument
fun find(k: Int): String? { if (k == 0) { return null }; return "found" }
fun main() { val s = find(0) ?: "missing"; println(s) }
```

## 在分支内直接判空 `Result<String?, E>` 的载荷

`is Ok` 分支里直接写 `r.success == null` 时后端报内部模型错误（`InvalidModel`／`MissingFact`）。
同样写法对 `Int?` 载荷可以运行。

```koven limit-nullable-string-payload-test
class Err1(val msg: String)
fun line(k: Int): Result<String?, Err1> { if (k == 0) { return Ok(null) }; return Ok("x") }
fun main() { val l = line(0); when (l) { is Ok -> { if (l.success == null) { println("eof") } else { println("line") } }; is Err -> println("err") } }
```

绕行：先把载荷绑定到局部 `val` 再判空。

```koven fix-nullable-string-payload-test
class Err1(val msg: String)
fun line(k: Int): Result<String?, Err1> { if (k == 0) { return Ok(null) }; return Ok("x") }
fun main() { val l = line(0); when (l) { is Ok -> { val s = l.success; if (s == null) { println("eof") } else { println(s) } }; is Err -> println("err") } }
```
