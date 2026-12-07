//! why: 用clap builder而非derive，derive宏会迫使主crate放宽lint。
use cha2hare_backend::fetch::{self, Live, Pending, Request};
use cha2hare_backend::tools as backend_tools;
use cha2hare_backend::{Error, Result};
use cha2hare_toolchain::ytdlp::Options;
use cha2hare_toolchain::{InstallPolicy, Spec, Tool, Toolchain};
use clap::{Arg, ArgMatches, Command};
use std::path::{Path, PathBuf};

pub fn command() -> Command {
    Command::new("cha2hare")
        .version(env!("CARGO_PKG_VERSION"))
        .about("把直播聊天记录抓成本地弹幕文件")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("chat")
                .about("检查直播是否已结束，抓取聊天回放并转换为danmaku.jsonl")
                .args(tool_args().iter())
                .arg(
                    Arg::new("url")
                        .value_name("url")
                        .required(true)
                        .help("直播回放地址"),
                )
                .arg(path_arg("output").help("输出的danmaku.jsonl路径"))
                .arg(
                    optional_arg("dir")
                        .long("dir")
                        .help("原始聊天记录与表情的存放目录，缺省取输出文件所在目录"),
                )
                .arg(
                    Arg::new("js-runtime")
                        .long("js-runtime")
                        .value_name("RUNTIME")
                        .help("传给yt-dlp的--js-runtimes，如node或deno"),
                )
                .arg(optional_arg("cookies").help("yt-dlp的cookie文件，会员或私享直播需要"))
                .arg(
                    Arg::new("cookies-from-browser")
                        .long("cookies-from-browser")
                        .value_name("BROWSER")
                        .help(
                            "直接读浏览器登录态，如firefox或chrome:Profile 1，省去导出cookie文件",
                        ),
                )
                .arg(
                    Arg::new("check")
                        .long("check")
                        .action(clap::ArgAction::SetTrue)
                        .help("只打印直播状态与时长，不下载"),
                )
                .arg(
                    Arg::new("quiet")
                        .long("quiet")
                        .action(clap::ArgAction::SetTrue)
                        .help("不打印下载进度"),
                )
                .arg(install_tools_arg()),
        )
}

fn tool_args() -> Vec<Arg> {
    vec![
        optional_arg("yt-dlp").help("yt-dlp可执行文件路径，缺省先找托管目录再查PATH"),
        optional_arg("ffmpeg").help("ffmpeg可执行文件路径，下载合并时交给yt-dlp"),
    ]
}

// why: 安装会下载上百MB，做成显式开关，默认不动用户磁盘。
fn install_tools_arg() -> Arg {
    Arg::new("install-tools")
        .long("install-tools")
        .action(clap::ArgAction::SetTrue)
        .help("缺失工具时下载到用户数据目录，需要网络")
}

fn path_arg(name: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name(name)
        .required(true)
        .value_parser(clap::value_parser!(PathBuf))
}

fn optional_arg(name: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name(name)
        .value_parser(clap::value_parser!(PathBuf))
}

pub fn run() -> std::result::Result<(), Failure> {
    let matches = command().get_matches();
    match matches.subcommand() {
        Some(("chat", args)) => run_chat(args),
        _ => Ok(()),
    }
}

// why: 登录类失败不再透出yt-dlp的英文原文，只给一句结论加一条可直接粘贴的命令。
fn guided(error: Error, url: &str, cookies: Option<&Path>, browser: Option<&str>) -> Failure {
    match &error {
        Error::Tool(cha2hare_toolchain::Error::SignIn { .. }) => Failure::Cookie {
            command: cookie_command(url, cookies, browser),
            error,
        },
        Error::Tool(cha2hare_toolchain::Error::Challenge { .. }) => {
            let hint = challenge_guide();
            Failure::Guided { error, hint }
        }
        _ => Failure::Backend(error),
    }
}

// why: 浏览器来源优先于文件，用户已经指定过哪个就用哪个，指定过仍失败则原样重试。
fn cookie_command(url: &str, cookies: Option<&Path>, browser: Option<&str>) -> String {
    let source = match (browser, cookies) {
        (Some(browser), _) => format!("--cookies-from-browser {browser}"),
        (None, Some(cookies)) => format!("--cookies {}", cookies.display()),
        (None, None) => String::from("--cookies-from-browser firefox"),
    };
    format!("cha2hare chat {url} --output <路径> {source}")
}

