//! why: 用clap builder而非derive，derive宏会迫使主crate放宽lint。
use cha2hare_core::config::Config;
use cha2hare_render::Result;
use cha2hare_render::pipeline::Job;
use cha2hare_render::render::video::Progress;
use cha2hare_toolchain::ffmpeg::encode::EncodeOptions;
use cha2hare_toolchain::{InstallPolicy, Spec, Tool, Toolchain};
use clap::{Arg, ArgMatches, Command};
use std::path::PathBuf;

pub fn command() -> Command {
    Command::new("cha2hare")
        .version(env!("CARGO_PKG_VERSION"))
        .about("把聊天记录渲染成视频弹幕")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("render")
                .about("渲染整段视频，或给定时刻时只渲染一帧")
                .args(geometry_args().iter())
                .args(tool_args().iter())
                .arg(path_arg("chats").help("聊天记录文件"))
                .arg(optional_arg("emoji").help("表情清单，缺省不使用表情"))
                .arg(path_arg("font").help("字体文件"))
                .arg(path_arg("video").help("源视频"))
                .arg(optional_arg("subtitle").help("字幕文件，给定后按片段烧录进画面"))
                .arg(install_tools_arg())
                .arg(path_arg("output").help("输出路径，整段渲染写 MP4，单帧渲染写 PNG"))
                .arg(
                    Arg::new("at")
                        .long("at")
                        .value_name("at")
                        .value_parser(clap::value_parser!(f64))
                        .conflicts_with_all(["start", "end"])
                        .help("只渲染该时刻的一帧"),
                )
                .arg(
                    Arg::new("start")
                        .long("start")
                        .value_name("SECONDS")
                        .value_parser(clap::value_parser!(f64))
                        .help("片段起点，缺省从 0 开始"),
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
                        .help("恒定质量参数"),
                )
                .arg(
                    Arg::new("preset")
                        .long("preset")
                        .value_name("PRESET")
                        .default_value("medium")
                        .help("x264 预设"),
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
                        .help("不打印进度"),
                ),
        )
        .subcommand(
            Command::new("layout")
                .about("只做布局并导出事件表 JSON")
                .args(geometry_args().iter())
                .args(tool_args().iter())
                .arg(path_arg("chats").help("聊天记录文件"))
                .arg(optional_arg("emoji").help("表情清单，缺省不使用表情"))
                .arg(path_arg("font").help("字体文件"))
                .arg(path_arg("video").help("源视频，用于读取尺寸与帧率"))
                .arg(path_arg("output").help("导出的 JSON 路径"))
                .arg(install_tools_arg()),
        )
        .subcommand(
            Command::new("tools")
                .about("检查外部工具的可用性与安装清单")
                .args(tool_args().iter())
                .arg(
                    Arg::new("check")
                        .long("check")
                        .action(clap::ArgAction::SetTrue)
                        .help("打印每个工具的查找结果、版本与能力"),
                )
                .arg(
                    Arg::new("platforms")
                        .long("platforms")
                        .action(clap::ArgAction::SetTrue)
                        .help("列出安装表支持的平台"),
                )
                .arg(
                    Arg::new("strict")
                        .long("strict")
                        .action(clap::ArgAction::SetTrue)
                        .help("有工具缺失或版本不符时以失败退出"),
                )
                .arg(install_tools_arg()),
        )
}

fn geometry_args() -> Vec<Arg> {
    vec![
        ratio_arg(
            "font-size",
            cha2hare_core::config::FONT_SIZE_RATIO,
            "字号占视频高度的比例",
        ),
        ratio_arg(
            "lane-height",
            cha2hare_core::config::LANE_HEIGHT_RATIO,
            "轨道行高相对字号的倍数",
        ),
        ratio_arg(
            "speed",
            cha2hare_core::config::SPEED_RATIO,
            "每秒速度占视频高度的比例",
        ),
        ratio_arg(
            "top",
            cha2hare_core::config::TOP_RATIO,
            "弹幕区域与顶部的间距占视频高度的比例",
        ),
        ratio_arg(
            "gap",
            cha2hare_core::config::GAP_RATIO,
            "同轨相邻弹幕的间距占视频高度的比例",
        ),
        ratio_arg(
            "area",
            cha2hare_core::config::AREA_RATIO,
            "弹幕区域占视频高度的比例",
        ),
        ratio_arg(
            "icon",
            cha2hare_core::config::ICON_RATIO,
            "表情边长相对字号的倍数",
        ),
    ]
}

