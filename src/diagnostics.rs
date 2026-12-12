use std::{fs, io::Write, time::SystemTime};

pub(crate) fn report(namespace: &str, message: &str) {
    eprintln!("Gleam UI: {message}");
    write(namespace, "runtime");
}

// Native Vello reports an unavailable adapter by panicking inside resume.
// Only the thread doing that recoverable probe should bypass crash reporting.
#[cfg(feature = "gpu")]
thread_local! {
    static PROBING_GPU: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(feature = "gpu")]
pub(crate) fn probe_gpu<T>(probe: impl FnOnce() -> Option<T>) -> Option<T> {
    let previous = PROBING_GPU.replace(true);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(probe));
    PROBING_GPU.set(previous);
    result.ok().flatten()
}

pub(crate) fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        #[cfg(feature = "gpu")]
        if PROBING_GPU.get() {
            return;
        }
        if let Some(place) = info.location() {
            write(
                "host",
                &format!("{}:{}:{}", place.file(), place.line(), place.column()),
            );
        } else {
            write("host", "panic");
        }
        previous(info);
    }));
}

// Reports are opt-in. No model, expression values, HTTP payloads, paths from
// the application or stack locals are serialized. Use atomic replacement and
// bounded retention even when a recurring timer repeatedly fails.
fn write(namespace: &str, location: &str) {
    let Some(dir) = std::env::var_os("GLEAM_UI_REPORT_DIR") else {
        return;
    };
    let dir = std::path::Path::new(&dir);
    let Ok(()) = fs::create_dir_all(dir) else {
        return;
    };
    let Ok(mut file) = tempfile::NamedTempFile::new_in(dir) else {
        return;
    };
    let time = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let record = serde_json::json!({"version":env!("CARGO_PKG_VERSION"),"application":namespace,"location":location,"time":time,"os":std::env::consts::OS,"arch":std::env::consts::ARCH});
    if writeln!(file, "{record}").is_ok() {
        let _ = file.persist(dir.join(format!("gleam-ui-{}.json", time % 8)));
    }
}
