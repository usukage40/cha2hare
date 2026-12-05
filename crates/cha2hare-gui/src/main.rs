use std::process::ExitCode;

fn main() -> ExitCode {
    if let Err(err) = cha2hare_gui::run() {
        eprintln!("错误: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
