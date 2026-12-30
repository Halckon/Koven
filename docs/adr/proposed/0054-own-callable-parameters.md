# ADR-0054：`own` 函数形参按具体闭包类型实例化

> **性质**：架构决策记录 · **状态**：proposed · **读取时机**：实现 `own` 模式的函数类型形参时 · **唯一真源**：本 ADR

## 状态

proposed

## 接受依据

待用户确认。

## 背景

```kotlin
fun ap(own f: () -> Int): Int = f()
fun main() { val n = 3; println("${ap(move { n + 1 })}") }
```

Guide 允许 `own` 函数形参，`check` 通过；基线 `091904ce6` 上 `build` 报 `UnsupportedNode`。实参是无捕获 lambda 或
函数引用 `::one` 时同样失败。[ADR-0034 §4](../accepted/0034-refine-closures-and-callable-views.md) 把这个位置留在范围外，
要求“按 concrete callable 类型实例化，或者另立 ADR”，目前只有 §4.1 的几个封闭例外与
[ADR-0045](../accepted/0045-thread-entry-contract.md) 的线程入口可用。

每个闭包的大小和析构都不同。被调函数取得所有权后要负责析构它，所以必须知道具体类型。

## 决策

1. **按具体类型实例化。** 每个 `own` 函数形参视为被调函数的一个隐藏类型参数，由实参的具体 callable 类型决定；
   函数按这些类型各生成一份，静态分派。无捕获 lambda 与函数引用的具体类型是函数指针，共用一份。
2. **不擦除。** 不引入堆环境、运行时析构表或统一的胖指针。这与 ADR-0009、ADR-0034、ADR-0045 一致。
3. **所有权。** 实参按普通 `own` 实参整体移入。被调函数可调用零次或多次，可再移交给另一个 `own` 函数形参，
   或返回；未移走时在其作用域出口恰好析构一次。
4. **来源必须确定。** 实参的具体类型须在编译期唯一：直接写出的 lambda、局部绑定、函数引用、返回闭包的调用、
   或调用者自己的 `own` 函数形参。两条分支给出不同布局时继续拒绝。
5. **不允许无限实例化。** 递归地把形参包进新闭包再传给自己时，具体类型会不断增长，按
   [ADR-0024](../accepted/0024-reject-parameter-growing-runtime-recipes.md) 的原则拒绝；原样转交给自己可用。
6. **借用形参不变。** 不写 `own` 的函数形参仍用 callable view，只生成一份代码。

### 不在范围内

- 函数值存入字段、容器或枚举（现报 L0145）。
- 不同布局闭包的分支合流。
- 公开 C ABI 与动态分发。

## 替代方案

- **堆上统一环境加析构函数指针。** 每个函数只生成一份代码，也能存进字段；但隐式分配并引入类型擦除，
  ADR-0034 方案 B 已否决。
- **当作借用处理，由调用方析构。** 不能返回或继续移交，析构时机也与 `own` 的含义不符。
- **保持拒绝，并在 `check` 报错。** 成本最低，用户可去掉 `own`；但 Guide 允许的写法仍不可用。
  若本 ADR 不被接受，应至少做这一项，避免 `check` 通过而 `build` 失败。

## 后果

- 代码量随“不同闭包 × 被调函数”增长，仅影响写了 `own` 的函数形参。
- ADR-0034 §4.1 的封闭例外继续有效；实施时先复用，再评估能否并入本规则。

验收：带 `deinit` 捕获的闭包在调用零次、一次、多次，再移交、返回和提前离开时都恰好析构一次；
不同布局合流与增长式递归被拒绝；同一具体类型只生成一份实例；macOS 与 Linux 都实测。

## 关联

- 局部扩展：[ADR-0034](../accepted/0034-refine-closures-and-callable-views.md) §4
- 依据：[ADR-0009](../accepted/0009-concrete-closure-internal-abi.md)、[ADR-0024](../accepted/0024-reject-parameter-growing-runtime-recipes.md)、
  [ADR-0045](../accepted/0045-thread-entry-contract.md)
- 取代的 ADR：无
- 被以下 ADR 取代：无