// why: 挑战失败与cookie无关，指错方向会让人白折腾，只说升级与运行时两条。
fn challenge_guide() -> String {
    String::from(
        "先升级yt-dlp到最新版：\n  yt-dlp -U\n仍失败时装一个JS运行时，如 brew install deno，再加 --js-runtime deno 重试",
    )
}

// why: 登录指引要跟着错误一起走到进程出口，才能与错误同一行输出并共用退出码。
#[derive(Debug)]
pub enum Failure {
    Backend(Error),
    Cookie { error: Error, command: String },
    Guided { error: Error, hint: String },
}

impl Failure {
    pub fn error(&self) -> &Error {
        match self {
            Self::Backend(error) | Self::Cookie { error, .. } | Self::Guided { error, .. } => error,
        }
    }

    /// why: 登录类失败的结论由前端固定给一句，不把yt-dlp的英文原文透给用户。
    pub fn headline(&self) -> String {
        match self {
            Self::Cookie { .. } => {
                String::from("Chat 下载失败，请尝试从登录过的浏览器中读取 Cookie：")
            }
            _ => format!("错误: {}", self.error()),
        }
    }

    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::Backend(_) => None,
            Self::Cookie { command, .. } => Some(command),
            Self::Guided { hint, .. } => Some(hint),
        }
    }

    pub fn code(&self) -> u8 {
        self.error().code()
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Backend(error)
    }
}

// why: 抓取是一次性的联网动作，先把工具与缓存解析好，再走判定、确认、下载三步。
fn run_chat(args: &ArgMatches) -> std::result::Result<(), Failure> {
    let url = args
        .get_one::<String>("url")
        .map(String::as_str)
        .unwrap_or_default();
    let output = path(args, "output");
    let dir = args
        .get_one::<PathBuf>("dir")
        .cloned()
        .or_else(|| {
            output
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf)
        })
        .unwrap_or_else(|| PathBuf::from("."));
    let options = options(args);
    let cookies = options.cookies.clone();
    let browser = options.cookies_from_browser.clone();
    let tools = tools(args)?;
    warn_if_stale(&tools, args);
    let pending = fetch::inspect(&tools, url, &options)
        .map_err(|error| guided(error, url, cookies.as_deref(), browser.as_deref()))?;
    report_pending(&pending);
    if args.get_flag("check") {
        return Ok(());
    }
    if !matches!(pending.live, Live::WasLive) {
        return Err(Error::live(pending.status(), pending.live.complaint().to_owned()).into());
    }
    let request = Request {
        url: url.to_owned(),
        output,
        dir,
        options,
    };
    let cache = fetch::cache();
    let quiet = args.get_flag("quiet");
    let harvest = fetch::harvest(
        &tools,
        &cache,
        &fetch::http(),
        &pending,
        &request,
        &mut |run| {
            if !quiet {
                eprint!("\r  已下载 {:>7} 字节", run.written());
            }
        },
    )
    .map_err(|error| guided(error, url, cookies.as_deref(), browser.as_deref()))?;
    if !quiet {
        eprintln!();
    }
    println!("{}", summary(&harvest));
    Ok(())
}

// why: 过旧的yt-dlp会在联网后才炸出难懂的挑战失败，提前警示能省掉一轮抓瞎。
fn warn_if_stale(tools: &Toolchain, args: &ArgMatches) {
    if args.get_flag("quiet") {
        return;
    }
    let Ok(path) = tools.path(Tool::YtDlp) else {
        return;
    };
    let Ok(capability) = cha2hare_toolchain::Capability::inspect(path, Tool::YtDlp) else {
        return;
    };
    let Some(max_age) = backend_tools::requirement().max_age_days else {
        return;
    };
    let stale =
        cha2hare_toolchain::capability::freshness(&capability.version, path, Tool::YtDlp, max_age);
    if let Some(err) = stale {
        eprintln!("WARNING: {err}");
    }
}

