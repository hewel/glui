use crate::time::{Duration, Instant};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
};

use super::workers::{Cancellation, Error, Outcome};
use glui_vm::JSON_BYTE_LIMIT;

pub(super) struct Request {
    helper: String,
    input: String,
    timeout: Duration,
}

impl Request {
    pub(super) fn new(helper: String, input: String, ms: i64) -> Outcome<Self> {
        if !(1..=64).contains(&helper.len())
            || !helper
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::InvalidRequest("invalid sidecar key".into()));
        }
        if !(1..=120_000).contains(&ms) {
            return Err(Error::InvalidRequest(
                "sidecar timeout must be 1–120000 ms".into(),
            ));
        }
        Ok(Self {
            helper,
            input,
            timeout: Duration::from_millis(ms as u64),
        })
    }

    pub(super) fn run(self, scope: &Cancellation) -> Outcome<String> {
        let root = std::env::var_os("GLUI_SIDECAR_DIR")
            .filter(|s| !s.is_empty())
            .ok_or(Error::NotFound)?;
        self.run_in(Path::new(&root), scope)
    }

    fn executable(&self, root: &Path) -> Outcome<PathBuf> {
        let root = root.canonicalize()?;
        let path = root
            .join(&self.helper)
            .with_extension(std::env::consts::EXE_EXTENSION);
        let resolved = path.canonicalize()?;
        if resolved.parent() != Some(root.as_path()) || path.is_symlink() || !resolved.is_file() {
            return Err(Error::PermissionDenied);
        }
        // Do not let a command launcher interpret unrecognized text as shell code.
        let mut magic = [0; 4];
        std::fs::File::open(&resolved)?.read_exact(&mut magic)?;
        let native = if cfg!(windows) {
            magic.starts_with(b"MZ")
                && resolved
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        } else if cfg!(target_os = "macos") {
            matches!(
                u32::from_be_bytes(magic),
                0xfeedfacf | 0xcffaedfe | 0xcafebabe | 0xcafebabf
            )
        } else {
            magic == *b"\x7fELF"
        };
        if !native {
            return Err(Error::InvalidRequest(
                "expected a native sidecar executable".into(),
            ));
        }
        Ok(resolved)
    }

    fn run_in(self, root: &Path, scope: &Cancellation) -> Outcome<String> {
        let deadline = Instant::now() + self.timeout;
        let path = self.executable(root)?;
        if scope.cancelled() || Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        let mut child = Reap(
            Command::new(path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
        );
        let mut stdin = child.0.stdin.take().unwrap();
        let stdout = child.0.stdout.take().unwrap();
        // Both pipes can fill at once. Never block the supervisor on either one,
        // even when a helper ignores stdin or closes stdout without exiting.
        let writer =
            thread::Builder::new().spawn(move || stdin.write_all(self.input.as_bytes()))?;
        let (tx, rx) = std::sync::mpsc::channel();
        thread::Builder::new().spawn(move || {
            let _ = tx.send(read_output(stdout));
        })?;
        let remaining = || {
            let duration = deadline.saturating_duration_since(Instant::now());
            if scope.cancelled() || duration.is_zero() {
                return Err(Error::Timeout);
            }
            Ok(duration.min(Duration::from_millis(5)))
        };
        let output = loop {
            use std::sync::mpsc::RecvTimeoutError;
            match rx.recv_timeout(remaining()?) {
                Ok(result) => break result?,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(super::workers::disconnected()),
            }
        };
        loop {
            let interval = remaining()?;
            if let Some(status) = child.0.try_wait()? {
                if !status.success() {
                    return Err(Error::Platform(format!("sidecar failed: {status}")));
                }
                if writer.is_finished() {
                    writer
                        .join()
                        .map_err(|_| super::workers::disconnected())??;
                    return Ok(output);
                }
            }
            thread::sleep(interval);
        }
    }
}

