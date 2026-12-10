//! why: 用clap builder而非derive，derive宏会迫使主crate放宽lint。
use cha2hare_backend::fetch::{self, Live, Pending, Request};
use cha2hare_backend::tools as backend_tools;
use cha2hare_backend::{
    Cache, Config, Error, FontFace, Input, Job, Result, Source, Task, Timeline,
};
use cha2hare_toolchain::ffmpeg::encode::{Alpha, EncodeOptions};
use cha2hare_toolchain::ytdlp::Options;
use cha2hare_toolchain::{InstallPolicy, Spec, Target, Tool, Toolchain};
use clap::{Arg, ArgMatches, Command};
use std::path::{Path, PathBuf};

pub fn command() -> Command {
    Command::new("cha2hare")
        .version(env!("CARGO_PKG_VERSION"))
        .about("把直播聊天记录抓成本地弹幕，再渲染成视频")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(chat_command())
        .subcommand(render_command())
}

fn chat_command() -> Command {
    Command::new("chat")
        .about("检查直播是否已结束，抓取聊天回放并转换为danmaku.jsonl")
        .args(tool_args().iter())
        .arg(
            Arg::new("url")
                .value_name("url")
                .required(true)
                .help("直播回放地址"),
        )
        .arg(optional_arg("output").help("输出的danmaku.jsonl路径，--check时可省略"))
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
                .help("直接读浏览器登录态，如firefox或chrome:Profile 1，省去导出cookie文件"),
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
        .arg(install_tools_arg())
}

fn render_command() -> Command {
    Command::new("render")
        .about("把danmaku.jsonl渲染成视频，缺省叠到原视频上，没有视频时输出透明成片")
        .args(tool_args().iter())
        .args(geometry_args().iter())
        .arg(
            Arg::new("chats")
                .value_name("danmaku.jsonl")
                .required(true)
                .value_parser(clap::value_parser!(PathBuf))
                .help("聊天记录文件"),
        )
        .arg(path_arg("output").help("成片路径，单帧渲染写PNG"))
        .arg(optional_arg("video").help("源视频，给出时把弹幕叠到画面上并沿用其音轨"))
        .arg(
            Arg::new("duration")
                .long("duration")
                .value_name("SECONDS")
                .value_parser(clap::value_parser!(f64))
                .help("没有视频时的原直播时长"),
        )
        .arg(
            Arg::new("size")
                .long("size")
                .value_name("WxH")
                .value_parser(parse_size)
                .help("没有视频时的分辨率，如1920x1080"),
        )
        .arg(
            Arg::new("fps")
                .long("fps")
                .value_name("FPS")
                .value_parser(clap::value_parser!(f64))
                .default_value("30")
                .help("没有视频时的帧率"),
        )
        .arg(path_arg("font").help("字体文件"))
        .arg(optional_arg("emoji").help("表情清单，缺省取danmaku.jsonl同目录的emoji.json"))
        .arg(optional_arg("subtitle").help("只支持ASS格式的字幕文件，且只在有视频时可用"))
        .arg(
            Arg::new("alpha")
                .long("alpha")
                .value_name("FORMAT")
                .value_parser(Alpha::ALL.map(Alpha::slug))
                .default_value("prores")
                .help("没有视频时的透明编码格式"),
        )
        .arg(
            Arg::new("at")
                .long("at")
                .value_name("SECONDS")
                .value_parser(clap::value_parser!(f64))
                .conflicts_with_all(["start", "end"])
                .help("只渲染该时刻的一帧，输出PNG"),
        )
        .arg(
            Arg::new("start")
                .long("start")
                .value_name("SECONDS")
                .value_parser(clap::value_parser!(f64))
                .help("片段起点，缺省从0开始"),
        )
        .arg(
            Arg::new("end")
                .long("end")
                .value_name("SECONDS")
                .value_parser(clap::value_parser!(f64))
                .help("片段终点，缺省到视频末尾"),
        )
        .arg(
            Arg::new("crf")
                .long("crf")
                .value_name("CRF")
                .default_value("18")
                .value_parser(clap::value_parser!(u32))
                .help("不透明成片的恒定质量参数"),
        )
        .arg(
            Arg::new("preset")
                .long("preset")
                .value_name("PRESET")
                .default_value("medium")
                .help("x264预设"),
        )
        .arg(
            Arg::new("threads")
                .long("threads")
                .value_name("N")
                .default_value("6")
                .value_parser(clap::value_parser!(u32))
                .help("编码线程数"),
        )
        .arg(
            Arg::new("quiet")
                .long("quiet")
                .action(clap::ArgAction::SetTrue)
                .help("不打印渲染进度"),
        )
        .arg(install_tools_arg())
}

