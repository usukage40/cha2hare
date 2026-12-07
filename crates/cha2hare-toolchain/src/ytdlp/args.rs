use super::{ChatLog, Options};

/// why: 聊天回放走字幕规则，只认live_chat这一种语言，录像本身不下载。
pub fn chat(request: &ChatLog) -> Vec<String> {
    let mut args = base(&request.options);
    args.extend([
        String::from("--skip-download"),
        String::from("--write-subs"),
        String::from("--sub-langs"),
        String::from("live_chat"),
        String::from("--sub-format"),
        String::from("json"),
    ]);
    args.push(String::from("-o"));
    args.push(request.template().display().to_string());
    args.extend(tail(&request.url));
    args
}

/// why: 判定直播状态只要元数据，投影只取自这一段，避免把整份info.json读进来。
pub fn probe(url: &str, options: &Options) -> Vec<String> {
    let mut args = base(options);
    args.extend([
        String::from("--skip-download"),
        String::from("--no-write-subs"),
        String::from("--no-write-auto-subs"),
        String::from("--print"),
        String::from(super::PROBE_TEMPLATE),
    ]);
    args.extend(tail(url));
    args
}

fn base(options: &Options) -> Vec<String> {
    let mut args = vec![
        String::from("--no-playlist"),
        String::from("--no-progress"),
        String::from("--newline"),
        String::from("--no-part"),
        String::from("--no-update"),
    ];
    if let Some(runtime) = options.js_runtime.as_deref() {
        args.push(String::from("--js-runtimes"));
        args.push(runtime.to_owned());
    }
    if let Some(cookies) = options.cookies.as_deref() {
        args.push(String::from("--cookies"));
        args.push(cookies.display().to_string());
    }
    if let Some(browser) = options.cookies_from_browser.as_deref() {
        args.push(String::from("--cookies-from-browser"));
        args.push(browser.to_owned());
    }
    args
}

// why: `--`之后的参数一律当URL，开关必须全部排在它前面，否则`-o`会被当成第二个视频地址。
fn tail(url: &str) -> Vec<String> {
    vec![String::from("--"), url.to_owned()]
}

#[cfg(test)]
mod tests {
    use super::{chat, probe};
    use crate::ytdlp::{ChatLog, Options};
    use std::path::PathBuf;

    fn position(args: &[String], needle: &str) -> usize {
        args.iter().position(|arg| arg == needle).unwrap()
    }

    fn empty() -> Options {
        Options::default()
    }

    #[test]
    fn downloads_only_the_live_chat_subtitle() {
        let request = ChatLog::new("https://example.com/live", PathBuf::from("/tmp/chat"));
        let args = chat(&request);
        for flag in ["--skip-download", "--write-subs"] {
            assert!(args.iter().any(|arg| arg == flag), "{flag}");
        }
        let langs = position(&args, "--sub-langs");
        assert_eq!(args[langs + 1], "live_chat");
        let output = position(&args, "-o");
        assert_eq!(args[output + 1], "/tmp/chat/chat");
        assert_eq!(position(&args, "--"), args.len() - 2);
    }

    #[test]
    fn probes_without_writing_any_subtitle() {
        let args = probe("https://example.com/live", &empty());
        for flag in ["--skip-download", "--no-write-subs", "--no-write-auto-subs"] {
            assert!(args.iter().any(|arg| arg == flag), "{flag}");
        }
        let print = position(&args, "--print");
        assert!(args[print + 1].contains("live_status"));
        assert_eq!(
            args.last().map(String::as_str),
            Some("https://example.com/live")
        );
    }
}
