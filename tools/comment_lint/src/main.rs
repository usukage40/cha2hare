use ra_ap_syntax::ast::{self, AstNode};
use ra_ap_syntax::{AstToken, Edition, SourceFile, SyntaxKind, SyntaxNode, SyntaxToken, TextSize};
use std::collections::HashMap;

mod credentials;
mod files;
mod items;
mod judge;

use files::sources;
use items::{CommentEntry, Kind};

const ALLOWED_COMMENT_PREFIXES: [&str; 3] = ["why", "WHY", "SAFETY"];

const PREFIX_REASON: &str = "普通注释只允许 `why`、`WHY` 或 `SAFETY` 前缀后接冒号";

const CONSECUTIVE_REASON: &str = "普通注释只能写一行，不能连续多行";

const DOC_PREFIX_REASON: &str = "文档注释块首行只允许 `why:`、`WHY:` 或 `SAFETY:` 前缀";

const DOC_IN_BODY_REASON: &str = "文档注释不能写在函数体内";

const DOC_ON_PRIVATE_REASON: &str = "文档注释只能写在 pub 符号上";

const JSON_FLAG: &str = "--json";

const QUALITY_FLAG: &str = "--check-quality";

const QUALITY_THRESHOLD: f64 = 0.5;

const MAX_SIBLING_CHARS: usize = 1500;

const MAX_SIBLINGS: usize = 4;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match run(&argv) {
        Ok(code) => std::process::exit(code),
        Err(message) => {
            eprintln!("error: {message}");
            std::process::exit(2);
        }
    }
}

fn run(argv: &[String]) -> Result<i32, String> {
    if argv.iter().any(|arg| arg == "-h" || arg == "--help") {
        print!("{USAGE}");
        return Ok(0);
    }
    let dump = argv.iter().any(|arg| arg == JSON_FLAG);
    let quality = argv.iter().any(|arg| arg == QUALITY_FLAG);
    if let Some(unknown) = argv
        .iter()
        .find(|arg| arg.starts_with('-') && ![JSON_FLAG, QUALITY_FLAG].contains(&arg.as_str()))
    {
        return Err(format!("未知参数 {unknown}"));
    }

    let roots: Vec<std::path::PathBuf> = argv
        .iter()
        .filter(|arg| !arg.starts_with('-'))
        .map(std::path::PathBuf::from)
        .collect();
    let roots = if roots.is_empty() {
        vec![std::path::PathBuf::from(".")]
    } else {
        roots
    };

    if dump {
        return dump_entries(&roots);
    }
    if quality {
        return check_quality(&roots);
    }
    check_roots(&roots)
}

fn check_quality(roots: &[std::path::PathBuf]) -> Result<i32, String> {
    let key = judge::resolve_key()?;
    let agent = judge::agent();
    let paths = sources(roots)?;
    let mut checked = 0;
    let mut tokens = 0;
    let mut doubtful = Vec::new();
    for path in &paths {
        let file = path.display().to_string();
        let text =
            std::fs::read_to_string(path).map_err(|error| format!("无法读取 {file}: {error}"))?;
        let entries = items::collect(&text, &file);
        if entries.is_empty() {
            continue;
        }
        let siblings = sibling_sources(path, &entries);
        let request = judge::Request {
            file: &file,
            source: &text,
            siblings: &siblings,
            entries: &entries,
        };
        let judged = judge::judge_file(&agent, &request, &key)?;
        checked += judged.verdicts.len();
        tokens += judged.input_tokens;
        doubtful.extend(
            judged
                .verdicts
                .into_iter()
                .filter(|verdict| verdict.confidence < QUALITY_THRESHOLD),
        );
    }
    if doubtful.is_empty() {
        println!("{checked} 条注释均与源码相符（输入 {tokens} token）");
        return Ok(0);
    }
    for verdict in &doubtful {
        eprintln!(
            "{}: 可疑 {:.2}  {}",
            verdict.origin, verdict.confidence, verdict.excerpt
        );
    }
    eprintln!(
        "error: {} 条注释与源码可能不符，共检查 {checked} 条（输入 {tokens} token）",
        doubtful.len()
    );
    Ok(1)
}

