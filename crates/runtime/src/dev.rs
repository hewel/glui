use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use glui_bytecode::Package;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tempfile::TempDir;

use crate::{app, load, staging};

const POLL: Duration = Duration::from_millis(50);

enum Change {
    Source,
    Project,
    Stop,
}

pub(crate) struct Updates {
    results: Option<Receiver<Result<Package>>>,
    pending: Option<(Instant, Package)>,
    process: Arc<Mutex<Process>>,
    changes: Sender<Change>,
    worker: Option<thread::JoinHandle<()>>,
    next_poll: Instant,
}

impl Updates {
    pub(crate) fn deadline(&self) -> Instant {
        self.next_poll
    }

    pub(crate) fn poll(&mut self, busy: bool) -> Option<Result<Package>> {
        let now = Instant::now();
        self.next_poll = now + POLL;
        if let Some(result) = self.results.as_ref()?.try_iter().last() {
            self.pending = None;
            match result {
                Ok(package) => self.pending = Some((now, package)),
                Err(error) => return Some(Err(error)),
            }
        }
        let (received, _) = self.pending.as_ref()?;
        if busy {
            if received.elapsed() < Duration::from_secs(2) {
                return None;
            }
            self.pending = None;
            return Some(Err(anyhow::anyhow!(
                "Reload paused: storage is still busy. Save again after pending writes finish."
            )));
        }
        self.pending.take().map(|(_, package)| Ok(package))
    }
}