// why: 判定结果要先让人看见再决定是否下载，状态用原词，时长与尺寸能直接拿去渲染。
fn report_pending(pending: &Pending) {
    let video = &pending.video;
    println!(
        "直播状态 {}（{}）",
        pending.status(),
        pending.live.complaint()
    );
    if !video.title.is_empty() {
        println!("标题 {}", video.title);
    }
    if let Some(duration) = video.duration {
        println!("时长 {duration:.1}s");
    }
    if let (Some(width), Some(height)) = (video.width, video.height) {
        println!("分辨率 {width}x{height}");
    }
}

// why: 一条结果行交代条数、表情数与落盘位置，脚本调用方不必再读文件。
fn summary(harvest: &fetch::Harvest) -> String {
    format!(
        "完成：{} 条消息，{} 个表情 → {}",
        harvest.messages,
        harvest.icons,
        harvest.danmaku.display()
    )
}

// why: ffprobe跟着ffmpeg走，显式指定ffmpeg时按同目录推导，与安装表里的布局一致。
fn tools(args: &ArgMatches) -> Result<Toolchain> {
    let spec = spec(args);
    if args.get_flag("install-tools") {
        let (chain, installed) = cha2hare_toolchain::install::ensure_with(
            &spec,
            &backend_tools::requirement(),
            &mut |_| {},
        )?;
        for entry in installed {
            eprintln!(
                "已安装 {} {} ({}): {}",
                entry.tool,
                entry.version,
                entry.license,
                entry.path.display()
            );
        }
        return Ok(chain);
    }
    Toolchain::resolve(&spec).map_err(Into::into)
}

fn spec(args: &ArgMatches) -> Spec {
    let mut spec = Spec::default().with_policy(InstallPolicy::Never);
    if let Some(path) = optional_path(args, "yt-dlp") {
        spec = spec.with_override(Tool::YtDlp, &path);
    }
    if let Some(path) = optional_path(args, "ffmpeg") {
        spec = spec.with_override(Tool::Ffmpeg, &path);
        if let Some(sibling) = path.parent().map(|dir| dir.join("ffprobe")) {
            spec = spec.with_override(Tool::Ffprobe, sibling);
        }
    }
    spec
}

// why: 登录态与运行时对探测和下载都生效，只在一处解析，避免两趟用上不同参数。
fn options(args: &ArgMatches) -> Options {
    Options {
        js_runtime: args.get_one::<String>("js-runtime").cloned(),
        cookies: optional_path(args, "cookies"),
        cookies_from_browser: args.get_one::<String>("cookies-from-browser").cloned(),
    }
}

fn path(args: &ArgMatches, name: &str) -> PathBuf {
    args.get_one::<PathBuf>(name).cloned().unwrap_or_default()
}

fn optional_path(args: &ArgMatches, name: &str) -> Option<PathBuf> {
    args.get_one::<PathBuf>(name).cloned()
}

#[cfg(test)]
mod tests {
    use super::{Failure, command, guided, options, spec};
    use cha2hare_backend::Error;
    use cha2hare_toolchain::{SignIn, Tool, Version};
    use std::path::{Path, PathBuf};

    fn chat() -> clap::Command {
        command()
    }

