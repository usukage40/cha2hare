use ra_ap_syntax::ast::{self, AstNode};
use ra_ap_syntax::{AstToken, Edition, SyntaxKind, SyntaxNode, TextSize};
use serde::Serialize;

const MAX_CODE_CHARS: usize = 2400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Module,
    Constant,
    Item,
    Function,
    Field,
}

impl Kind {
    /// why: 状态文本为英文，混入中文标签会明显降低判定质量。
    pub fn tag(self) -> &'static str {
        match self {
            Self::Module => "module",
            Self::Constant => "constant",
            Self::Item => "item",
            Self::Function => "function",
            Self::Field => "field",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CommentEntry {
    pub file: String,
    pub line: usize,
    pub text: String,
    pub lines: usize,
    pub kind: Kind,
    pub symbol: String,
    pub parent: String,
    pub signature: String,
    pub code: String,
    pub uses: usize,
    pub exported: bool,
}

pub fn collect(text: &str, file: &str) -> Vec<CommentEntry> {
    let root = ast::SourceFile::parse(text, Edition::LATEST).syntax_node();
    let mut entries = Vec::new();

    for node in root.descendants() {
        let Some(kind) = kind_of(node.kind()) else {
            continue;
        };
        let comments: Vec<_> = ast::DocCommentIter::from_syntax_node(&node).collect();
        if comments.is_empty() {
            continue;
        }
        let body: Vec<&str> = comments
            .iter()
            .filter_map(|comment| comment.doc_comment())
            .collect();
        let Some(first) = comments.first() else {
            continue;
        };
        let (line, _) = position_of(text, first.syntax().text_range().start());
        entries.push(CommentEntry {
            file: file.to_owned(),
            line,
            text: body.join("\n").trim().to_owned(),
            lines: body.len(),
            kind,
            symbol: symbol_of(&node, file),
            parent: parent_of(&node, file),
            signature: signature_of(&comments, &node, text),
            code: code_of(&node, text),
            uses: count_uses(&root, &node),
            exported: is_exported(&node),
        });
    }

    entries.sort_by_key(|entry| (entry.file.clone(), entry.line));
    entries
}

fn kind_of(kind: SyntaxKind) -> Option<Kind> {
    match kind {
        SyntaxKind::SOURCE_FILE | SyntaxKind::MODULE => Some(Kind::Module),
        SyntaxKind::CONST | SyntaxKind::STATIC => Some(Kind::Constant),
        SyntaxKind::STRUCT
        | SyntaxKind::ENUM
        | SyntaxKind::UNION
        | SyntaxKind::TRAIT
        | SyntaxKind::TYPE_ALIAS => Some(Kind::Item),
        SyntaxKind::FN => Some(Kind::Function),
        SyntaxKind::RECORD_FIELD | SyntaxKind::TUPLE_FIELD | SyntaxKind::VARIANT => {
            Some(Kind::Field)
        }
        _ => None,
    }
}

fn symbol_of(node: &SyntaxNode, file: &str) -> String {
    if matches!(node.kind(), SyntaxKind::SOURCE_FILE | SyntaxKind::MODULE) {
        return file
            .trim_end_matches(".rs")
            .rsplit('/')
            .next()
            .unwrap_or(file)
            .to_owned();
    }
    node.children()
        .find_map(ast::Name::cast)
        .map_or_else(String::new, |name| name.text().to_string())
}

fn code_of(node: &SyntaxNode, text: &str) -> String {
    let range = node.text_range();
    let snippet = text[usize::from(range.start())..usize::from(range.end())]
        .lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            !trimmed.starts_with("///") && !trimmed.starts_with("//!")
        })
        .collect::<Vec<_>>()
        .join("\n");
    snippet
        .chars()
        .take(MAX_CODE_CHARS)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn parent_of(node: &SyntaxNode, file: &str) -> String {
    enclosing_type(node).map_or_else(String::new, |owner| symbol_of(&owner, file))
}

fn signature_of(comments: &[ast::Comment], node: &SyntaxNode, text: &str) -> String {
    if matches!(node.kind(), SyntaxKind::SOURCE_FILE | SyntaxKind::MODULE) {
        return String::new();
    }
    let start = comments
        .last()
        .map(|comment| usize::from(comment.syntax().text_range().end()))
        .unwrap_or_else(|| usize::from(node.text_range().start()));
    let head = text[start..]
        .lines()
        .map(str::trim)
        .find(|line| {
            !line.is_empty()
                && !line.starts_with("///")
                && !line.starts_with("//!")
                && !line.starts_with("#[")
        })
        .unwrap_or_default();
    let spaced = head.split_whitespace().collect::<Vec<_>>().join(" ");
    spaced
        .split_once('{')
        .map_or(spaced.as_str(), |(signature, _)| signature)
        .trim_end_matches(';')
        .trim()
        .to_owned()
}

fn count_uses(root: &SyntaxNode, node: &SyntaxNode) -> usize {
    let Some(name) = node.children().find_map(ast::Name::cast) else {
        return 0;
    };
    let target = name.text().to_string();
    let range = node.text_range();
    root.descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| token.kind() == SyntaxKind::IDENT && token.text() == target)
        .filter(|token| !range.contains_range(token.text_range()))
        .count()
}