impl Drop for Updates {
    fn drop(&mut self) {
        let _ = self.changes.send(Change::Stop);
        drop(self.results.take());
        {
            let mut process = self.process.lock().unwrap();
            process.stopping = true;
            if let Some(child) = process.child.as_mut() {
                let _ = child.kill();
            }
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[derive(Default)]
struct Process {
    child: Option<Child>,
    stopping: bool,
}

// A compiler process owns its own typed-module cache. The worker is also the
// only reader of its staging files, so partial builds cannot reach the window.
struct Compiler {
    process: Arc<Mutex<Process>>,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    stage: TempDir,
}

impl Drop for Compiler {
    fn drop(&mut self) {
        if let Some(mut child) = self.process.lock().unwrap().child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn watch(project: &Path, source_only: bool, tx: Sender<Change>) -> Result<RecommendedWatcher> {
    let src = project.join("src");
    let root = src.clone();
    let assets = project.join("priv");
    let watched_assets = assets.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let event = match event {
            Ok(event) if !matches!(event.kind, EventKind::Access(_)) => event,
            Ok(_) => return,
            Err(error) => {
                eprintln!("Glui watcher: {error}");
                return;
            }
        };
        for path in event.paths {
            if path.starts_with(&root) && path.extension().is_some_and(|e| e == "gleam") {
                let _ = tx.send(if source_only {
                    Change::Source
                } else {
                    Change::Project
                });
                break;
            }
            if path.starts_with(&watched_assets) {
                let _ = tx.send(Change::Project);
                break;
            }
            if path
                .file_name()
                .is_some_and(|f| f == "gleam.toml" || f == "manifest.toml")
            {
                let _ = tx.send(Change::Project);
                break;
            }
        }
    })?;
    watcher.watch(project, RecursiveMode::NonRecursive)?;
    watcher.watch(&src, RecursiveMode::Recursive)?;
    if assets.is_dir() {
        watcher.watch(&assets, RecursiveMode::Recursive)?;
    }
    Ok(watcher)
}

impl Compiler {
    fn start(
        binary: &Path,
        project: &Path,
        entry: &str,
        changes: &Sender<Change>,
        dependencies: &mut Vec<RecommendedWatcher>,
        process: &Arc<Mutex<Process>>,
    ) -> Result<Self> {
        let config = staging::config(project)?;
        let stage = staging::stage(project, &config, |src, dest| {
            link_directory(src, dest)?;
            Ok(())
        })?;
        let dir = stage.path();
        let mut visited = std::collections::HashSet::from([staging::dependency_path(project)?]);
        let mut packages = vec![(true, config)];
        dependencies.clear();
        while let Some((is_root, config)) = packages.pop() {
            for name in ["dependencies", "dev-dependencies"] {
                if name == "dev-dependencies" && !is_root {
                    continue;
                }
                let Some(deps) = config.get(name).and_then(|d| d.as_table()) else {
                    continue;
                };
                for dep in deps.values() {
                    let Some(path) = dep.get("path").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    // staging::config already resolved each dependency against its package.
                    if visited.insert(path.to_owned()) {
                        let path = Path::new(path);
                        dependencies.push(watch(path, false, changes.clone())?);
                        packages.push((false, staging::config(path)?));
                    }
                }
            }
        }
        let mut guard = process.lock().unwrap();
        if guard.stopping {
            bail!("development session closed");
        }
        let mut child = Command::new(binary)
            .arg("check")
            .current_dir(dir)
            .env("GLUI_ENTRY", entry)
            .env("GLUI_DEV", "1")
            .env("GLUI_PRIV_DIR", project.join("priv"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let output = BufReader::new(child.stdout.take().expect("piped compiler stdout"));
        let input = child.stdin.take().expect("piped compiler stdin");
        guard.child = Some(child);
        Ok(Self {
            process: Arc::clone(process),
            input,
            output,
            stage,
        })
    }

    fn compile(&mut self, incremental: bool) -> Result<Package> {
        if incremental {
            self.input.write_all(b"check\n")?;
        }
        let mut line = String::new();
        loop {
            line.clear();
            if self.output.read_line(&mut line)? == 0 {
                bail!("Gleam compiler exited before delivering a package");
            }
            match line.trim() {
                "@glui:ready" => return load(&self.stage.path().join("application.glui")),
                "@glui:error" => {
                    let dir = self.stage.path();
                    let diagnostic = fs::read_to_string(dir.join("diagnostic.txt"))?;
                    return Err(anyhow::Error::msg(
                        diagnostic.replace(&format!("{}/", dir.display()), ""),
                    ));
                }
                _ => eprint!("{line}"),
            }
        }
    }
}

#[cfg(windows)]
use junction::create as link_directory;
#[cfg(unix)]
use std::os::unix::fs::symlink as link_directory;

pub(crate) fn run(
    binary: PathBuf,
    project: PathBuf,
    entry: String,
    hosts: crate::HostRegistry,
    options: crate::RunOptions,
) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let (out, results) = mpsc::sync_channel(1);
    let process = Arc::new(Mutex::new(Process::default()));
    let running = Arc::clone(&process);
    let mut files = watch(&project, true, tx.clone())?;
    let changes = tx.clone();
    let worker = thread::spawn(move || {
        let mut compiler = None;
        let mut dependencies = Vec::new();
        loop {
            let result = (|| {
                let incremental = compiler.is_some();
                if !incremental {
                    compiler = Some(Compiler::start(
                        &binary,
                        &project,
                        &entry,
                        &tx,
                        &mut dependencies,
                        &running,
                    )?);
                }
                compiler
                    .as_mut()
                    .expect("started compiler")
                    .compile(incremental)
            })();
            if result.is_err() {
                // A partial type check may have written interfaces without
                // returning the matching typed bodies. Start clean on recovery.
                compiler = None;
            }
            if out.send(result).is_err() {
                return;
            }
            let _keep_watching = &files;
            let mut change = rx.recv().ok();
            while let Some(update) = change {
                match update {
                    Change::Stop => return,
                    Change::Project => {
                        compiler = None;
                        // New priv/ directories need a recursive watch as well.
                        if let Ok(updated) = watch(&project, true, tx.clone()) {
                            files = updated;
                        }
                    }
                    Change::Source => (),
                }
                change = rx.recv_timeout(Duration::from_millis(40)).ok();
            }
        }
    });
    let updates = Updates {
        results: Some(results),
        process,
        pending: None,
        changes,
        worker: Some(worker),
        next_poll: Instant::now() + POLL,
    };
    let package = loop {
        match updates
            .results
            .as_ref()
            .expect("live compiler")
            .recv()
            .context("compiler worker stopped")?
        {
            Ok(package) => break package,
            Err(error) => eprintln!("{error:#}\nGlui: waiting for a source change"),
        }
    };
    app::run(package, Some(updates), hosts, options)
}