fn sibling_sources(target: &std::path::Path, entries: &[CommentEntry]) -> Vec<(String, String)> {
    if entries.iter().all(|entry| entry.kind != Kind::Module) {
        return Vec::new();
    }
    let Some(stem) = target.file_stem().and_then(|stem| stem.to_str()) else {
        return Vec::new();
    };
    let Some(directory) = target.parent() else {
        return Vec::new();
    };
    let module_dir = directory.join(stem);
    let mut siblings = Vec::new();
    if module_dir.is_dir() {
        collect_dir(&module_dir, &mut siblings);
    }
    siblings
}

fn collect_dir(directory: &std::path::Path, siblings: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_dir(&path, siblings);
            continue;
        }
        if path.extension().is_some_and(|ext| ext == "rs") {
            push_sibling(&path, siblings);
        }
    }
}

fn push_sibling(path: &std::path::Path, siblings: &mut Vec<(String, String)>) {
    if siblings.len() >= MAX_SIBLINGS {
        return;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let Ok(body) = std::fs::read_to_string(path) else {
        return;
    };
    siblings.push((name.to_owned(), truncate(&body)));
}

fn truncate(text: &str) -> String {
    text.chars().take(MAX_SIBLING_CHARS).collect()
}

fn gather(roots: &[std::path::PathBuf]) -> Result<Vec<items::CommentEntry>, String> {
    let mut entries = Vec::new();
    for path in sources(roots)? {
        entries.extend(items::collect_file(&path)?);
    }
    Ok(entries)
}

fn dump_entries(roots: &[std::path::PathBuf]) -> Result<i32, String> {
    println!("{}", items::to_json(&gather(roots)?)?);
    Ok(0)
}

fn check_roots(roots: &[std::path::PathBuf]) -> Result<i32, String> {
    let mut violations = Vec::new();
    for path in sources(roots)? {
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("无法读取 {}: {error}", path.display()))?;
        violations.extend(check(&text, &path.display().to_string()));
    }

    if violations.is_empty() {
        return Ok(0);
    }
    for violation in &violations {
        eprintln!("{violation}");
    }
    eprintln!("error: {} 处注释不合规", violations.len());
    Ok(1)
}

const USAGE: &str = "\
检查 Rust 源文件的注释，只放行带 `why:` / `WHY:` / `SAFETY:` 前缀的注释。

用法:
    comment-lint [路径...]
    comment-lint --json [路径...]
    comment-lint --check-quality [路径...]

路径可以是文件或目录，默认检查当前目录；`target`、`.git`、`node_modules` 会被跳过。
发现不合规注释时按 `文件:行:列` 逐条列出，并以退出码 1 结束。
加 `--json` 时改为输出每个注释块及其所属符号、签名与源码，不判定也不报错。
加 `--check-quality` 时调用 Jev 判定注释是否与源码相符，命中可疑项以退出码 1 结束。
密钥取自 `COMMANDCODE_API_KEY` 或 `CC2_API_KEY`，其次读 `~/.dsh/.credentials.yaml` 的 refs。
";

struct Violation {
    origin: String,
    line: usize,
    column: usize,
    reason: &'static str,
    excerpt: String,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            f,
            "{}:{}:{}: {}",
            self.origin, self.line, self.column, self.reason
        )?;
        write!(f, "  {}", self.excerpt)
    }
}

fn check(text: &str, origin: &str) -> Vec<Violation> {
    let parsed = SourceFile::parse(text, Edition::LATEST);
    let root = parsed.syntax_node();
    let owners = doc_owners(&root);

    let mut violations = Vec::new();
    let mut previous_ordinary: Option<usize> = None;
    let mut previous_doc: Option<usize> = None;
    for element in root.descendants_with_tokens() {
        let Some(token) = element.into_token() else {
            continue;
        };
        let Some(comment) = ast::Comment::cast(token.clone()) else {
            if token.kind() != SyntaxKind::WHITESPACE {
                previous_ordinary = None;
                previous_doc = None;
            }
            continue;
        };
        let position = position_of(text, token.text_range().start());
        let reason = if comment.is_doc() {
            let block_start = previous_doc != Some(position.0.saturating_sub(1));
            previous_doc = Some(position.0);
            doc_verdict(&comment, &token, &owners, block_start)
        } else {
            let consecutive = previous_ordinary == Some(position.0.saturating_sub(1));
            previous_ordinary = Some(position.0);
            ordinary_verdict(&token, consecutive)
        };
        let Some(reason) = reason else {
            continue;
        };
        violations.push(Violation {
            origin: origin.to_owned(),
            line: position.0,
            column: position.1,
            reason,
            excerpt: excerpt(&token),
        });
    }

    violations.sort_by_key(|violation| (violation.line, violation.column));
    violations
}

