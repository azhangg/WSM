use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Rotating line-oriented log file used for the child's stdout/stderr.
pub struct LogSink {
    path: PathBuf,
    enabled: bool,
    rotate: bool,
    rotate_online: bool,
    rotate_bytes: u64,
    rotate_seconds: u64,
    rotate_keep: u32,
    timestamps: bool,
    file: Option<File>,
    bytes: u64,
    opened: Instant,
}

impl LogSink {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        path: &str,
        rotate: bool,
        rotate_online: bool,
        rotate_bytes: u64,
        rotate_seconds: u64,
        rotate_keep: u32,
        timestamps: bool,
    ) -> Self {
        let trimmed = path.trim();
        Self {
            path: PathBuf::from(trimmed),
            enabled: !trimmed.is_empty(),
            rotate,
            rotate_online,
            rotate_bytes,
            rotate_seconds,
            rotate_keep,
            timestamps,
            file: None,
            bytes: 0,
            opened: Instant::now(),
        }
    }

    pub fn write_line(&mut self, line: &str) {
        if !self.enabled {
            return;
        }
        if self.rotate && self.rotate_online && self.should_rotate() {
            self.rotate_now();
        }
        let res: std::io::Result<()> = (|| {
            if self.file.is_none() {
                self.open()?;
            }
            let f = self.file.as_mut().unwrap();
            let mut buf = String::with_capacity(line.len() + 40);
            if self.timestamps {
                use std::fmt::Write as _;
                let _ = write!(
                    buf,
                    "[{}] ",
                    chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f")
                );
            }
            buf.push_str(line);
            buf.push_str("\r\n");
            f.write_all(buf.as_bytes())?;
            self.bytes += buf.len() as u64;
            Ok(())
        })();
        if res.is_err() {
            // Drop the broken handle; the next write retries opening the file.
            self.file = None;
        }
    }

    /// Called when the child exits; rotates non-online logs if due.
    pub fn on_child_exit(&mut self) {
        if !self.enabled {
            return;
        }
        let _ = self.file.as_mut().map(|f| f.flush());
        if self.rotate && !self.rotate_online && self.should_rotate() {
            self.rotate_now();
        }
    }

    fn should_rotate(&self) -> bool {
        let by_size = self.rotate_bytes > 0 && self.bytes >= self.rotate_bytes;
        let by_time = self.rotate_seconds > 0 && self.opened.elapsed().as_secs() >= self.rotate_seconds;
        by_size || by_time
    }

    fn open(&mut self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        self.file = Some(f);
        self.bytes = 0;
        self.opened = Instant::now();
        Ok(())
    }

    fn rotate_now(&mut self) {
        self.file = None;
        if !self.path.exists() {
            return;
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        let stem = self
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "log".into());
        let ext = self
            .path
            .extension()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "log".into());
        let dir = self.path.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut target = dir.join(format!("{stem}.{stamp}.{ext}"));
        let mut n = 1;
        while target.exists() {
            target = dir.join(format!("{stem}.{stamp}-{n}.{ext}"));
            n += 1;
        }
        if std::fs::rename(&self.path, &target).is_err() {
            return;
        }
        self.bytes = 0;
        self.prune(&dir, &stem, &ext);
    }

    fn prune(&self, dir: &Path, stem: &str, ext: &str) {
        if self.rotate_keep == 0 {
            return;
        }
        let prefix = format!("{stem}.");
        let suffix = format!(".{ext}");
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut rotated: Vec<(String, PathBuf)> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with(&prefix) && name.ends_with(&suffix) {
                    Some((name, e.path()))
                } else {
                    None
                }
            })
            .collect();
        rotated.sort_by(|a, b| a.0.cmp(&b.0));
        let keep = self.rotate_keep as usize;
        if rotated.len() > keep {
            for (_, p) in rotated.drain(..rotated.len() - keep) {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}
