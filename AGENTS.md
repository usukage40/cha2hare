# 工程约束

虚拟 workspace，成员在 `crates/` 与 `tools/`。代码规范由 `Cargo.toml` 的 `[workspace.lints]` 强制，所有成员共用一份。以下须全绿：

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets
cargo test --workspace
```

没有 `default-members`，裸 `cargo test` 与 `cargo clippy` 已覆盖全部成员；`cargo run` 有歧义，须用 `-p` 或 `--bin` 点名。

## 分层

- `cha2hare-core`：消息解析、文本度量、轨道布局。依赖只有 `fontdue`、`serde`、`serde_json`，不碰 `image`、`ffmpeg`、`clap`。
- `cha2hare-toolchain`：外部可执行文件的定位、探测、安装与调用，覆盖 ffmpeg、ffprobe、yt-dlp、node。只依赖 std 与 `dirs`/`serde`，不依赖 core 与 render。下载安装能力在 `install` feature 后面，默认关闭。
- `cha2hare-render`：合成帧、`Job` 入口。依赖 core、toolchain 与 `image`，自己不再拼 ffmpeg 命令行。
- `cha2hare-cli`：参数解析与 `main`。依赖 core、render、toolchain 与 `clap`。
- `cha2hare-gui`：图形界面与 `main`。依赖 gpui，不碰 render 的 `image` 与 ffmpeg；界面要展示聊天数据时再加 core。gpui 固定到 git commit，拉取依赖需要网络。
- `tools/comment_lint`：注释规范检查器，不算产品 crate。

进度等副作用经回调外传，渲染层不直接写 stdout。

工具查找顺序固定为：显式路径 → 托管目录（`<data>/cha2hare/tools/<tool>/.current` 指向的版本目录）→ `PATH`。托管目录可用 `CHA2HARE_TOOLS_DIR` 覆盖。安装是显式动作，只有传 `--install-tools` 才下载。

## 注释

默认不写注释。只有踩过坑、或代码容易引起歧义的地方才写，由 `tools/comment_lint` 强制。

- 只有两种用途：记录为什么这样做（`why:`），以及说明 unsafe 的安全性约定（`SAFETY:`）。
- 前缀只认 `why:`、`WHY:`、`SAFETY:` 三种，必须带冒号，其余写法一律不合规。
- 规则对文档注释与普通注释一视同仁：`///` 与 `//!` 的块首行同样要带上述前缀。
- 普通单行注释 `//` 一个块只能写一行，连续两行及以上不合规。
- 文档注释块内首行带前缀后，后续行可正常续写，不受行数限制。
- 文档注释仍只能写在导出符号上，且不得写在函数体内。

复述符号名、复述签名、翻译标识符的注释一律删除：这类信息从代码本身就能读到。项目当前没有 unsafe，`SAFETY:` 暂无用武之地。

检查命令：

```sh
cargo run --quiet -p comment-lint -- .
```

## 模块与导入

`mod_module_files` 为 `forbid`，无法局部豁免。子模块写成 `src/foo.rs` 与 `src/foo/` 并置，不新建 `src/foo/mod.rs`。不写 `extern crate`，同路径导入合并成 `use std::collections::{BTreeMap, HashMap};` 一行，禁用 `use foo::*`。

## 错误处理

`unwrap_used`、`expect_used` 在非测试代码中是 `deny`，用 `?`、`ok_or_else` 或 `let ... else` 传播；测试经 crate 级 `cfg_attr(test, allow(.., reason = ".."))` 豁免。必须 `expect` 时，`reason` 写出此处为何不可能失败，而非 should not fail。

`thiserror` / `anyhow` 尚未引入。新增前先确认标准库手写错误类型是否够用；一旦引入，优先用它们替代手写 `Display` + `Error` + `From` 样板。

## 控制流与表达式

`needless_return`、`collapsible_if`、`collapsible_else_if`、`match_like_matches_macro`、`manual_let_else` 均为 `deny`。尾部表达式省 `return` 与分号；布尔判断用 `matches!`；嵌套 `if let` 用 `let ... else` 提前返回拉平主路径。

## 借用与所有权

`needless_lifetimes`、`needless_pass_by_value`、`needless_borrow`、`ptr_arg`、`redundant_clone`、`unnecessary_to_owned` 均为 `deny`。生命周期能省略就省略；只读入参用 `&str` / `&[T]` / `impl AsRef<str>`；遇到借用报错先理清所有权，不要用 `.clone()` 掩盖。

## 格式化与遍历

`uninlined_format_args`、`to_string_in_format_args`、`needless_range_loop` 均为 `deny`。写 `format!("{x}")`；遍历用 `iter` / `iter_mut` / `enumerate`，不要用下标循环。

## 类型与豁免

`type_complexity`、`wildcard_imports` 均为 `deny`。嵌套泛型过长时用类型别名或 `impl Trait` 收敛。`allow_attributes_without_reason` 要求每个 `allow` 写明 `reason = "..."`；另 `[lints.rust] unused = "deny"` 拦截未使用的函数、导入与死代码。