fn ordinary_verdict(token: &SyntaxToken, consecutive: bool) -> Option<&'static str> {
    let text = token.text();
    let body = text.strip_prefix("//").unwrap_or(text).trim_start();
    if !has_allowed_prefix(body) {
        return Some(PREFIX_REASON);
    }
    consecutive.then_some(CONSECUTIVE_REASON)
}

fn doc_verdict(
    comment: &ast::Comment,
    token: &SyntaxToken,
    owners: &HashMap<TextSize, SyntaxNode>,
    block_start: bool,
) -> Option<&'static str> {
    if block_start {
        let body = token
            .text()
            .trim_start_matches('/')
            .trim_start_matches('!')
            .trim_start();
        if !has_allowed_prefix(body) {
            return Some(DOC_PREFIX_REASON);
        }
    }
    if comment.is_inner() {
        return None;
    }
    let owner = owners.get(&token.text_range().start())?;
    if owner.kind() == SyntaxKind::STMT_LIST {
        return Some(DOC_IN_BODY_REASON);
    }
    (!exported(owner)).then_some(DOC_ON_PRIVATE_REASON)
}

fn has_allowed_prefix(body: &str) -> bool {
    ALLOWED_COMMENT_PREFIXES
        .iter()
        .any(|prefix| body.starts_with(&format!("{prefix}:")))
}

fn doc_owners(root: &SyntaxNode) -> HashMap<TextSize, SyntaxNode> {
    let mut owners = HashMap::new();
    for node in root.descendants() {
        for comment in ast::DocCommentIter::from_syntax_node(&node) {
            owners.insert(comment.syntax().text_range().start(), node.clone());
        }
    }
    owners
}

fn exported(node: &SyntaxNode) -> bool {
    match node.kind() {
        SyntaxKind::VARIANT => return enclosing_type(node).is_some_and(|owner| exported(&owner)),
        SyntaxKind::RECORD_FIELD | SyntaxKind::TUPLE_FIELD => {
            return match enclosing_type(node) {
                Some(owner) if owner.kind() == SyntaxKind::ENUM => exported(&owner),
                Some(owner) => exported(&owner) && has_pub(node),
                None => false,
            };
        }
        _ => {}
    }
    if has_pub(node) {
        return true;
    }
    match node.kind() {
        SyntaxKind::FN | SyntaxKind::CONST | SyntaxKind::STATIC | SyntaxKind::TYPE_ALIAS => {
            associated_owner(node).is_some_and(|owner| match owner.kind() {
                SyntaxKind::TRAIT => exported(&owner),
                SyntaxKind::IMPL => is_trait_impl(&owner),
                _ => false,
            })
        }
        _ => false,
    }
}

fn has_pub(node: &SyntaxNode) -> bool {
    node.children()
        .find_map(ast::Visibility::cast)
        .is_some_and(|visibility| matches!(visibility.kind(), ast::VisibilityKind::Pub))
}

fn enclosing_type(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.ancestors().skip(1).find(|ancestor| {
        matches!(
            ancestor.kind(),
            SyntaxKind::STRUCT | SyntaxKind::ENUM | SyntaxKind::UNION
        )
    })
}

fn associated_owner(node: &SyntaxNode) -> Option<SyntaxNode> {
    node.ancestors()
        .skip(1)
        .find(|ancestor| matches!(ancestor.kind(), SyntaxKind::TRAIT | SyntaxKind::IMPL))
}

fn is_trait_impl(node: &SyntaxNode) -> bool {
    ast::Impl::cast(node.clone()).is_some_and(|block| block.trait_().is_some())
}

fn position_of(text: &str, offset: TextSize) -> (usize, usize) {
    let start: usize = offset.into();
    let before = &text[..start];
    let line = before.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = before
        .rsplit_once('\n')
        .map_or(before.chars().count() + 1, |(_, tail)| {
            tail.chars().count() + 1
        });
    (line, column)
}

