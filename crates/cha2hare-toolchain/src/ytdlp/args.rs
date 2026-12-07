use super::{ChatLog, Download, Options};

/// why: 参数顺序与固定开关集中在一处，升级yt-dlp时只改这里并用下面的快照测试确认。
pub fn build(request: &Download) -> Vec<String> {
    let mut args = base(&request.options);
    if let Some(format) = request.format.as_deref() {
        args.push(String::from("-f"));
        args.push(format.to_owned());
    }
    if let Some(ffmpeg) = request.ffmpeg.as_deref() {
        args.push(String::from("--ffmpeg-location"));
        args.push(ffmpeg.display().to_string());
    }
    args.push(String::from("-o"));
    args.push(request.output.display().to_string());
    args.extend(tail(&request.url));
    args
}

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
    use super::{build, chat, probe};
    use crate::ytdlp::{ChatLog, Download, Options};
    use std::path::PathBuf;

    fn base() -> Download {
        Download::new("https://example.com/v", PathBuf::from("out.mp4"))
    }

    fn position(args: &[String], needle: &str) -> usize {
        args.iter().position(|arg| arg == needle).unwrap()
    }

    fn empty() -> Options {
        Options::default()
    }

    #[test]
    fn keeps_every_flag_before_the_url_separator() {
        let args = build(&base());
        assert_eq!(position(&args, "--"), args.len() - 2);
        assert_eq!(
            args.last().map(String::as_str),
            Some("https://example.com/v")
        );
    }

    #[test]
    fn places_the_output_template_ahead_of_the_separator() {
        let args = build(&base());
        let output = position(&args, "-o");
        assert!(output < position(&args, "--"));
        assert_eq!(args[output + 1], "out.mp4");
    }

    #[test]
    fn omits_optional_flags_by_default() {
        let args = build(&base());
        for flag in ["-f", "--js-runtimes", "--ffmpeg-location", "--cookies"] {
            assert!(!args.iter().any(|arg| arg == flag), "{flag}");
        }
    }

    #[test]
    fn passes_runtime_ffmpeg_and_cookies_when_configured() {
        let mut request = base();
        request.ffmpeg = Some(PathBuf::from("/opt/bin/ffmpeg"));
        request.options = Options {
            js_runtime: Some(String::from("node")),
            cookies: Some(PathBuf::from("/tmp/cookies.txt")),
            cookies_from_browser: Some(String::from("firefox")),
        };
        let args = build(&request);
        let runtime = position(&args, "--js-runtimes");
        assert_eq!(args[runtime + 1], "node");
        let location = position(&args, "--ffmpeg-location");
        assert_eq!(args[location + 1], "/opt/bin/ffmpeg");
        let cookies = position(&args, "--cookies");
        assert_eq!(args[cookies + 1], "/tmp/cookies.txt");
        let browser = position(&args, "--cookies-from-browser");
        assert_eq!(args[browser + 1], "firefox");
    }

    #[test]
    fn omits_the_browser_source_when_only_a_cookie_file_is_given() {
        let mut request = base();
        request.options = Options {
            js_runtime: None,
            cookies: Some(PathBuf::from("/tmp/cookies.txt")),
            cookies_from_browser: None,
        };
        let args = build(&request);
        assert!(!args.iter().any(|arg| arg == "--cookies-from-browser"));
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
