//! Keeps laps on disk. Each lap is 1 file with 2 lines of JSON: the metadata, then the channels.
//! At startup the app reads only the first line of each file.

use crate::recorder::{Lap, LapMeta};
use anyhow::{Context, Result, bail};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;

pub struct Store {
    dir: PathBuf,
    laps: Vec<LapMeta>,
}

impl Store {
    pub fn open(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
        let mut laps = vec![];
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().is_none_or(|e| e != "lap") {
                continue;
            }
            let mut line = String::new();
            let read = fs::File::open(&path).and_then(|f| BufReader::new(f).read_line(&mut line));
            match read.map_err(anyhow::Error::from).and_then(|_| Ok(serde_json::from_str::<LapMeta>(&line)?)) {
                // The file name is the id, also if the user copied or renamed the file.
                Ok(mut meta) => {
                    meta.id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    laps.push(meta);
                }
                Err(e) => eprintln!("warning: skipped {}: {e}", path.display()),
            }
        }
        laps.sort_by_key(|m| m.recorded_at);
        Ok(Self { dir, laps })
    }

    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }

    /// Oldest first.
    pub fn laps(&self) -> &[LapMeta] {
        &self.laps
    }

    pub fn add(&mut self, mut lap: Lap) -> Result<LapMeta> {
        let mut n = lap.meta.recorded_at;
        while self.laps.iter().any(|m| m.id == n.to_string()) {
            n += 1;
        }
        lap.meta.id = n.to_string();
        let text = format!("{}\n{}\n", serde_json::to_string(&lap.meta)?, serde_json::to_string(&lap.channels)?);
        // Rename at the end, so that a crash cannot leave a partial lap.
        let tmp = self.dir.join(format!("{n}.tmp"));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, self.dir.join(format!("{n}.lap")))?;
        let at = self.laps.partition_point(|m| m.recorded_at <= lap.meta.recorded_at);
        self.laps.insert(at, lap.meta.clone());
        Ok(lap.meta)
    }

    /// Returns `{"meta":…,"channels":…}` as text.
    pub fn read(&self, id: &str) -> Result<Option<String>> {
        // Only known ids become paths.
        let Some(meta) = self.laps.iter().find(|m| m.id == id) else { return Ok(None) };
        let text = fs::read_to_string(self.dir.join(format!("{id}.lap")))?;
        let Some((_, channels)) = text.split_once('\n') else { bail!("lap {id} has no channels") };
        Ok(Some(format!("{{\"meta\":{},\"channels\":{}}}", serde_json::to_string(meta)?, channels.trim())))
    }

    pub fn delete(&mut self, id: &str) -> Result<bool> {
        let Some(i) = self.laps.iter().position(|m| m.id == id) else { return Ok(false) };
        fs::remove_file(self.dir.join(format!("{id}.lap")))?;
        self.laps.remove(i);
        Ok(true)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::recorder::Channels;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// An empty folder that the test removes at the end.
    pub struct TestDir(pub PathBuf);
    impl TestDir {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            Self(std::env::temp_dir().join(format!("am-telemetry-test-{}-{n}", std::process::id())))
        }
    }
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn small_lap(recorded_at: u64) -> Lap {
        let meta = LapMeta { recorded_at, time: 90.0, track_length: 4000.0, ..Default::default() };
        let mut json = serde_json::to_value(Channels::default()).unwrap();
        for v in json.as_object_mut().unwrap().values_mut() {
            *v = serde_json::json!([1.0, 2.0]);
        }
        Lap { meta, channels: serde_json::from_value(json).unwrap() }
    }

    #[test]
    fn keeps_laps_after_a_restart() {
        let dir = TestDir::new();
        let mut store = Store::open(dir.0.clone()).unwrap();
        let a = store.add(small_lap(5)).unwrap();
        let b = store.add(small_lap(5)).unwrap();
        assert_ne!(a.id, b.id);
        assert!(store.delete(&a.id).unwrap() && !store.delete(&a.id).unwrap());
        let store = Store::open(dir.0.clone()).unwrap();
        assert_eq!(store.laps(), std::slice::from_ref(&b));
        let back: Lap = serde_json::from_str(&store.read(&b.id).unwrap().unwrap()).unwrap();
        assert_eq!(back.channels, small_lap(5).channels);
    }

    #[test]
    fn keeps_the_oldest_lap_first() {
        let dir = TestDir::new();
        let mut store = Store::open(dir.0.clone()).unwrap();
        for at in [30, 10, 20] {
            store.add(small_lap(at)).unwrap();
        }
        let order = |s: &Store| s.laps().iter().map(|m| m.recorded_at).collect::<Vec<_>>();
        assert_eq!(order(&store), [10, 20, 30]);
        assert_eq!(order(&Store::open(dir.0.clone()).unwrap()), [10, 20, 30]);
    }

    #[test]
    fn a_damaged_file_does_not_hide_the_other_laps() {
        let dir = TestDir::new();
        Store::open(dir.0.clone()).unwrap().add(small_lap(1)).unwrap();
        fs::write(dir.0.join("bad.lap"), "{").unwrap();
        fs::write(dir.0.join("bytes.lap"), [0xff, 0xfe]).unwrap();
        fs::write(dir.0.join("notes.txt"), "x").unwrap();
        assert_eq!(Store::open(dir.0.clone()).unwrap().laps().len(), 1);
    }

    #[test]
    fn does_not_read_files_outside_the_folder() {
        let dir = TestDir::new();
        let store = Store::open(dir.0.clone()).unwrap();
        assert!(store.read("../secret").unwrap().is_none());
    }
}