fn excerpt(token: &SyntaxToken) -> String {
    token
        .text()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::check;

    fn reasons(source: &str) -> Vec<&'static str> {
        check(source, "test.rs")
            .into_iter()
            .map(|violation| violation.reason)
            .collect()
    }

    #[test]
    fn accepts_exported_items() {
        let source = "\
//! why: 模块文档

/// why: 公开函数
pub fn a() {}

/// why: 公开结构体
pub struct S {
    /// why: 公开字段
    pub f: u8,
}

/// why: 公开枚举
pub enum E {
    /// why: 变体
    V,
}

/// why: 公开 trait
pub trait T {
    /// why: 方法
    fn m(&self);
}

impl T for u8 {
    /// why: trait impl
    fn m(&self) {}
}
";
        assert_eq!(reasons(source), Vec::<&str>::new());
    }

    #[test]
    fn rejects_docs_on_private_items() {
        let source = "\
/// why: 私有函数
fn a() {}

/// why: 私有结构体
struct S;

/// why: 私有常量
const C: u8 = 1;

/// why: 私有类型别名
type A = u8;
";
        assert_eq!(reasons(source), vec![crate::DOC_ON_PRIVATE_REASON; 4]);
    }

    #[test]
    fn rejects_docs_on_private_fields() {
        let source = "\
pub struct S {
    /// why: 私有字段
    b: u8,
}

struct P {
    /// why: 私有结构体的字段
    pub f: u8,
}
";
        assert_eq!(reasons(source), vec![crate::DOC_ON_PRIVATE_REASON; 2]);
    }

    #[test]
    fn accepts_docs_on_variant_fields() {
        let source = "\
pub enum E {
    V {
        /// why: 变体字段
        x: u8,
    },
}
";
        assert_eq!(reasons(source), Vec::<&str>::new());
    }

    #[test]
    fn rejects_docs_inside_function_body() {
        let source = "\
fn f() {
    /// why: 函数体内
    let x = 1;
    let _ = x;
}
";
        let found = check(source, "test.rs");
        assert_eq!(found.len(), 1);
        assert!(found[0].reason.contains("函数体内"));
    }

    #[test]
    fn rejects_docs_without_prefix() {
        let source = "\
/// 无前缀说明
pub fn a() {}

//! 无前缀模块
";
        assert_eq!(reasons(source), vec![crate::DOC_PREFIX_REASON; 2]);
    }

    #[test]
    fn checks_only_first_line_of_doc_block() {
        let source = "\
/// why: 首行带前缀
/// 后续行不必带前缀
pub fn a() {}
";
        assert_eq!(reasons(source), Vec::<&str>::new());
    }

    #[test]
    fn rejects_ordinary_comments_without_prefix() {
        let source = "\
// why: 允许
const A: u8 = 1;

// WHY: 允许
const B: u8 = 2;

// SAFETY: 允许
const C: u8 = 3;

// 普通注释
const D: u8 = 4;

/* 块注释 */
const E: u8 = 5;
";
        assert_eq!(reasons(source), vec![crate::PREFIX_REASON; 2]);
    }

    #[test]
    fn requires_colon_after_prefix() {
        let source = "\
// why 缺少冒号
// SAFETY 缺少冒号
// whys: 不算前缀
";
        assert_eq!(reasons(source), vec![crate::PREFIX_REASON; 3]);
    }

    #[test]
    fn rejects_consecutive_ordinary_comments() {
        let source = "\
// why: 第一行
// why: 第二行
";
        assert_eq!(reasons(source), vec![crate::CONSECUTIVE_REASON]);
    }

    #[test]
    fn accepts_separated_ordinary_comments() {
        let source = "\
// why: 第一处
const A: u8 = 1;

// why: 第二处
const B: u8 = 2;
";
        assert_eq!(reasons(source), Vec::<&str>::new());
    }

    #[test]
    fn does_not_treat_doc_lines_as_ordinary() {
        let source = "\
/// why: 文档
pub fn a() {}
";
        assert_eq!(reasons(source), Vec::<&str>::new());
    }

    #[test]
    fn treats_restricted_visibility_as_not_exported() {
        let source = "\
/// why: pub(crate)
pub(crate) fn a() {}

/// why: pub(super)
pub(super) fn b() {}
";
        assert_eq!(reasons(source), vec![crate::DOC_ON_PRIVATE_REASON; 2]);
    }

    #[test]
    fn accepts_inner_docs() {
        let source = "\
//! why: 模块文档

pub mod inner {
    //! why: 子模块文档
}
";
        assert_eq!(reasons(source), Vec::<&str>::new());
    }

    #[test]
    fn separates_consecutive_blocks_by_other_tokens() {
        let source = "\
// why: 第一处
const A: u8 = 1;
// why: 第二处
const B: u8 = 2;
";
        assert_eq!(reasons(source), Vec::<&str>::new());
    }
}
