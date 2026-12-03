//! Ctrl+Z in the Library (3 Dec 2026): puts the last deleted pictures back from the trash. Every delete in the
//! Library remembers where trash() moved each file or capture folder; Ctrl+Z moves the newest batch back to where it
//! was. Linux: the freedesktop trash (files/ + info/*.trashinfo). Windows: the Recycle Bin keeps a "$R..." copy and a
//! "$I..." record with the old path next to it, in <drive>\$Recycle.Bin\<user's SID>\ - find_in_bin() reads those.
//! The list lives as long as the Library window; closing it ends the undo (the pictures stay in the trash).
//! No Slint here.

use std::path::{Path, PathBuf};

/// One thing trash() moved: from where, to where, and the trash's own note about it (removed when put back)
#[derive(Clone, Debug, PartialEq)]
pub struct Trashed {
    pub from: PathBuf,
    /// None = moved, but where to was not found (Windows: no record in the Recycle Bin) - can't be put back
    pub at: Option<PathBuf>,
    pub info: Option<PathBuf>,
}

/// One delete in the Library = one Ctrl+Z
#[derive(Default, Debug)]
pub struct Step {
    /// the Library keys of what went (capture ids / file paths) - selected again after Ctrl+Z
    pub keys: Vec<String>,
    /// capture ids among them: the running Lasso must stop ignoring them
    pub ids: Vec<String>,
    pub moved: Vec<Trashed>,
}

/// The newest delete last; older ones drop off after MAX
#[derive(Default)]
pub struct Undo {
    steps: Vec<Step>,
}

const MAX: usize = 30;

impl Undo {
    pub fn push(&mut self, s: Step) {
        if s.moved.is_empty() {
            return;
        }
        self.steps.push(s);
        if self.steps.len() > MAX {
            self.steps.remove(0);
        }
    }

    pub fn pop(&mut self) -> Option<Step> {
        self.steps.pop()
    }
}

/// Moves one thing back where it was. A file that's there again by now is never overwritten.
pub fn put_back(t: &Trashed) -> Result<(), String> {
    let name = t.from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let Some(at) = &t.at else { return Err(format!("{name}: not found in the trash")) };
    if t.from.exists() {
        return Err(format!("{name} is there again already"));
    }
    if !at.exists() {
        return Err(format!("{name}: not in the trash any more"));
    }
    if let Some(dir) = t.from.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if std::fs::rename(at, &t.from).is_err() {
        // the trash on another disk than the picture (Linux: copied there): copy back, then remove the trash copy
        if at.is_dir() {
            return Err(format!("{name}: can't move it back"));
        }
        std::fs::copy(at, &t.from).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(at);
    }
    if let Some(i) = &t.info {
        let _ = std::fs::remove_file(i);
    }
    Ok(())
}

/// Puts a whole step back. Returns how many came back and the first problem, if any.
pub fn put_back_step(s: &Step) -> (usize, Option<String>) {
    let mut n = 0;
    let mut err = None;
    for t in &s.moved {
        match put_back(t) {
            Ok(()) => n += 1,
            Err(e) => {
                if err.is_none() {
                    err = Some(e);
                }
            }
        }
    }
    (n, err)
}

/// The old path in a Recycle Bin "$I" record: version 1 (Vista to 8.1: 260 UTF-16 units after 24 bytes) or
/// version 2 (Windows 10+: a length at byte 24, the path from byte 28).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn parse_recycle_record(b: &[u8]) -> Option<String> {
    if b.len() < 24 {
        return None;
    }
    let ver = u64::from_le_bytes(b[0..8].try_into().ok()?);
    let units: Vec<u16> = match ver {
        1 => b.get(24..24 + 520)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(),
        2 => {
            let n = u32::from_le_bytes(b.get(24..28)?.try_into().ok()?) as usize;
            b.get(28..28 + n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
        }
        _ => return None,
    };
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16(&units[..end]).ok()
}

/// When the record says the thing was deleted (Windows FILETIME, 100 ns since 1601) - the newest one wins
#[cfg_attr(not(windows), allow(dead_code))]
fn record_time(b: &[u8]) -> u64 {
    b.get(16..24).and_then(|x| x.try_into().ok()).map(u64::from_le_bytes).unwrap_or(0)
}

