use super::Download;

/// why: 参数顺序与固定开关集中在一处，升级yt-dlp时只改这里并用下面的快照测试确认。
pub fn build(request: &Download) -> Vec<String> {
    let mut args = vec![
        String::from("--no-playlist"),
        String::from("--no-progress"),
        String::from("--newline"),
        String::from("--no-part"),
    ];
    if let Some(format) = request.format.as_deref() {
        args.push(String::from("-f"));
        args.push(format.to_owned());
    }
    if let Some(runtime) = request.js_runtime.as_deref() {
        args.push(String::from("--js-runtimes"));
        args.push(runtime.to_owned());
    }
    if let Some(ffmpeg) = request.ffmpeg.as_deref() {
        args.push(String::from("--ffmpeg-location"));
        args.push(ffmpeg.display().to_string());
    }
    if let Some(cookies) = request.cookies.as_deref() {
        args.push(String::from("--cookies"));
        args.push(cookies.display().to_string());
    }
    args.push(String::from("--"));
    args.push(request.url.clone());
    args.push(String::from("-o"));
    args.push(request.output.display().to_string());
    args
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::ytdlp::Download;
    use std::path::PathBuf;

    fn base() -> Download {
        Download::new("https://example.com/v", PathBuf::from("out.mp4"))
    }

    #[test]
    fn keeps_url_before_output_and_separated_from_flags() {
        let args = build(&base());
        let separator = args.iter().position(|arg| arg == "--").unwrap();
        let url = args
            .iter()
            .position(|arg| arg == "https://example.com/v")
            .unwrap();
        assert!(separator < url);
        assert_eq!(args.last().map(String::as_str), Some("out.mp4"));
    }

    #[test]
    fn omits_optional_flags_by_default() {
        let args = build(&base());
        for flag in ["-f", "--js-runtimes", "--ffmpeg-location", "--cookies"] {
            assert!(!args.iter().any(|arg| arg == flag), "{flag}");
        }
    }

    #[test]
    fn passes_runtime_and_ffmpeg_when_configured() {
        let mut request = base();
        request.js_runtime = Some(String::from("node"));
        request.ffmpeg = Some(PathBuf::from("/opt/bin/ffmpeg"));
        let args = build(&request);
        let runtime = args.iter().position(|arg| arg == "--js-runtimes").unwrap();
        assert_eq!(args[runtime + 1], "node");
        let location = args
            .iter()
            .position(|arg| arg == "--ffmpeg-location")
            .unwrap();
        assert_eq!(args[location + 1], "/opt/bin/ffmpeg");
    }
}
