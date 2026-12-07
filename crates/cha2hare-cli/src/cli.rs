//! why: 用clap builder而非derive，derive宏会迫使主crate放宽lint。
use cha2hare_backend::fetch::{self, Live, Pending, Request};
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

pub fn run() -> Result<()> {
    let matches = command().get_matches();
    match matches.subcommand() {
        Some(("chat", args)) => run_chat(args),
        _ => Ok(()),
    }
}

// why: 抓取是一次性的联网动作，先把工具与缓存解析好，再走判定、确认、下载三步。
fn run_chat(args: &ArgMatches) -> Result<()> {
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
    let tools = tools(args)?;
    let pending = fetch::inspect(&tools, url, &options)?;
    report_pending(&pending);
    if args.get_flag("check") {
        return Ok(());
    }
    if !matches!(pending.live, Live::WasLive) {
        return Err(Error::live(
            pending.status(),
            pending.live.complaint().to_owned(),
        ));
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
    )?;
    if !quiet {
        eprintln!();
    }
    println!("{}", summary(&harvest));
    Ok(())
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
        let (chain, installed) = cha2hare_toolchain::install::ensure(&spec, &mut |_| {})?;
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
    use super::{command, options, spec};
    use cha2hare_toolchain::{Tool, Version};
    use std::path::PathBuf;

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
}
