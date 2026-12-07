use crate::error::{Error, Result};
use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::thread::JoinHandle;

// why: 子进程的stderr是管道，父进程不并发读会写满缓冲导致双方互等；只保留尾部避免长任务吃满内存。
const TAIL_BYTES: usize = 8 * 1024;

const REPORT_CHARS: usize = 800;

#[derive(Debug, Clone)]
pub struct Captured {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl Captured {
    pub fn success(&self) -> bool {
        self.status.success()
    }

    /// why: 失败详情要能直接塞进 `Error::Process`，只截尾部避免把整段日志带进异常。
    pub fn into_message(self, program: &str) -> Result<String> {
        if self.status.success() {
            return Ok(self.stdout);
        }
        Err(Error::Process {
            program: program.to_owned(),
            status: self.status.to_string(),
            stderr: tail(&self.stderr),
        })
    }
}

pub fn capture(path: &Path, args: &[String]) -> Result<Captured> {
    let output = Command::new(path)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| spawn_error(path, err))?;
    Ok(Captured {
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

#[derive(Debug)]
pub struct Pipe {
    child: Child,
    stderr: Option<JoinHandle<Vec<u8>>>,
    finished: bool,
}

impl Pipe {
    /// why: 解码只读stdout，写null给stdin，避免子进程等在终端输入上。
    pub fn reader(path: &Path, args: &[String]) -> Result<Self> {
        Self::spawn(path, args, Stdio::null(), Stdio::piped())
    }

    /// why: 编码只写stdin，stdout置空，stderr照旧要排空。
    pub fn writer(path: &Path, args: &[String]) -> Result<Self> {
        Self::spawn(path, args, Stdio::piped(), Stdio::null())
    }

    /// why: 抓取只关心成败与退出状态，输出一律置空，调用方靠轮询观察进展。
    pub fn quiet(path: &Path, args: &[String]) -> Result<Self> {
        Self::spawn(path, args, Stdio::null(), Stdio::null())
    }

    /// why: 长任务要在结束后才拿结果，中途据此决定是否继续轮询。
    pub fn running(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(Some(_)) | Err(_))
    }

    fn spawn(path: &Path, args: &[String], stdin: Stdio, stdout: Stdio) -> Result<Self> {
        let mut child = Command::new(path)
            .args(args)
            .stdin(stdin)
            .stdout(stdout)
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| spawn_error(path, err))?;
        let stderr = child.stderr.take().map(drain_tail);
        Ok(Self {
            child,
            stderr,
            finished: false,
        })
    }

    pub fn stdin(&mut self) -> Result<&mut ChildStdin> {
        let name = String::from("子进程标准输入");
        self.child
            .stdin
            .as_mut()
            .ok_or_else(|| Error::io(name, std::io::Error::other("管道已关闭")))
    }

    pub fn stdout(&mut self) -> Result<&mut ChildStdout> {
        let name = String::from("子进程标准输出");
        self.child
            .stdout
            .as_mut()
            .ok_or_else(|| Error::io(name, std::io::Error::other("管道已关闭")))
    }

    pub fn finish(mut self, program: &str) -> Result<String> {
        drop(self.child.stdin.take());
        drop(self.child.stdout.take());
        let status = self.child.wait().map_err(|err| Error::io(program, err))?;
        self.finished = true;
        let stderr = self.stderr.take().map(join_tail).unwrap_or_default();
        if status.success() {
            return Ok(stderr);
        }
        Err(Error::Process {
            program: program.to_owned(),
            status: status.to_string(),
            stderr: tail(&stderr),
        })
    }
}

impl Drop for Pipe {
    // why: 调用方中途出错时不会走finish，不主动结束子进程会留下僵尸与阻塞的读线程。
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_error(path: &Path, err: std::io::Error) -> Error {
    if err.kind() == std::io::ErrorKind::NotFound {
        return Error::not_found(path.display().to_string());
    }
    Error::Spawn {
        path: path.to_path_buf(),
        source: err,
    }
}

fn drain_tail(mut pipe: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut tail = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => push_tail(&mut tail, &chunk[..read]),
            }
        }
        tail
    })
}

fn join_tail(handle: JoinHandle<Vec<u8>>) -> String {
    handle
        .join()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

fn push_tail(tail: &mut Vec<u8>, chunk: &[u8]) {
    tail.extend_from_slice(chunk);
    if tail.len() > TAIL_BYTES {
        let overflow = tail.len() - TAIL_BYTES;
        tail.drain(..overflow);
    }
}

fn tail(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .skip(chars.len().saturating_sub(REPORT_CHARS))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Pipe, capture, push_tail};

    #[cfg(unix)]
    fn stub(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
        path
    }

    #[cfg(unix)]
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("cha2hare-exec-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn keeps_only_the_tail_of_long_streams() {
        let mut tail = Vec::new();
        for _ in 0..100 {
            push_tail(&mut tail, &[b'x'; 1024]);
        }
        assert!(tail.len() <= super::TAIL_BYTES);
        assert!(tail.iter().all(|byte| *byte == b'x'));
    }

    #[cfg(unix)]
    #[test]
    fn captures_stdout_and_status() {
        let dir = scratch("capture");
        let tool = stub(&dir, "echo", "#!/bin/sh\necho hello\n");
        let out = capture(&tool, &[]).unwrap();
        assert!(out.success());
        assert_eq!(out.stdout.trim(), "hello");
    }

    #[cfg(unix)]
    #[test]
    fn reports_nonzero_status_with_stderr() {
        let dir = scratch("fail");
        let tool = stub(&dir, "fail", "#!/bin/sh\necho boom >&2\nexit 3\n");
        let out = capture(&tool, &[]).unwrap();
        let err = out.into_message("fail").unwrap_err();
        assert!(format!("{err}").contains("boom"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn drains_stderr_larger_than_pipe_buffer() {
        let dir = scratch("drain");
        let tool = stub(
            &dir,
            "noisy",
            "#!/bin/sh\nhead -c 400000 /dev/zero | tr '\\0' 'e' >&2\nexit 1\n",
        );
        let pipe = Pipe::reader(&tool, &[]).unwrap();
        let err = pipe.finish("noisy").unwrap_err();
        let text = format!("{err}");
        assert!(text.contains("noisy"), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn reports_missing_binary_as_not_found() {
        let path = std::path::Path::new("/nonexistent/tool");
        let err = capture(path, &[]).unwrap_err();
        assert!(format!("{err}").contains("/nonexistent/tool"));
    }
}