fn geometry_args() -> Vec<Arg> {
    vec![
        ratio_arg(
            "font-size",
            cha2hare_backend::config::FONT_SIZE_RATIO,
            "字号占视频高度的比例",
        ),
        ratio_arg(
            "lane-height",
            cha2hare_backend::config::LANE_HEIGHT_RATIO,
            "轨道行高相对字号的倍数",
        ),
        ratio_arg(
            "speed",
            cha2hare_backend::config::SPEED_RATIO,
            "每秒速度占视频高度的比例",
        ),
        ratio_arg(
            "top",
            cha2hare_backend::config::TOP_RATIO,
            "弹幕区域与顶部的间距占视频高度的比例",
        ),
        ratio_arg(
            "gap",
            cha2hare_backend::config::GAP_RATIO,
            "同轨相邻弹幕的间距占视频高度的比例",
        ),
        ratio_arg(
            "area",
            cha2hare_backend::config::AREA_RATIO,
            "弹幕区域占视频高度的比例",
        ),
        ratio_arg(
            "icon",
            cha2hare_backend::config::ICON_RATIO,
            "表情边长相对字号的倍数",
        ),
    ]
}

fn tool_args() -> Vec<Arg> {
    vec![
        optional_arg("yt-dlp")
            .help("yt-dlp可执行文件路径，缺省先找程序所在目录，再找托管目录与PATH"),
        optional_arg("ffmpeg")
            .help("ffmpeg可执行文件路径，缺省先找程序所在目录，再找托管目录与PATH"),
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

fn ratio_arg(name: &'static str, default: f64, help: &str) -> Arg {
    Arg::new(name)
        .long(name)
        .value_name(name)
        .value_parser(clap::value_parser!(f64))
        .help(format!("{help}（默认 {default:.4}）"))
}

// why: 分辨率按WxH书写最省事，解析失败要让clap把它算成用法错误，退出码才与其余参数一致。
fn parse_size(text: &str) -> std::result::Result<(u32, u32), String> {
    let (width, height) = text
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("分辨率应写成 宽x高，收到 {text}"))?;
    let width = width
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("宽度不是整数: {width}"))?;
    let height = height
        .trim()
        .parse::<u32>()
        .map_err(|_| format!("高度不是整数: {height}"))?;
    Ok((width, height))
}