fn is_exported(node: &SyntaxNode) -> bool {
    if matches!(node.kind(), SyntaxKind::SOURCE_FILE | SyntaxKind::MODULE) {
        return true;
    }
    if is_pub(node) {
        return true;
    }
    match node.kind() {
        SyntaxKind::VARIANT => enclosing_type(node).is_some_and(|owner| is_exported(&owner)),
        SyntaxKind::RECORD_FIELD | SyntaxKind::TUPLE_FIELD => enclosing_type(node)
            .is_some_and(|owner| owner.kind() != SyntaxKind::ENUM && is_exported(&owner)),
        _ => false,
    }
}

fn is_pub(node: &SyntaxNode) -> bool {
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

pub fn to_json(entries: &[CommentEntry]) -> Result<String, String> {
    serde_json::to_string_pretty(entries).map_err(|error| format!("无法序列化注释条目: {error}"))
}

pub fn collect_file(path: &std::path::Path) -> Result<Vec<CommentEntry>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("无法读取 {}: {error}", path.display()))?;
    Ok(collect(&text, &short_path(path)))
}

fn short_path(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    text.strip_prefix("./").unwrap_or(&text).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{Kind, collect};

    #[test]
    fn pairs_each_doc_block_with_its_symbol() {
        let source = "\
/// why: 公开结构体。
pub struct S {
    /// why: 字段说明。
    pub f: u8,
}

/// why: 函数说明。
pub fn run(a: u8) -> u8 { a }
";
        let entries = collect(source, "test.rs");
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].symbol, "S");
        assert_eq!(entries[0].kind, Kind::Item);
        assert_eq!(entries[0].signature, "pub struct S");
        assert_eq!(entries[1].symbol, "f");
        assert_eq!(entries[1].parent, "S");
        assert_eq!(entries[1].kind, Kind::Field);
        assert_eq!(entries[2].kind, Kind::Function);
        assert_eq!(entries[2].signature, "pub fn run(a: u8) -> u8");
    }

    #[test]
    fn joins_multi_line_block_and_counts_lines() {
        let source = "//! why: 第一行。\n//!\n//! 第二行。\n";
        let entries = collect(source, "test.rs");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].lines, 3);
        assert!(entries[0].text.contains("第二行"));
    }

    #[test]
    fn code_snippet_excludes_doc_lines() {
        let source = "/// why: 说明。\npub const C: u8 = 1;\n";
        let entries = collect(source, "test.rs");
        assert_eq!(entries[0].signature, "pub const C: u8 = 1");
        assert!(!entries[0].code.contains("说明"));
    }

    #[test]
    fn counts_references_outside_the_item() {
        let source = "\
/// why: 被调用的函数。
fn target() {}

pub fn caller() {
    target();
}
";
        let entries = collect(source, "test.rs");
        assert_eq!(entries[0].uses, 1);
        assert!(!entries[0].exported);
    }
}