fn read_output(stdout: impl Read) -> Outcome<String> {
    let mut bytes = Vec::new();
    stdout
        .take(JSON_BYTE_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > JSON_BYTE_LIMIT {
        return Err(Error::InvalidRequest(
            "sidecar output exceeds 10 MiB".into(),
        ));
    }
    String::from_utf8(bytes).map_err(|_| Error::Io("sidecar output is not UTF-8".into()))
}

// Covers cancellation, timeouts, pipe errors and partial thread startup alike.
struct Reap(Child);

impl Drop for Reap {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_key_and_timeout_boundaries() {
        for key in [
            "",
            "..",
            "../sh",
            "/bin/echo",
            "a/b",
            "a\\b",
            "a\0b",
            "é",
            "a.b",
            &"a".repeat(65),
        ] {
            assert!(matches!(
                Request::new(key.into(), String::new(), 1),
                Err(Error::InvalidRequest(_))
            ));
        }
        for ms in [0, -1, 120001] {
            assert!(matches!(
                Request::new("ok".into(), String::new(), ms),
                Err(Error::InvalidRequest(_))
            ));
        }
        for ms in [1, 120000] {
            assert!(Request::new("aB_-1234".repeat(8), String::new(), ms).is_ok());
        }
    }

    #[test]
    fn real_helper_protocol_and_cleanup() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let request =
            |input: &str, ms| Request::new("test_helper".into(), input.into(), ms).unwrap();
        let scope = Cancellation::new(None);
        let run = |input, ms| request(input, ms).run_in(root, &scope);
        assert!(matches!(run("", 1000), Err(Error::NotFound)));
        let binary = root
            .join("test_helper")
            .with_extension(std::env::consts::EXE_EXTENSION);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &binary).unwrap();
            assert!(matches!(run("", 1000), Err(Error::PermissionDenied)));
            std::fs::remove_file(&binary).unwrap();
        }
        let source = root.join("helper.rs");
        std::fs::write(
            &source,
            r#"
            use std::io::{Read, Write};
            fn main() {
                let mut text = String::new();
                std::io::stdin().read_to_string(&mut text).unwrap();
                match text.as_str() {
                    "fail" => std::process::exit(3),
                    "stall" | "large" => {
                        let pid = std::env::current_exe().unwrap().with_extension("pid");
                        std::fs::write(pid, std::process::id().to_string()).unwrap();
                        if text == "large" {
                            std::io::stdout().write_all(&vec![b'x'; 10 * 1024 * 1024 + 1]).unwrap();
                        }
                        std::thread::sleep(std::time::Duration::from_secs(60));
                    }
                    _ => print!("{text}"),
                }
            }
        "#,
        )
        .unwrap();
        assert!(
            Command::new("rustc")
                .arg(source)
                .arg("-o")
                .arg(&binary)
                .status()
                .unwrap()
                .success()
        );
        let text = "a\n你好\0".repeat(32768);
        assert_eq!(run(&text, 5000).unwrap(), text);
        assert!(matches!(run("fail", 5000), Err(Error::Platform(_))));
        let pid = binary.with_extension("pid");
        let reaped = || {
            let id: i32 = std::fs::read_to_string(&pid).unwrap().parse().unwrap();
            #[cfg(unix)]
            {
                // Signal zero only checks existence, including zombie processes.
                assert_eq!(unsafe { libc::kill(id, 0) }, -1);
                assert_eq!(
                    std::io::Error::last_os_error().raw_os_error(),
                    Some(libc::ESRCH)
                );
            }
            #[cfg(not(unix))]
            assert!(id > 0);
            std::fs::remove_file(&pid).unwrap();
        };
        assert!(matches!(run("stall", 500), Err(Error::Timeout)));
        reaped();
        assert!(matches!(run("large", 5000), Err(Error::InvalidRequest(_))));
        reaped();
        thread::scope(|threads| {
            let pending = threads.spawn(|| run("stall", 5000));
            let until = Instant::now() + Duration::from_secs(3);
            while !pid.exists() {
                assert!(Instant::now() < until);
                thread::yield_now();
            }
            scope.cancel();
            assert!(matches!(pending.join().unwrap(), Err(Error::Timeout)));
            assert!(Instant::now() < until);
        });
        reaped();
    }
}
