//! why: 一次请求只放一条注释并保持英文状态，多问或中文标签都会把可疑项推回阈值以上。

use crate::items::CommentEntry;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Verdict {
    pub origin: String,
    pub confidence: f64,
    pub excerpt: String,
}

#[derive(Debug, Clone)]
pub struct FileVerdicts {
    pub verdicts: Vec<Verdict>,
    pub input_tokens: u64,
}

const ENDPOINT_ENV: &str = "COMMENT_LINT_JEV_ENDPOINT";

const MODEL_ENV: &str = "COMMENT_LINT_JEV_MODEL";

const KEY_ENV: &str = "COMMENT_LINT_JEV_KEY";

const INSTRUCTIONS: &str = "Is the doc comment factually accurate about the symbol and file shown? \
     Answer yes only if every claim it makes holds for this file.";

/// why: 判定后端完全由环境变量决定，命令行工具不绑定任何具体服务商。
#[derive(Debug, Clone)]
pub struct Target {
    pub endpoint: String,
    pub model: String,
    pub key: String,
}

/// why: 三个变量缺一不可，缺哪个就点名哪个，让人知道还要补什么。
pub fn target() -> Result<Target, String> {
    Ok(Target {
        endpoint: required(ENDPOINT_ENV)?,
        model: required(MODEL_ENV)?,
        key: required(KEY_ENV)?,
    })
}

fn required(name: &str) -> Result<String, String> {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => Ok(value.trim().to_owned()),
        _ => Err(format!(
            "未设置环境变量 {name}，`--check-quality` 需要 {ENDPOINT_ENV}、{MODEL_ENV} 与 {KEY_ENV}"
        )),
    }
}

pub fn judge_file(
    agent: &ureq::Agent,
    request: &Request<'_>,
    target: &Target,
) -> Result<FileVerdicts, String> {
    let mut verdicts = Vec::with_capacity(request.entries.len());
    let mut input_tokens = 0;
    for entry in request.entries {
        let state = build_state(request, entry);
        let payload = json!({
            "model": target.model,
            "state": state,
            "questions": {"q": {"type": "noul", "instructions": INSTRUCTIONS}},
        });
        let reply: Reply = agent
            .post(&target.endpoint)
            .header("Authorization", &format!("Bearer {}", target.key))
            .header("Content-Type", "application/json")
            .header("User-Agent", "comment-lint/0.1")
            .send_json(&payload)
            .map_err(|error| format!("Jev 请求失败: {error}"))?
            .body_mut()
            .read_json()
            .map_err(|error| format!("Jev 响应无法解析: {error}"))?;
        let answer = reply
            .answers
            .get("q")
            .ok_or_else(|| String::from("Jev 响应缺少答案"))?;
        input_tokens += reply.usage.input_tokens;
        verdicts.push(Verdict {
            origin: format!("{}:{}", request.file, entry.line),
            confidence: answer.noul,
            excerpt: entry.text.lines().next().unwrap_or_default().to_owned(),
        });
    }
    Ok(FileVerdicts {
        verdicts,
        input_tokens,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub file: &'a str,
    pub source: &'a str,
    pub siblings: &'a [(String, String)],
    pub entries: &'a [CommentEntry],
}

fn build_state(request: &Request<'_>, entry: &CommentEntry) -> String {
    let file = request.file;
    let mut state = format!(
        "File {file} (full source):\n\n```rust\n{}\n```\n\n",
        request.source
    );
    if !request.siblings.is_empty() {
        state.push_str("Other files in the same crate this file delegates to:\n\n");
        for (name, body) in request.siblings {
            state.push_str(&format!("--- {name} ---\n```rust\n{body}\n```\n\n"));
        }
    }
    state.push_str(&format!(
        "The doc comment under review is at line {}:\n\n  [{} `{}`]\n",
        entry.line,
        entry.kind.tag(),
        entry.symbol
    ));
    for line in entry.text.lines() {
        state.push_str(&format!("    {line}\n"));
    }
    state
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into()
}

#[derive(Debug, Deserialize)]
struct Reply {
    answers: HashMap<String, Answer>,
    usage: Usage,
}

#[derive(Debug, Deserialize)]
struct Answer {
    noul: f64,
}

#[derive(Debug, Deserialize)]
struct Usage {
    input_tokens: u64,
}