    #[test]
    fn requires_the_live_url_and_an_output_path() {
        let err = chat()
            .try_get_matches_from(["cha2hare", "chat"])
            .unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::MissingRequiredArgument);
    }

    #[test]
    fn accepts_the_url_and_an_output_path() {
        let matches = chat()
            .try_get_matches_from([
                "cha2hare",
                "chat",
                "https://example.invalid/live",
                "--output",
                "danmaku.jsonl",
            ])
            .unwrap();
        let (_, chat) = matches.subcommand().unwrap();
        assert_eq!(
            chat.get_one::<String>("url").map(String::as_str),
            Some("https://example.invalid/live")
        );
        assert_eq!(
            chat.get_one::<PathBuf>("output"),
            Some(&PathBuf::from("danmaku.jsonl"))
        );
    }

    #[test]
    fn parses_the_network_options() {
        let matches = chat()
            .try_get_matches_from([
                "cha2hare",
                "chat",
                "https://example.invalid/live",
                "--output",
                "danmaku.jsonl",
                "--js-runtime",
                "node",
                "--cookies",
                "/tmp/cookies.txt",
            ])
            .unwrap();
        let (_, chat) = matches.subcommand().unwrap();
        let options = options(chat);
        assert_eq!(options.js_runtime.as_deref(), Some("node"));
        assert_eq!(options.cookies, Some(PathBuf::from("/tmp/cookies.txt")));
    }

    #[test]
    fn keeps_an_explicit_yt_dlp_path() {
        let matches = chat()
            .try_get_matches_from([
                "cha2hare",
                "chat",
                "https://example.invalid/live",
                "--output",
                "danmaku.jsonl",
                "--yt-dlp",
                "/opt/bin/yt-dlp",
            ])
            .unwrap();
        let (_, chat) = matches.subcommand().unwrap();
        assert_eq!(
            spec(chat).overrides.get(&Tool::YtDlp),
            Some(&PathBuf::from("/opt/bin/yt-dlp"))
        );
    }

    #[test]
    fn check_flag_stops_before_downloading() {
        let matches = chat()
            .try_get_matches_from([
                "cha2hare",
                "chat",
                "https://example.invalid/live",
                "--output",
                "danmaku.jsonl",
                "--check",
            ])
            .unwrap();
        let (_, chat) = matches.subcommand().unwrap();
        assert!(chat.get_flag("check"));
    }

    #[test]
    fn version_is_reported_for_the_binary() {
        let version = Version::parse(env!("CARGO_PKG_VERSION")).expect("包版本应当可解析");
        assert_eq!(
            command().get_version().map(String::from),
            Some(version.to_string())
        );
    }

    fn sign_in(reason: SignIn) -> Error {
        Error::Tool(cha2hare_toolchain::Error::SignIn {
            tool: String::from("yt-dlp"),
            reason,
        })
    }

    const URL: &str = "https://www.youtube.com/watch?v=T0TaUuzlRJk";

    #[test]
    fn names_the_login_failure_without_the_raw_error_text() {
        let failure = guided(sign_in(SignIn::BotCheck), URL, None, None);
        assert_eq!(
            failure.headline(),
            "Chat 下载失败，请尝试从登录过的浏览器中读取 Cookie："
        );
        let headline = failure.headline();
        assert!(!headline.contains("bot"), "{headline}");
        assert!(!headline.contains("错误"), "{headline}");
    }

    #[test]
    fn offers_a_paste_ready_command_with_the_same_url() {
        let failure = guided(sign_in(SignIn::BotCheck), URL, None, None);
        let hint = failure.hint().unwrap();
        assert_eq!(
            hint,
            format!("cha2hare chat {URL} --output <路径> --cookies-from-browser firefox")
        );
    }

    #[test]
    fn reuses_the_browser_the_user_already_picked() {
        let failure = guided(
            sign_in(SignIn::BotCheck),
            URL,
            None,
            Some("firefox:default"),
        );
        assert!(
            failure
                .hint()
                .unwrap()
                .contains("--cookies-from-browser firefox:default")
        );
    }

    #[test]
    fn keeps_pointing_at_a_configured_cookie_file() {
        let failure = guided(
            sign_in(SignIn::BotCheck),
            URL,
            Some(Path::new("/tmp/mine.txt")),
            None,
        );
        assert!(failure.hint().unwrap().contains("--cookies /tmp/mine.txt"));
    }

    #[test]
    fn leaves_other_failures_with_the_original_error_line() {
        let failure = guided(Error::Usage(String::from("参数不对")), URL, None, None);
        assert_eq!(failure.headline(), "错误: 参数不对");
        assert!(failure.hint().is_none());
        assert_eq!(failure.code(), 2);
    }

    #[test]
    fn a_sign_in_failure_keeps_the_tool_error_code() {
        let failure = guided(sign_in(SignIn::BotCheck), URL, None, None);
        assert!(matches!(failure, Failure::Cookie { .. }));
        assert_eq!(failure.code(), 4);
    }

    #[test]
    fn accepts_the_browser_as_a_cookie_source() {
        let matches = chat()
            .try_get_matches_from([
                "cha2hare",
                "chat",
                "https://example.invalid/live",
                "--output",
                "danmaku.jsonl",
                "--cookies-from-browser",
                "firefox",
            ])
            .unwrap();
        let (_, chat) = matches.subcommand().unwrap();
        assert_eq!(
            options(chat).cookies_from_browser.as_deref(),
            Some("firefox")
        );
    }
}
