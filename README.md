# Koven Programming Language

[![CI](https://github.com/Halckon/koven/actions/workflows/ci.yml/badge.svg)](https://github.com/Halckon/koven/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-1.96.0-orange.svg)](rust-toolchain.toml)

[English](README.md) | [简体中文](README_CN.md) | [Website](https://koven-lang.github.io/koven-site/)

[Hello, Koven](https://koven-lang.github.io/koven-site/tour/practice/hello/) · [Borrowing tutorial](https://koven-lang.github.io/koven-site/tour/practice/borrowing/) · [Language reference](https://koven-lang.github.io/koven-site/spec/) · [Tutorial API](https://koven-lang.github.io/koven-site/api/) · [Roadmap](https://koven-lang.github.io/koven-site/roadmap/)

**Koven** is a compiled systems programming language with Kotlin-inspired syntax, explicit ownership without a garbage collector, and LLVM native code generation. Programs are checked by a borrow checker with call-site loans — no lifetime annotations — and compiled to native executables for AArch64 macOS and x86_64 Linux.

Start with the [executable tutorial](docs/tutorials/README.md) and [Guide v0.105](docs/guide/README.md). The native subset includes sequential collections, Map lookup/update/removal and bounded borrowed iteration, ordinary borrow results, and borrowed List/View ranges with bounded local control flow. These are specific supported combinations, not a promise of arbitrary collection APIs or control flow. See the [current tour notes](docs/tutorials/koven-tour.md#collections-and-borrow-results), [Spec index](docs/specs/README.md), and [architecture](docs/architecture/README.md) for the boundaries.

The runtime uses no tracing garbage collector. Memory and resources follow checked ownership facts: pure-memory values use ASAP drop, while resource values use lexical cleanup. Implementation and native support are bounded; design goals are not claims that every feature or memory-safety property has been verified. Performance and cost acceptance remains deferred.

---

## ⚡ Highlights

These highlights cover [Guide-defined language features](docs/guide/README.md) alongside implemented capabilities, not a complete native support checklist. Native support depends on the compilation entry, types, and control-flow combinations. See the [tutorial](docs/tutorials/README.md) and [architecture](docs/architecture/README.md) for the delivered subsets.

- **Kotlin-Inspired Syntax & Expressiveness**
  The Guide defines expression-oriented syntax, local type inference, first-class functions, lambdas, and `when` pattern matching. Native callable and matching support is limited to documented forms.
- **Deterministic Ownership Management (No Tracing GC)**
  Memory follows move semantics, single-owner tracking, and call-site loans. Zero overhead and performance equivalence are not accepted claims.
- **Fearless Borrowing Without Lifetime Annotations**
  `Borrow` and `Inout` use checked call-site loans. Supported direct named functions can return a borrow with one `from` source; callers can keep it with `borrow val` or pass it to a synchronous Borrow parameter within the implemented subset. This does not introduce storable reference types, user lifetime parameters, or general borrow transport across control flow. See the [tour notes](docs/tutorials/koven-tour.md#collections-and-borrow-results).
- **Dual-Track Deterministic Drop**
  Pure-memory MoveOnly values use ASAP drop at the earliest safe boundary. Types with deinit or recursively held resources use reverse lexical cleanup, without dropping early merely after their last use.
- **Structurally Derived Capabilities**
  The compiler derives capabilities such as `Copyable` and `Transferable`. The [thread and channel example](docs/tutorials/koven-tour.md#thread-channel) transfers a sender into a worker and joins the worker. A `value class` satisfies an [`Equatable` bound](docs/tutorials/koven-tour.md#equatable-bound) only if all its fields do.
- **First-Class Null Safety & Flow Typing**
  The Guide defines non-nullable defaults, explicit nullable types (`T?`), safe calls (`?.`), Elvis (`?:`), and control-flow-aware smart casts. The [numeric conversion example](docs/tutorials/koven-tour.md#numbers-and-text) uses `?:` to handle an invalid code point. See the [native support notes](docs/architecture/ssa-codegen-runtime.md) for supported combinations.
- **Algebraic Data Types & Expressive Class Family**
  `value class` for flat value layouts; `class` for heap-allocated exclusive reference types; and `enum class` for typed algebraic data types (ADTs) with variant payloads.
- **Explicit Error Handling**
  No hidden exception unwinding or `try`/`catch` overhead. The Guide defines `Result<T, E>` and postfix `?` propagation for recoverable errors. `Result`, `Ok` and `Err` are built-in names in both single-file and project entries, and postfix `?` has native support; `Pair`/`to` type-check, with native support limited to documented combinations. Unrecoverable invariant violations trigger an immediate `error(...)` abort.
- **Native LLVM Compilation**
  Emits verified LLVM IR and native executables for AArch64 macOS (Mach-O) and x86_64 Linux with glibc (ELF64).
- **First-Class Developer Tooling**
  Includes the `kovenc` CLI orchestrator, a standard Language Server Protocol (`lang-lsp`) implementation, a non-destructive code formatter, and editor support for Tree-sitter and TextMate.

---

## 🔍 Language Tour

Executable sources and complete CLI output contracts live in the [current Koven tour](docs/tutorials/koven-tour.md). The [example inventory](docs/tutorials/examples.json) defines runtime and diagnostic cases. The [tutorial index](docs/tutorials/README.md) records CI selection and links to execution evidence.

| Topic | Canonical source examples |
|---|---|
| Hello, functions, branches, constants | [hello](docs/tutorials/koven-tour.md#hello), [function](docs/tutorials/koven-tour.md#function), [branch](docs/tutorials/koven-tour.md#branch), [constant](docs/tutorials/koven-tour.md#constant) |
| String.clone and automatic borrowing | [strings](docs/tutorials/koven-tour.md#strings), [borrowing](docs/tutorials/koven-tour.md#borrowing) |
| Collections, borrow results, and range boundaries | [current capability notes](docs/tutorials/koven-tour.md#collections-and-borrow-results) |
| Map-based argument word counts | [argv-word-frequency](docs/tutorials/koven-tour.md#argv-word-frequency) |
| Sequential iteration, root replace/swap, resource deinit | [iteration](docs/tutorials/koven-tour.md#iteration), [root-replace-swap](docs/tutorials/koven-tour.md#root-replace-swap), [deinit](docs/tutorials/koven-tour.md#deinit) |
| Program arguments and multi-file projects | [arguments](docs/tutorials/koven-tour.md#arguments), [cross-file](docs/tutorials/koven-tour.md#cross-file)  [parameter-report](docs/tutorials/koven-tour.md#parameter-report) |
| Numeric literals, cleanup, and iteration exits | [numbers-bitwise](docs/tutorials/koven-tour.md#numbers-bitwise), [scope-cleanup](docs/tutorials/koven-tour.md#scope-cleanup), [unit-loop-cleanup](docs/tutorials/koven-tour.md#unit-loop-cleanup) |
| Numbers, Char code points, and byte-level text queries | [numbers-and-text](docs/tutorials/koven-tour.md#numbers-and-text) |
| Safe calls, file IO, and threads with channels | [safe-call](docs/tutorials/koven-tour.md#safe-call), [file-io](docs/tutorials/koven-tour.md#file-io), [thread-channel](docs/tutorials/koven-tour.md#thread-channel) |
| Mutable place and iteration loan diagnostics | [reject-immutable-place](docs/tutorials/koven-tour.md#reject-immutable-place), [reject-iteration-move](docs/tutorials/koven-tour.md#reject-iteration-move) |

Declarations use `own param: T` for ownership transfer, default or `borrow param: T` for shared loans, and `inout param: T` for mutable loans. Mutable place arguments use `&place`; shared arguments have no call-site Borrow marker. Class families, nullable values, and Result are specified in the [Guide](docs/guide/README.md), while native representations and unsupported combinations are recorded in [Architecture](docs/architecture/README.md). The word-frequency example traverses the argument array twice and uses Map `get`/`put`/`remove`; it does not iterate a Map. Guide v0.53 specifies the same `koven.algorithms` source loading and explicit import rules for single-file and project modes. Pipeline migration and implementation gaps are tracked in [SPEC-0341](docs/specs/active/0341-shared-lowering-core.md); specification activation does not mark that migration complete. Map borrowed iteration has a bounded single/unit backend subset: tested parameter, temporary, local and alias sources; actual argument/callable births; finite control flow, replacement epochs, nested providers, and post-loop owner return, move or mutation. The [source and exit matrix](docs/architecture/map-borrowed-iteration.md) records exact tested combinations and separate call/ABI prerequisites. These backend regressions add no public CLI tour contract; Field/Inout native sources remain deferred by the Guide. Import `koven.algorithms.*` to use `map` on lists, arrays, mutable lists and views. See the [callback limits](docs/tutorials/known-limitations.md) before modifying captured variables. Text operations are documented in `koven.text` (`split`/`lines`, `startsWith`/`indexOfBytes` and others, see [numbers-and-text](docs/tutorials/koven-tour.md#numbers-and-text)).

---

## 🏗 Compiler Architecture

The Koven repository is structured as a Cargo workspace with strict unidirectional layering:

```text
.ko Source
   │
   ▼
[ crates/lang-frontend ]
   │  - Lexer & Parser / AST
   │  - Name Resolution & Scope Indexing
   │  - Type Checking & Generics
   │  - Deterministic Ownership & Borrow Checker
   │  - Formatter & Structured Diagnostics
   ▼
[ crates/lang-codegen ]
   │  - Owner-Aware Typed SSA
   │  - SSA Verifier & Frontend Lowering
   │  - LLVM IR Generation (Inkwell)
   │  - Object File Emission (.o)
   ▼
[ crates/lang-cli ] (kovenc)
   │  - Project Manifest & Source Set Discovery
   │  - Native Linker Integration
   │  - Process Execution & Terminal Diagnostics
   ▼
Native Executable
```

### Workspace Crates

| Crate | Path | Responsibility |
|---|---|---|
| `lang-frontend` | [`crates/lang-frontend/`](crates/lang-frontend/) | Source/Span, Lexer, AST, name/type analysis, ownership checking, diagnostics, code formatter. Free of LLVM dependencies. |
| `lang-frontend-kernel` | [`crates/lang-frontend-kernel/`](crates/lang-frontend-kernel/) | Zero-dependency pure ownership decision kernel called by `lang-frontend` in shadow mode ([ADR-0048](docs/adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md)). |
| `lang-codegen` | [`crates/lang-codegen/`](crates/lang-codegen/) | Typed SSA representation, verification, LLVM IR translation, object file emission. |
| `lang-codegen-kernel` | [`crates/lang-codegen-kernel/`](crates/lang-codegen-kernel/) | Zero-LLVM pure algorithm kernel for codegen shared with F6 proofs. |
| `lang-cli` | [`crates/lang-cli/`](crates/lang-cli/) | The `kovenc` driver: build/run pipeline, project discovery, linking, and CLI/JSON diagnostic rendering. |
| `lang-cli-kernel` | [`crates/lang-cli-kernel/`](crates/lang-cli-kernel/) | Zero-LLVM, zero-external-dependency pure algorithm kernel shared by CLI and F6 proofs. |
| `lang-lsp` | [`crates/lang-lsp/`](crates/lang-lsp/) | Language Server Protocol server (stdio, single-file & multi-file compilation-unit snapshots). |
| `lang-std` | [`crates/lang-std/`](crates/lang-std/) | Koven standard library sources (`koven/**/*.ko`) and bootstrap prelude. |

---

## 🛠 Tooling & CLI Usage

Koven provides the `kovenc` command-line tool for compiling, running, and formatting Koven code.

### 1. Compile a Single File

Compile a standalone `.ko` source file directly to a native executable:

```bash
kovenc build main.ko -o my_app
```

Optionally specify a custom entry function:

```bash
kovenc build main.ko --entry bootstrapHello -o my_app
```

### 2. Run Directly

Compile and execute in one step:

```bash
kovenc run main.ko
kovenc run main.ko --entry customEntry -- arg1 arg2
```

### 3. Multi-File Projects

Build or run structured multi-file projects using `project.toml`:

```bash
kovenc build --project project.toml --entry my_package.main -o my_app
kovenc run --project project.toml --entry my_package.main
```

For Git or private registry dependencies, build both tools with `cargo build --locked -p lang-cli`.
Run `koven resolve --project project.toml` to create the project lock. Use `koven fetch --project project.toml`
to prepare an offline build. The [project driver](docs/architecture/project-driver.md) describes source declarations,
workspace selection and cache verification. The current Preview package ships only `kovenc`.

To run tests, add `test-roots = ["tests"]` to the existing `[project]` table in `project.toml`. Keep `tests/` separate from production source roots. Create `tests/math.ko` with a top-level function whose name starts with `test` followed by an uppercase ASCII letter or an underscore.

```koven
import koven.test.assertEquals

fun testAddition(): Unit {
    assertEquals(4, 2 + 2)
}
```

```bash
kovenc test --project project.toml --list
kovenc test --project project.toml
kovenc test --project project.toml --filter Addition
```

To test a single workspace member named `report`, run `kovenc test --workspace project.toml --member report`. Both forms load only production sources from local dependencies.

See the [log audit example](crates/lang-cli/tests/fixtures/kovenc-test/project.toml) and [test discovery and exit codes](docs/guide/13-program-runtime-standard-library.md#用户项目测试).

### 4. Check Without Building

Run every frontend check that `build` runs (names, types, ownership) without selecting an
entry or generating code. Exit status is 0 when clean, 1 with diagnostics, 2 on usage or
operational errors:

```bash
kovenc check main.ko
kovenc check --project project.toml
```

`kovenc --help` prints the full command summary.

### 5. Non-Destructive Code Formatter

Format source code to stdout or verify compliance:

```bash
kovenc format path/to/file.ko
kovenc format --check path/to/file.ko
```

### 6. IDE & Machine Diagnostics

For an edit/check loop, read frontend diagnostics as JSON Lines on stderr. Each record carries the source name and half-open UTF-8 byte ranges for the primary location and its labels.

```bash
kovenc --message-format=json check main.ko
kovenc --message-format=json check --project project.toml
```

Use `kovenc doc main.ko` to inspect the syntax of top-level function signatures. For cross-file definitions and references, pass the JSON object from `kovenc source-set --project project.toml` as `initializationOptions.koven.sourceSet` when starting a `lang-lsp` stdio session. After a dependency edit, refresh definitions and references and consume the latest diagnostics, including empty lists. The caller’s document version can stay unchanged. [Machine diagnostics](docs/adr/accepted/0014-versioned-machine-diagnostics.md) · [LSP source-set protocol](docs/adr/accepted/0021-lsp-explicit-source-set-protocol.md)

---

## 🚀 Getting Started

### Prerequisites

- **Rust**: The repository pins Rust 1.96.0 in `rust-toolchain.toml`; the manifest MSRV is also 1.96.0 (Rust 2024 edition).
- **Supported hosts**: AArch64 macOS (`aarch64-apple-darwin`) or x86_64 Linux with glibc (`x86_64-unknown-linux-gnu`). Compilation targets the host; there is no `--target` or cross-compilation support. Linux musl, Linux AArch64, Intel macOS, and Windows are not supported.
- **LLVM**: LLVM 21.1.x with matching development headers/libraries, `llvm-config`, and the host backend. The workspace uses Inkwell 0.11.0 with AArch64 and X86 target features. Set `LLVM_SYS_211_PREFIX` to the LLVM installation prefix; its shared libraries must be discoverable at build time and runtime.
- **System C toolchain**: macOS requires Xcode Command Line Tools and `/usr/bin/clang`; Linux requires `/usr/bin/cc`, glibc development files, and a working system linker. LLVM emits the object directly, then this C driver links it.
- **Native test tools**: Linux LLVM IR instrumentation tests require matching Clang 21, preferably at `LLVM_SYS_211_PREFIX/bin/clang` (otherwise `clang` on PATH). Linux DWARF tests use matching `llvm-dwarfdump`, also prefix-first with a PATH fallback. LLVM IR instrumentation on both hosts needs matching Clang 21; macOS debugging tests use `/usr/bin/lldb`. These tools are separate from the production link driver.

Point to an existing LLVM installation before building. On AArch64 macOS with Homebrew `llvm@21`:

```bash
export LLVM_SYS_211_PREFIX="$(brew --prefix llvm@21)"
"$LLVM_SYS_211_PREFIX/bin/llvm-config" --version
```

On Linux, use the prefix containing your LLVM 21.1.x `bin/llvm-config`; adjust this example to its actual installation path:

```bash
export LLVM_SYS_211_PREFIX=/usr/lib/llvm-21
"$LLVM_SYS_211_PREFIX/bin/llvm-config" --version
```

See the [native target decision](docs/adr/accepted/0026-linux-x86-64-native-host.md) for the support boundary and [testing guide](docs/development/testing.md#本机目标与工具前提) for platform-specific checks.

### Building Koven from Source

Clone the repository and build the workspace:

```bash
git clone https://github.com/Halckon/koven.git
cd koven
cargo build --locked --release
```

The compiler binary will be generated at `target/release/kovenc`.
Add this build directory to the current shell PATH to use the `kovenc` commands above; this does not install system-wide:

```bash
export PATH="$(pwd)/target/release:$PATH"
```

### Running the Prelude Smoke Test

Verify your setup by running the standard library hello bootstrap:

```bash
cargo run --locked -p lang-cli -- run crates/lang-std/koven/prelude.ko --entry bootstrapHello
```

Output:
```text
Hello, World!
```

---

## 📚 Documentation & Specifications

The repository contains comprehensive documentation organized under [`docs/`](docs/):

- [**Current executable tutorial**](docs/tutorials/README.md): Markdown source authority and real CLI contracts.
- [**Specs and evolution status**](docs/specs/README.md): Bounded contracts, archive relationships, and capability gaps.
- [**Language Specification (v0.105)**](docs/guide/README.md): The normative source of truth for Koven syntax, semantics, type rules, and ownership mechanics.
- [**Compiler Architecture**](docs/architecture/README.md): Detailed snapshots of the compilation pipeline, typed SSA design, and codegen.
- [**Development & Testing Guide**](docs/development/README.md): Guidelines for testing, layered verification, and code invariants.
- [**Architecture Decision Records (ADRs)**](docs/adr/README.md): Records of long-term architectural designs and technical rationales.

---

## 📄 License

Koven is distributed under the terms of both the MIT license and the Apache License (Version 2.0).

See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE) for details.