pub fn run() -> std::result::Result<(), Failure> {
    let matches = command().get_matches();
    match matches.subcommand() {
        Some(("chat", args)) => run_chat(args),
        Some(("render", args)) => run_render(args),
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
    let check = args.get_flag("check");
    require_output(check, &output)?;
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
    if check {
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
    let Ok(ytdlp) = tools.require(Tool::YtDlp) else {
        return;
    };
    let path = ytdlp.path();
    let Ok(capability) =
        cha2hare_toolchain::Capability::inspect_with(path, Tool::YtDlp, ytdlp.version().cloned())
    else {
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

fn run_render(args: &ArgMatches) -> std::result::Result<(), Failure> {
    let task = render_task(args)?;
    let tools = tools(args)?;
    let cache = render_cache();
    let job = Job::new(task, tools, cache);
    let quiet = args.get_flag("quiet");
    let outcome = if quiet {
        job.run(&mut |_| {})
    } else {
        job.run(&mut |progress| eprint_progress(progress))
    };
    // why: 进度是原地重绘的一行，失败信息要先换行再落，否则会和进度糊在同一行上。
    if !quiet {
        eprintln!();
    }
    let outcome = outcome?;
    println!("{}", render_summary(&path(args, "output"), &outcome));
    Ok(())
}

// why: 渲染任务由输入、产物与编码参数三块组成，拼装集中在一处，参数冲突在这里拦下而不是跑到一半才炸。
fn render_task(args: &ArgMatches) -> std::result::Result<Task, Failure> {
    let chats = path(args, "chats");
    let font = path(args, "font");
    let output = path(args, "output");
    let source = render_source(args)?;
    let at = args.get_one::<f64>("at").copied();
    let range = render_range(args);
    let encode = render_encode(args, &source);
    let input = Input {
        chats,
        font: FontFace::new(font),
        source,
        emoji: optional_path(args, "emoji"),
        subtitle: optional_path(args, "subtitle"),
        config: config(args),
    };
    let task = match at {
        Some(at) => {
            if range.is_some() {
                return Err(
                    Error::Usage(String::from("--at 与 --start/--end 不能同时使用")).into(),
                );
            }
            Task::Still { input, output, at }
        }
        None => {
            check_output(&output, &encode)?;
            Task::Video {
                input,
                output,
                range,
                encode,
            }
        }
    };
    Ok(task)
}

// why: 透明成片的容器由编码器决定，写错后缀只会让ffmpeg在跑完几十秒后甩一句英文。
fn check_output(output: &Path, encode: &EncodeOptions) -> std::result::Result<(), Failure> {
    let Some(alpha) = encode.alpha else {
        return Ok(());
    };
    if alpha.accepts(output) {
        return Ok(());
    }
    Err(Error::Usage(format!(
        "--alpha {} 要求输出后缀 .{}，收到 {}",
        alpha.slug(),
        alpha.extension(),
        output.display()
    ))
    .into())
}

// why: 有没有视频决定几何从哪来；没有视频就必须给出时长与分辨率，否则无从确定画面。
fn render_source(args: &ArgMatches) -> std::result::Result<Source, Failure> {
    if let Some(video) = optional_path(args, "video") {
        if explicit(args, "size") || explicit(args, "duration") || explicit(args, "fps") {
            return Err(Error::Usage(String::from(
                "给出 --video 时尺寸、时长与帧率取自视频，不要再指定 --size、--duration 或 --fps",
            ))
            .into());
        }
        if explicit(args, "alpha") {
            return Err(Error::Usage(String::from(
                "给出 --video 时成片叠在原画面上，不再输出透明视频",
            ))
            .into());
        }
        return Ok(Source::Video(video));
    }
    let duration = args
        .get_one::<f64>("duration")
        .copied()
        .ok_or_else(|| Error::Usage(String::from("没有 --video 时必须给出 --duration")))?;
    let size = args.get_one::<(u32, u32)>("size").copied();
    let fps = args.get_one::<f64>("fps").copied();
    let timeline = Timeline::new(
        size.map(|(width, _)| width),
        size.map(|(_, height)| height),
        fps,
        duration,
    )?;
    Ok(Source::Timeline(timeline))
}

// why: 带默认值的参数永远能取到值，只有命令行显式写过才算冲突。
fn explicit(args: &ArgMatches, name: &str) -> bool {
    args.value_source(name) == Some(clap::parser::ValueSource::CommandLine)
}

// why: 只给起点时终点交给时长收尾，给个无穷大让分段逻辑按视频长度截断即可。
fn render_range(args: &ArgMatches) -> Option<(f64, f64)> {
    let start = args.get_one::<f64>("start").copied();
    let end = args.get_one::<f64>("end").copied();
    match (start, end) {
        (None, None) => None,
        (start, end) => Some((start.unwrap_or(0.0), end.unwrap_or(f64::INFINITY))),
    }
}

// why: 有视频时按原画面叠弹幕，编码器保持不透明；无视频时按指定格式输出带alpha的成片。
fn render_encode(args: &ArgMatches, source: &Source) -> EncodeOptions {
    let alpha = match source {
        Source::Video(_) => None,
        Source::Timeline(_) => args
            .get_one::<String>("alpha")
            .and_then(|text| Alpha::parse(text)),
    };
    EncodeOptions {
        crf: *args.get_one::<u32>("crf").unwrap_or(&18),
        preset: args
            .get_one::<String>("preset")
            .cloned()
            .unwrap_or_else(|| String::from("medium")),
        threads: *args.get_one::<u32>("threads").unwrap_or(&6),
        alpha,
        ..EncodeOptions::default()
    }
}

fn config(args: &ArgMatches) -> Config {
    let mut config = Config::default();
    config.font_size_ratio = ratio(args, "font-size", cha2hare_backend::config::FONT_SIZE_RATIO);
    config.lane_height_ratio = ratio(
        args,
        "lane-height",
        cha2hare_backend::config::LANE_HEIGHT_RATIO,
    );
    config.speed_ratio = ratio(args, "speed", cha2hare_backend::config::SPEED_RATIO);
    config.top_ratio = ratio(args, "top", cha2hare_backend::config::TOP_RATIO);
    config.gap_ratio = ratio(args, "gap", cha2hare_backend::config::GAP_RATIO);
    config.area_ratio = ratio(args, "area", cha2hare_backend::config::AREA_RATIO);
    config.icon_ratio = ratio(args, "icon", cha2hare_backend::config::ICON_RATIO);
    config
}

fn ratio(args: &ArgMatches, name: &str, default: f64) -> f64 {
    args.get_one::<f64>(name).copied().unwrap_or(default)
}

// why: 一行进度覆盖刷新，终端里不刷屏，脚本重定向时也只留最后一行。
fn eprint_progress(progress: cha2hare_backend::Progress) {
    if let Some(fraction) = progress.fraction() {
        eprint!("\r  {} {:>5.1}%", progress.label(), fraction * 100.0);
    } else {
        eprint!("\r  {}", progress.label());
    }
}

// why: 结果行要能直接回答产出了什么、丢了多少、花了多久，脚本调用方不必再解析进度行。
fn render_summary(output: &Path, outcome: &cha2hare_backend::Outcome) -> String {
    format!(
        "完成：{} 条事件（丢弃 {}），{} 轨，{} 帧，{:.2}s → {}",
        outcome.events,
        outcome.dropped,
        outcome.lanes,
        outcome.frames,
        outcome.seconds,
        output.display()
    )
}

fn render_cache() -> Cache {
    Cache::new(Cache::default_root().unwrap_or_else(|| PathBuf::from(".")))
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
        if let Some(sibling) = ffprobe_beside(&path, Target::host().windows()) {
            spec = spec.with_override(Tool::Ffprobe, sibling);
        }
    }
    spec
}

// why: 同目录的ffprobe要按本平台拼名，Windows上漏掉`.exe`会被当成不存在的文件。
fn ffprobe_beside(ffmpeg: &Path, windows: bool) -> Option<PathBuf> {
    ffmpeg
        .parent()
        .map(|dir| dir.join(Tool::Ffprobe.executable(windows)))
}

// why: 登录态与运行时对探测和下载都生效，只在一处解析，避免两趟用上不同参数。
fn options(args: &ArgMatches) -> Options {
    Options {
        js_runtime: args.get_one::<String>("js-runtime").cloned(),
        cookies: optional_path(args, "cookies"),
        cookies_from_browser: args.get_one::<String>("cookies-from-browser").cloned(),
    }
}

// why: 只有--check不落盘，下载路径必须在联网前拿到，否则会在解析完元数据后才白跑一趟。
fn require_output(check: bool, output: &Path) -> Result<()> {
    if check || !output.as_os_str().is_empty() {
        return Ok(());
    }
    Err(Error::Usage(String::from(
        "下载聊天回放需要 --output 指定danmaku.jsonl的保存路径",
    )))
}

fn path(args: &ArgMatches, name: &str) -> PathBuf {
    args.get_one::<PathBuf>(name).cloned().unwrap_or_default()
}

fn optional_path(args: &ArgMatches, name: &str) -> Option<PathBuf> {
    args.get_one::<PathBuf>(name).cloned()
}

#[cfg(test)]
mod tests {
    use super::{
        Failure, command, config, ffprobe_beside, guided, options, parse_size, render_encode,
        render_source, require_output, spec,
    };
    use cha2hare_backend::Error;
    use cha2hare_toolchain::ffmpeg::encode::Alpha;
    use cha2hare_toolchain::{SignIn, Tool, Version};
    use std::path::{Path, PathBuf};

    fn chat() -> clap::Command {
        command()
    }

    fn render(args: &[&str]) -> clap::ArgMatches {
        let mut argv = vec![
            "cha2hare",
            "render",
            "danmaku.jsonl",
            "--output",
            "out.mp4",
            "--font",
            "f.otf",
        ];
        argv.extend_from_slice(args);
        let matches = command().try_get_matches_from(argv).unwrap();
        let Some(("render", render)) = matches.subcommand() else {
            panic!("应当解析出render子命令");
        };
        render.clone()
    }

    #[test]
    fn requires_the_live_url() {
        let err = chat()
            .try_get_matches_from(["cha2hare", "chat"])
            .unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::MissingRequiredArgument);
    }

    #[test]
    fn check_does_not_need_an_output_path() {
        let matches = chat()
            .try_get_matches_from([
                "cha2hare",
                "chat",
                "https://example.invalid/live",
                "--check",
            ])
            .unwrap();
        let (_, chat) = matches.subcommand().unwrap();
        assert!(chat.get_flag("check"));
        assert!(chat.get_one::<PathBuf>("output").is_none());
        assert!(require_output(true, Path::new("")).is_ok());
    }

    #[test]
    fn downloading_needs_an_output_path() {
        let error = require_output(false, Path::new("")).expect_err("应当拒绝空路径");
        assert_eq!(error.code(), 2);
        assert!(require_output(false, Path::new("danmaku.jsonl")).is_ok());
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
    fn derives_ffprobe_next_to_an_explicit_ffmpeg() {
        assert_eq!(
            ffprobe_beside(Path::new("/opt/bin/ffmpeg"), false),
            Some(PathBuf::from("/opt/bin/ffprobe"))
        );
        assert_eq!(
            ffprobe_beside(Path::new("/opt/bin/ffmpeg"), true),
            Some(PathBuf::from("/opt/bin/ffprobe.exe"))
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

    #[test]
    fn reads_a_size_pair() {
        assert_eq!(parse_size("1920x1080"), Ok((1920, 1080)));
        assert_eq!(parse_size("1280X720"), Ok((1280, 720)));
        assert!(parse_size("1920").is_err());
        assert!(parse_size("axb").is_err());
    }

    #[test]
    fn refuses_a_size_or_duration_next_to_the_video() {
        let matches = render(&["--video", "in.mp4", "--size", "1920x1080"]);
        assert!(render_source(&matches).is_err());
        let matches = render(&["--video", "in.mp4", "--duration", "60"]);
        assert!(render_source(&matches).is_err());
    }

    #[test]
    fn refuses_a_transparent_output_when_a_video_is_given() {
        let matches = render(&["--video", "in.mp4", "--alpha", "vp9"]);
        assert!(render_source(&matches).is_err());
    }

    #[test]
    fn takes_the_geometry_from_the_video_when_given() {
        let matches = render(&["--video", "in.mp4"]);
        let source = render_source(&matches).unwrap();
        assert!(source.video().is_some());
    }

    #[test]
    fn builds_a_timeline_without_a_video() {
        let matches = render(&["--duration", "60", "--size", "1920x1080", "--fps", "24"]);
        let source = render_source(&matches).unwrap();
        let timeline = match source {
            cha2hare_backend::Source::Timeline(timeline) => timeline,
            cha2hare_backend::Source::Video(_) => panic!("应当是无视频来源"),
        };
        assert_eq!(timeline.width, 1920);
        assert_eq!(timeline.height, 1080);
        assert!((timeline.fps - 24.0).abs() < f64::EPSILON);
    }

    #[test]
    fn requires_a_duration_without_a_video() {
        let matches = render(&["--size", "1920x1080"]);
        assert!(render_source(&matches).is_err());
    }

    #[test]
    fn requires_a_size_without_a_video() {
        let matches = render(&["--duration", "60"]);
        assert!(render_source(&matches).is_err());
    }

    #[test]
    fn rejects_an_extension_that_does_not_match_the_alpha_encoder() {
        let mov = render(&["--duration", "1", "--size", "640x360"]);
        let source = render_source(&mov).unwrap();
        let encode = render_encode(&mov, &source);
        assert!(super::check_output(Path::new("out.webm"), &encode).is_err());
        assert!(super::check_output(Path::new("out.mov"), &encode).is_ok());
        let webm = render(&["--duration", "1", "--size", "640x360", "--alpha", "vp9"]);
        let source = render_source(&webm).unwrap();
        let encode = render_encode(&webm, &source);
        assert!(super::check_output(Path::new("out.webm"), &encode).is_ok());
        let opaque = render(&["--video", "in.mp4"]);
        let source = render_source(&opaque).unwrap();
        let encode = render_encode(&opaque, &source);
        assert!(super::check_output(Path::new("out.mp4"), &encode).is_ok());
    }

    #[test]
    fn encodes_alpha_only_when_no_video_is_given() {
        let timeline = render(&["--duration", "60", "--size", "1920x1080", "--alpha", "vp9"]);
        let source = render_source(&timeline).unwrap();
        assert_eq!(render_encode(&timeline, &source).alpha, Some(Alpha::Vp9));

        let video = render(&["--video", "in.mp4"]);
        let source = render_source(&video).unwrap();
        assert_eq!(render_encode(&video, &source).alpha, None);
    }

    #[test]
    fn keeps_the_geometry_ratios_from_the_flags() {
        let matches = render(&[
            "--duration",
            "60",
            "--size",
            "1920x1080",
            "--font-size",
            "0.05",
        ]);
        let config = config(&matches);
        assert!((config.font_size_ratio - 0.05).abs() < 1e-9);
        assert!((config.speed_ratio - cha2hare_backend::config::SPEED_RATIO).abs() < 1e-9);
    }

    #[test]
    fn at_conflicts_with_a_range() {
        let err = command()
            .try_get_matches_from([
                "cha2hare",
                "render",
                "danmaku.jsonl",
                "--output",
                "out.png",
                "--font",
                "f.otf",
                "--at",
                "1",
                "--start",
                "0",
            ])
            .unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn rejects_an_unknown_alpha_format() {
        let err = command()
            .try_get_matches_from([
                "cha2hare",
                "render",
                "danmaku.jsonl",
                "--output",
                "out.mov",
                "--font",
                "f.otf",
                "--alpha",
                "gif",
            ])
            .unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
    }
}