fn tool_args() -> Vec<Arg> {
    vec![
        Arg::new("ffmpeg")
            .long("ffmpeg")
            .value_name("PATH")
            .value_parser(clap::value_parser!(PathBuf))
            .help("ffmpeg 可执行文件路径，缺省先找托管目录再查 PATH；ffprobe 取同目录"),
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
        .help(format!("{help}（默认 {default}）"))
}

pub fn run() -> Result<()> {
    let matches = command().get_matches();
    match matches.subcommand() {
        Some(("render", args)) => run_render(args),
        Some(("layout", args)) => run_layout(args),
        Some(("tools", args)) => run_tools(args),
        _ => Ok(()),
    }
}

fn run_render(args: &ArgMatches) -> Result<()> {
    let job = Job {
        chats: path(args, "chats"),
        emoji_manifest: optional_path(args, "emoji"),
        font: path(args, "font"),
        video: path(args, "video"),
        subtitle: optional_path(args, "subtitle"),
        output: path(args, "output"),
        config: config(args)?,
        at: args.get_one::<f64>("at").copied(),
        range: match (args.get_one::<f64>("start"), args.get_one::<f64>("end")) {
            (None, None) => None,
            (start, end) => Some((
                start.copied().unwrap_or(0.0),
                end.copied().unwrap_or(f64::INFINITY),
            )),
        },
        encode: EncodeOptions {
            crf: *args.get_one::<u32>("crf").unwrap_or(&18),
            preset: args
                .get_one::<String>("preset")
                .cloned()
                .unwrap_or_else(|| String::from("medium")),
            threads: *args.get_one::<u32>("threads").unwrap_or(&6),
            ..EncodeOptions::default()
        },
        tools: tools(args)?,
    };
    let outcome = if args.get_flag("quiet") {
        job.run(&mut |_| {})?
    } else {
        job.run(&mut |progress: Progress| {
            println!(
                "  {} 帧 {:.1}s 渲染速度 {:.0} fps",
                progress.frames, progress.seconds, progress.fps
            );
        })?
    };
    println!(
        "完成：{} 条事件（丢弃 {}），{} 轨，{} 帧，{:.2}s → {}",
        outcome.events,
        outcome.dropped,
        outcome.lanes,
        outcome.frames,
        outcome.seconds,
        job.output.display()
    );
    Ok(())
}

fn run_tools(args: &ArgMatches) -> Result<()> {
    let chain = if args.get_flag("install-tools") {
        let (chain, installed) = cha2hare_toolchain::install::ensure(&spec(args), &mut report)?;
        for entry in installed {
            eprintln!(
                "已安装 {} {} ({}): {}",
                entry.tool,
                entry.version,
                entry.license,
                entry.path.display()
            );
        }
        chain
    } else {
        Toolchain::resolve(&spec(args))?
    };
    if args.get_flag("platforms") {
        for target in cha2hare_toolchain::Target::SUPPORTED {
            let slug = target.slug();
            let state = if target == cha2hare_toolchain::Target::host() {
                "当前"
            } else {
                ""
            };
            println!("{slug:<14}{state}");
        }
        return Ok(());
    }
    println!("{}", cha2hare_toolchain::inventory::platform_line());
    let statuses = cha2hare_toolchain::inventory::inspect(
        &chain,
        &cha2hare_toolchain::Requirement::for_subtitles(),
    )?;
    for status in &statuses {
        println!("{}", status.line());
        if let Some(note) = status.note.as_deref() {
            println!("          └ {note}");
        }
    }
    if args.get_flag("strict") && statuses.iter().any(|status| status.note.is_some()) {
        return Err(cha2hare_render::Error::Internal(String::from(
            "外部工具自检未通过",
        )));
    }
    Ok(())
}

fn run_layout(args: &ArgMatches) -> Result<()> {
    let job = Job {
        chats: path(args, "chats"),
        emoji_manifest: optional_path(args, "emoji"),
        font: path(args, "font"),
        video: path(args, "video"),
        subtitle: None,
        output: path(args, "output"),
        config: config(args)?,
        at: None,
        range: None,
        encode: EncodeOptions::default(),
        tools: tools(args)?,
    };
    let output = job.output.clone();
    let report = job.dump_layout(&output)?;
    println!(
        "完成：{} 条事件（丢弃 {}），{} 轨 → {}",
        report.events.len(),
        report.dropped,
        report.lanes,
        output.display()
    );
    Ok(())
}

// why: ffprobe跟着ffmpeg走，显式指定ffmpeg时按同目录推导，与安装表里的布局一致。
fn tools(args: &ArgMatches) -> Result<Toolchain> {
    let spec = spec(args);
    if args.get_flag("install-tools") {
        let (chain, installed) = cha2hare_toolchain::install::ensure(&spec, &mut report)?;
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
    if let Some(path) = optional_path(args, "ffmpeg") {
        spec = spec.with_override(Tool::Ffmpeg, &path);
        if let Some(sibling) = path.parent().map(|dir| dir.join("ffprobe")) {
            spec = spec.with_override(Tool::Ffprobe, sibling);
        }
    }
    spec
}

// why: 安装进度走stderr，stdout留给渲染结果与统计，管道调用方不必过滤。
fn report(progress: cha2hare_toolchain::install::Progress) {
    use cha2hare_toolchain::install::Progress;
    match progress {
        Progress::Downloading { received, total } => match total {
            Some(total) if total > 0 => {
                eprint!(
                    "\r  下载 {:>5.1}%  {received}/{total} 字节",
                    percent(received, total)
                );
            }
            _ => eprint!("\r  下载 {received} 字节"),
        },
        Progress::Verifying => eprintln!("\r  校验"),
        Progress::Extracting => eprintln!("  解包"),
        Progress::Activating => eprintln!("  激活"),
        Progress::Resolving => {}
    }
}

fn percent(received: u64, total: u64) -> f64 {
    received as f64 / total as f64 * 100.0
}

fn path(args: &ArgMatches, name: &str) -> PathBuf {
    args.get_one::<PathBuf>(name).cloned().unwrap_or_default()
}

fn optional_path(args: &ArgMatches, name: &str) -> Option<PathBuf> {
    args.get_one::<PathBuf>(name).cloned()
}

fn config(args: &ArgMatches) -> Result<Config> {
    let mut config = Config::default();
    config.font_size_ratio = ratio(args, "font-size", cha2hare_core::config::FONT_SIZE_RATIO);
    config.lane_height_ratio = ratio(
        args,
        "lane-height",
        cha2hare_core::config::LANE_HEIGHT_RATIO,
    );
    config.speed_ratio = ratio(args, "speed", cha2hare_core::config::SPEED_RATIO);
    config.top_ratio = ratio(args, "top", cha2hare_core::config::TOP_RATIO);
    config.gap_ratio = ratio(args, "gap", cha2hare_core::config::GAP_RATIO);
    config.area_ratio = ratio(args, "area", cha2hare_core::config::AREA_RATIO);
    config.icon_ratio = ratio(args, "icon", cha2hare_core::config::ICON_RATIO);
    Ok(config)
}

fn ratio(args: &ArgMatches, name: &str, default: f64) -> f64 {
    args.get_one::<f64>(name).copied().unwrap_or(default)
}