/// Looks through every Recycle Bin folder we may read under `bin` (<drive>\$Recycle.Bin) for the newest "$I"
/// record of `orig`; returns the "$R" copy and the record. Windows paths: case doesn't count.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn find_in_bin(bin: &Path, orig: &str) -> Option<(PathBuf, PathBuf)> {
    let want = orig.replace('/', "\\").to_lowercase();
    let mut best: Option<(u64, PathBuf, PathBuf)> = None;
    for user in std::fs::read_dir(bin).ok()?.flatten() {
        // other users' folders can't be opened: skipped
        let Ok(rd) = std::fs::read_dir(user.path()) else { continue };
        for f in rd.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            let Some(rest) = name.strip_prefix("$I") else { continue };
            let Ok(b) = std::fs::read(f.path()) else { continue };
            let Some(p) = parse_recycle_record(&b) else { continue };
            if p.replace('/', "\\").to_lowercase() != want {
                continue;
            }
            let r = user.path().join(format!("$R{rest}"));
            if !r.exists() {
                continue;
            }
            let t = record_time(&b);
            if best.as_ref().map(|(bt, _, _)| t >= *bt).unwrap_or(true) {
                best = Some((t, r, f.path()));
            }
        }
    }
    best.map(|(_, r, i)| (r, i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lasso-undo-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn record_v2(path: &str, time: u64) -> Vec<u8> {
        let units: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut b = vec![];
        b.extend(2u64.to_le_bytes());
        b.extend(1234u64.to_le_bytes());
        b.extend(time.to_le_bytes());
        b.extend((units.len() as u32).to_le_bytes());
        for u in units {
            b.extend(u.to_le_bytes());
        }
        b
    }

    #[test]
    fn a_file_and_a_folder_come_back_and_the_note_goes() {
        let d = scratch("back");
        let trash = d.join("Trash/files");
        let info = d.join("Trash/info");
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::create_dir_all(&info).unwrap();
        std::fs::write(trash.join("shot.png"), b"png").unwrap();
        std::fs::write(info.join("shot.png.trashinfo"), b"x").unwrap();
        std::fs::create_dir_all(trash.join("cap-1")).unwrap();
        std::fs::write(trash.join("cap-1/state.json"), b"{}").unwrap();
        let step = Step {
            keys: vec!["k".into()],
            ids: vec![],
            moved: vec![
                Trashed { from: d.join("Pictures/shot.png"), at: Some(trash.join("shot.png")), info: Some(info.join("shot.png.trashinfo")) },
                Trashed { from: d.join("library/cap-1"), at: Some(trash.join("cap-1")), info: None },
            ],
        };
        assert_eq!(put_back_step(&step), (2, None));
        assert_eq!(std::fs::read(d.join("Pictures/shot.png")).unwrap(), b"png");
        assert!(d.join("library/cap-1/state.json").exists());
        assert!(!info.join("shot.png.trashinfo").exists());
        // a second Ctrl+Z of the same thing: nothing is in the trash any more, nothing breaks
        assert_eq!(put_back_step(&step).0, 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn never_overwrites_a_file_that_is_back() {
        let d = scratch("over");
        std::fs::write(d.join("in-trash.png"), b"old").unwrap();
        std::fs::write(d.join("shot.png"), b"new").unwrap();
        let t = Trashed { from: d.join("shot.png"), at: Some(d.join("in-trash.png")), info: None };
        assert!(put_back(&t).is_err());
        assert_eq!(std::fs::read(d.join("shot.png")).unwrap(), b"new");
        assert!(put_back(&Trashed { from: d.join("x.png"), at: None, info: None }).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn undo_keeps_the_newest_steps() {
        let mut u = Undo::default();
        u.push(Step::default());
        assert!(u.pop().is_none());
        for i in 0..40 {
            u.push(Step { keys: vec![format!("{i}")], ids: vec![], moved: vec![Trashed { from: PathBuf::from("a"), at: None, info: None }] });
        }
        assert_eq!(u.pop().unwrap().keys, vec!["39".to_string()]);
        let mut n = 1;
        while u.pop().is_some() {
            n += 1;
        }
        assert_eq!(n, MAX);
    }

    #[test]
    fn reads_both_kinds_of_recycle_records() {
        assert_eq!(parse_recycle_record(&record_v2("C:\\Shots\\Lasso\\shot.png", 5)).as_deref(), Some("C:\\Shots\\Lasso\\shot.png"));
        let mut v1 = vec![];
        v1.extend(1u64.to_le_bytes());
        v1.extend(0u64.to_le_bytes());
        v1.extend(0u64.to_le_bytes());
        let mut units: Vec<u16> = "D:\\pics\\a.png".encode_utf16().collect();
        units.resize(260, 0);
        for u in units {
            v1.extend(u.to_le_bytes());
        }
        assert_eq!(parse_recycle_record(&v1).as_deref(), Some("D:\\pics\\a.png"));
        assert_eq!(parse_recycle_record(b"short"), None);
        assert_eq!(parse_recycle_record(&[9u8; 40]), None);
    }

    #[test]
    fn finds_the_newest_record_of_a_path() {
        let d = scratch("bin");
        let me = d.join("S-1-5-21-me");
        std::fs::create_dir_all(&me).unwrap();
        let path = "C:\\Shots\\Lasso\\shot.png";
        // an older delete of the same name, a newer one, and another picture
        std::fs::write(me.join("$IAAA.png"), record_v2(path, 100)).unwrap();
        std::fs::write(me.join("$RAAA.png"), b"old").unwrap();
        std::fs::write(me.join("$IBBB.png"), record_v2(&path.to_uppercase(), 200)).unwrap();
        std::fs::write(me.join("$RBBB.png"), b"new").unwrap();
        std::fs::write(me.join("$ICCC.png"), record_v2("C:\\other.png", 300)).unwrap();
        std::fs::write(me.join("$RCCC.png"), b"other").unwrap();
        let (r, i) = find_in_bin(&d, path).unwrap();
        assert_eq!(r, me.join("$RBBB.png"));
        assert_eq!(i, me.join("$IBBB.png"));
        assert!(find_in_bin(&d, "C:\\nothing.png").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
