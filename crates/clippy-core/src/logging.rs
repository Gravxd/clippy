use crate::config::AppConfig;
use chrono::Local;
use parking_lot::Mutex;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::fmt::MakeWriter;

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024; // 5 MB per log file (keeps 1 .prev backup)

pub fn logs_dir() -> PathBuf {
    AppConfig::app_data_dir().join("logs")
}

#[derive(Clone)]
struct SharedLogFile {
    file: Arc<Mutex<File>>,
}

struct SharedLogGuard<'a> {
    file: &'a Mutex<File>,
}

impl Write for SharedLogGuard<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut f = self.file.lock();
        f.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut f = self.file.lock();
        f.flush()
    }
}

impl<'a> MakeWriter<'a> for SharedLogFile {
    type Writer = SharedLogGuard<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        SharedLogGuard { file: &self.file }
    }
}

/// Initializes rotating file logging inside `%APPDATA%\Clippy\Clippy\data\logs\<app_name>.log`
/// and registers a panic hook that writes crash reports to `crash.log`.
pub fn init_file_logging(app_name: &str) {
    let dir = logs_dir();
    let _ = fs::create_dir_all(&dir);

    let log_path = dir.join(format!("{app_name}.log"));
    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() >= MAX_LOG_BYTES {
            let prev = dir.join(format!("{app_name}.prev.log"));
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(&log_path, &prev);
        }
    }

    // Install crash panic hook so unexpected panics are always captured cleanly
    let crash_dir = dir.clone();
    let proc_label = app_name.to_string();
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let thread_name = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let bt = std::backtrace::Backtrace::force_capture();
        let report = format!(
            "=== CRASH [{ts}] ({proc_label} / thread: {thread_name}) ===\nLocation: {location}\nMessage:  {payload}\nBacktrace:\n{bt}\n\n"
        );
        if let Ok(mut f) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(crash_dir.join("crash.log"))
        {
            let _ = f.write_all(report.as_bytes());
        }
        prev_hook(info);
    }));

    if let Ok(file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        let writer = SharedLogFile {
            file: Arc::new(Mutex::new(file)),
        };
        let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            "clippy_background=info,clippy_daemon=info,clippy_core=info,clippy_ui=info,clippy_ui_lib=info".into()
        });
        let _ = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_ansi(false)
            .with_writer(writer)
            .try_init();
    } else {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                    "clippy_background=info,clippy_daemon=info,clippy_core=info,clippy_ui=info,clippy_ui_lib=info".into()
                }),
            )
            .try_init();
    }
}
