//! The files of an update on Windows that looks like a restart. The setup writes the new version into a folder of its own next to the
//! running one (`update-<pid>`, hooks.nsh "/SWAP="), the new program has to start there once, and then the files change places by
//! renaming: Windows allows that for a program that runs. Until then not one file of the installed version is touched.
//!
//! Never a mix of two versions: before the first rename `update-swap.txt` says what goes where. A rename that fails puts everything
//! back, and after a power cut in the middle the next start does (`mend`). The main program is the last file, so the one that starts is
//! the old one until all others are there.
//!
//! Lasso and Aimdot have the same file: a change here goes into the other one too (Lasso src/updswap.rs, Aimdot core/src/updswap.rs).
//! Only std in it. Echo has its own, for more and bigger files.
#![cfg_attr(not(windows), allow(dead_code))]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant, SystemTime};

/// the new version's folder: this + the number of the process that wants it
const STAGE: &str = "update-";
/// the setup's last step in that folder: how many files it wrote
const READY: &str = "ready.txt";
/// the new program's first sign, in the same folder
pub const HERE: &str = "here.txt";
const NOTE: &str = "update-swap.txt";
/// a setup that can do this has it in its version details (hooks.nsh)
const MARK: &str = "SonelaSwap1";
const ROOM: u64 = 300_000_000;
const SETUP_MAX: Duration = Duration::from_secs(3 * 60);
const START_MAX: Duration = Duration::from_secs(60);
/// a file in use (a virus scanner looks at the new one) is waited for this long
const HELD_MAX: Duration = Duration::from_secs(20);
/// one rename is tried for two seconds
const TRIES: u32 = if cfg!(test) { 3 } else { 20 };

pub struct App {
    /// its name in Windows' list of programs
    pub name: &'static str,
    /// the main program: the last file that changes places
    pub exe: &'static str,
    /// the other programs of this app
    pub others: &'static [&'static str],
}

#[derive(Debug, PartialEq)]
pub enum No {
    /// it didn't work on this PC: the setup can still go the old way
    Broken(String),
    /// the new version doesn't start here, or something took it away: no other way may bring it
    DoesNotStart(String),
}

/// Does this setup know the new way? An older one would close the app with nothing on the screen.
pub fn knows(setup: &[u8]) -> bool {
    let mark: Vec<u8> = MARK.encode_utf16().flat_map(u16::to_le_bytes).collect();
    setup[..setup.len().min(8 << 20)].windows(mark.len()).any(|w| w == mark)
}

/// May this update go the new way? Else why not, for the log. `free` = bytes on the app's drive, 0 = unknown.
pub fn way(knows: bool, off: bool, failed_before: bool, open: bool, free: u64) -> Result<(), &'static str> {
    match () {
        _ if !knows => Err("the setup is older"),
        _ if off => Err("the server switched the new way off"),
        _ if failed_before => Err("the new way failed for this version"),
        _ if open => Err("an exchange before this one isn't over"),
        _ if free != 0 && free < ROOM => Err("the drive is nearly full"),
        _ => Ok(()),
    }
}

/// is an exchange in this folder not over yet?
pub fn open(dir: &Path) -> bool {
    dir.join(NOTE).exists()
}

pub fn stage(dir: &Path) -> PathBuf {
    dir.join(format!("{STAGE}{}", std::process::id()))
}

// ----- the new version, ready next to the old one -----

/// The setup's files in `stage`, tried and really on the drive. Anything else than Ok takes the folder away again.
pub fn make_ready(app: &App, setup: &Path, dir: &Path, stage: &Path) -> Result<(), No> {
    let r = written(app, setup, dir, stage);
    if r.is_err() {
        let _ = std::fs::remove_dir_all(stage);
    }
    r
}

fn written(app: &App, setup: &Path, dir: &Path, stage: &Path) -> Result<(), No> {
    let _ = std::fs::remove_dir_all(stage);
    let mut c = Command::new(setup);
    c.args(["/S", "/UPDATE"]).arg(format!("/SWAP={}", stage.file_name().unwrap_or_default().to_string_lossy()));
    // NSIS wants the folder last and without quotes, also with a space in it
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut c, format!("/D={}", dir.display()));
    #[cfg(not(windows))]
    c.arg(format!("/D={}", dir.display()));
    let st = run(spawn(&mut c)?, SETUP_MAX).ok_or_else(|| No::Broken("the setup took too long".into()))?;
    if !st.success() {
        return Err(No::Broken(format!("the setup stopped ({st})")));
    }
    whole(app, stage)?;
    settle(app, stage)?;
    for exe in app.others.iter().chain([&app.exe]) {
        let mut c = Command::new(stage.join(exe));
        c.arg("--selftest");
        match run(without_boxes(|| spawn(&mut c))?, START_MAX) {
            Some(st) if st.success() => {}
            Some(st) => return Err(No::DoesNotStart(format!("{exe} ended with {st}"))),
            None => return Err(No::DoesNotStart(format!("{exe} didn't answer"))),
        }
    }
    settle(app, stage)
}

/// All files are there. One the app can't be without that is gone again although the setup came to its end was taken by something: written
/// over the installed one it would be taken there, too.
fn whole(app: &App, stage: &Path) -> Result<(), No> {
    let ready = std::fs::read_to_string(stage.join(READY)).ok().and_then(|t| t.trim().parse::<usize>().ok());
    let Some(wrote) = ready else { return Err(No::Broken("the setup didn't finish".into())) };
    if let Some(exe) = app.others.iter().chain([&app.exe]).find(|n| std::fs::metadata(stage.join(n)).map_or(0, |m| m.len()) == 0) {
        return Err(No::DoesNotStart(format!("{exe} is gone")));
    }
    let names = list(stage).map_err(No::Broken)?;
    if names.len() < wrote {
        return Err(No::Broken(format!("{} of {wrote} files are missing", wrote - names.len())));
    }
    Ok(())
}

/// Everything really on the drive before anything changes places, and nobody holds one of the files any more
fn settle(app: &App, stage: &Path) -> Result<(), No> {
    let t = Instant::now();
    for n in list(stage).map_err(No::Broken)? {
        loop {
            match std::fs::OpenOptions::new().write(true).open(stage.join(&n)).and_then(|f| f.sync_all()) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound || t.elapsed() >= HELD_MAX => return Err(No::Broken(format!("{n}: {e}"))),
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    }
    whole(app, stage)
}

/// the files in the folder, below it with /, without the two signs
fn list(at: &Path) -> Result<Vec<String>, String> {
    fn go(at: &Path, below: &str, out: &mut Vec<String>) -> std::io::Result<()> {
        for e in std::fs::read_dir(at)? {
            let e = e?;
            let name = format!("{below}{}", e.file_name().to_string_lossy());
            if e.file_type()?.is_dir() {
                go(&e.path(), &format!("{name}/"), out)?;
            } else if name != READY && name != HERE {
                out.push(name);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    go(at, "", &mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

// ----- starting programs -----

/// A file in use is tried again for a while. Blocked by a scanner or a company's rules, or no program at all, would be the same once
/// it's installed.
pub fn spawn(c: &mut Command) -> Result<Child, No> {
    let t = Instant::now();
    loop {
        match c.spawn() {
            Ok(child) => return Ok(child),
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) && t.elapsed() < HELD_MAX => std::thread::sleep(Duration::from_millis(500)),
            // in use, or no memory for it right now: that passes
            Err(e) if matches!(e.raw_os_error(), Some(8 | 14 | 32 | 33 | 1450 | 1455)) => return Err(No::Broken(format!("didn't start: {e}"))),
            Err(e) => return Err(No::DoesNotStart(format!("didn't start: {e}"))),
        }
    }
}

/// None = it took longer, and is ended
fn run(mut c: Child, max: Duration) -> Option<ExitStatus> {
    let t = Instant::now();
    while t.elapsed() < max {
        match c.try_wait() {
            Ok(Some(st)) => return Some(st),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let _ = c.kill();
    let _ = c.wait();
    None
}

/// The new program runs and has left its sign. One that ends before that, or takes longer, is ended.
pub fn got_there(mut child: Child, sign: &Path) -> Result<Child, No> {
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(None) if sign.exists() => return Ok(child),
            Ok(None) if t.elapsed() < START_MAX => std::thread::sleep(Duration::from_millis(50)),
            Ok(Some(st)) => return Err(No::DoesNotStart(format!("ended at its start ({st})"))),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(No::DoesNotStart("no sign of it".into()));
            }
        }
    }
}

/// What `f` starts ends at once when Windows can't load it, instead of showing a box and staying
fn without_boxes<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        // SAFETY: a setting of this process, a number each time.
        let was = unsafe { win::SetErrorMode(1) };
        let r = f();
        // SAFETY: as above, the value it had.
        unsafe { win::SetErrorMode(was) };
        r
    }
    #[cfg(not(windows))]
    f()
}

// ----- the exchange -----

#[derive(Clone, Debug, PartialEq)]
struct Note {
    stage: String,
    /// what the old files' names end with
    tag: String,
    /// the main program is the last. true = this version had the file already
    files: Vec<(String, bool)>,
}

impl Note {
    fn text(&self) -> String {
        let files: String = self.files.iter().map(|(n, had)| format!("{} {n}\n", if *had { "old" } else { "new" })).collect();
        format!("{}\n{}\n{files}end\n", self.stage, self.tag)
    }

    /// None = it wasn't written to its end, so nothing was renamed yet - or somebody else wrote it
    fn read(text: &str) -> Option<Note> {
        let mut l = text.strip_suffix("end\n")?.lines();
        let plain = |s: &str| !s.is_empty() && Path::new(s).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        let (stage, tag) = (l.next().filter(|s| plain(s))?.to_string(), l.next().filter(|s| plain(s))?.to_string());
        let files = l.map(|f| f.split_once(' ').filter(|(_, n)| plain(n)).map(|(how, n)| (n.to_string(), how == "old"))).collect::<Option<Vec<_>>>()?;
        (!files.is_empty()).then_some(Note { stage, tag, files })
    }

    fn at(&self, dir: &Path, name: &str) -> (PathBuf, PathBuf, PathBuf) {
        (dir.join(name), dir.join(format!("{name}{}", self.tag)), dir.join(&self.stage).join(name))
    }
}

fn mv(from: &Path, to: &Path) -> Result<(), String> {
    let mut last = String::new();
    for n in 0..TRIES {
        if n > 0 {
            std::thread::sleep(Duration::from_millis(100));
        }
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => last = e.to_string(),
        }
        if !from.exists() {
            break;
        }
    }
    Err(last)
}

/// `to` goes to `aside` and `from` takes its place, one right after the other. When the second step can't be done the first is taken back
fn change(to: &Path, aside: &Path, from: &Path) -> Result<(), String> {
    let had = to.exists();
    if had {
        mv(to, aside)?;
    }
    mv(from, to).map_err(|e| match had.then(|| mv(aside, to)) {
        Some(Err(b)) => format!("{e}, and the way back: {b}"),
        _ => e,
    })
}

fn forward(dir: &Path, note: &Note) -> Result<(), String> {
    for (name, had) in &note.files {
        let (to, old, new) = note.at(dir, name);
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        if *had { change(&to, &old, &new) } else { mv(&new, &to) }.map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(())
}

/// All files that changed places go back, the main program first. One that can't: the first problem is told, the others still go
fn back(dir: &Path, note: &Note) -> Result<(), String> {
    let mut bad = Ok(());
    for (name, had) in note.files.iter().rev() {
        let (to, old, new) = note.at(dir, name);
        if let Some(p) = new.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let r = match had {
            true if old.exists() => change(&to, &new, &old),
            false if to.exists() && !new.exists() => mv(&to, &new),
            _ => Ok(()),
        };
        if let Err(e) = r {
            bad = bad.and(Err(format!("{name}: {e}")));
        }
    }
    bad
}

/// The list, open for nobody else on Windows while the files change places: a start in that moment leaves them alone
fn note_file(dir: &Path, write: bool) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(!write).write(write).create(write).truncate(write);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 0);
    o.open(dir.join(NOTE))
}

/// the files have changed places; `keep` or `undo` ends it
pub struct Swap {
    dir: PathBuf,
    note: Note,
    held: std::fs::File,
}

/// The new version from `stage` in place of the one in `dir`. An error = the old files are back where they were, or `mend` puts them back
pub fn swap(app: &App, dir: &Path, stage: &Path) -> Result<Swap, String> {
    if open(dir) {
        return Err("an exchange before this one isn't over".into());
    }
    let mut names = list(stage)?;
    names.sort_by_key(|n| (n == app.exe, n.clone()));
    let note = Note {
        stage: stage.file_name().unwrap_or_default().to_string_lossy().to_string(),
        tag: format!(".{}.old", std::process::id()),
        files: names.into_iter().map(|n| (n.clone(), dir.join(&n).exists())).collect(),
    };
    for (name, _) in &note.files {
        // left by an earlier process with the same number: on the way back it would be taken for this version's file
        let left = note.at(dir, name).1;
        let _ = std::fs::remove_file(&left);
        if left.exists() {
            return Err(format!("{} is still in use", left.display()));
        }
    }
    let mut held = note_file(dir, true).map_err(|e| e.to_string())?;
    let wrote = held.write_all(note.text().as_bytes()).and_then(|_| held.sync_all()).map_err(|e| e.to_string());
    let s = Swap { dir: dir.to_path_buf(), note, held };
    match wrote.and_then(|_| forward(dir, &s.note)) {
        Ok(()) => Ok(s),
        Err(e) => Err(match s.undo() {
            Ok(()) => e,
            Err(b) => format!("{e}; not all old files are back yet: {b}"),
        }),
    }
}

impl Swap {
    /// the new version runs: this is how it stays
    pub fn keep(self) {
        drop(self.held);
        let _ = std::fs::remove_file(self.dir.join(NOTE));
    }

    /// the old version again. The list stays when a file can't go back, for the next start
    pub fn undo(self) -> Result<(), String> {
        let r = back(&self.dir, &self.note);
        drop(self.held);
        if r.is_ok() {
            let _ = std::fs::remove_file(self.dir.join(NOTE));
        }
        r
    }
}

/// At the main program's start: an exchange that a power cut or a crash ended in the middle. All new files in place = it stays so, else back.
/// What to write into the log, if anything was open.
pub fn mend(dir: &Path) -> Option<String> {
    // it can't be opened = it isn't there, or the process that exchanges the files right now holds it
    let mut held = note_file(dir, false).ok()?;
    let mut text = String::new();
    let _ = held.read_to_string(&mut text);
    let r = match Note::read(&text) {
        None => Ok("nothing had changed places"),
        Some(note) => {
            let done = note.files.iter().all(|(n, had)| {
                let (to, old, new) = note.at(dir, n);
                to.exists() && !new.exists() && (!had || old.exists())
            });
            if done { Ok("the new version stays") } else { back(dir, &note).map(|_| "the old version is back") }
        }
    };
    drop(held);
    if r.is_ok() {
        let _ = std::fs::remove_file(dir.join(NOTE));
    }
    Some(match r {
        Ok(how) => format!("an update was cut off in the middle: {how}"),
        Err(e) => format!("an update was cut off in the middle and couldn't be mended yet: {e}"),
    })
}

/// "lasso.exe.1234.old" is what an exchange left of "lasso.exe"; None = somebody else's file
fn old_name(name: &str) -> Option<&str> {
    let (real, pid) = name.strip_suffix(".old")?.rsplit_once('.')?;
    (!real.is_empty() && !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit())).then_some(real)
}

fn is_stage(name: &str) -> bool {
    name.strip_prefix(STAGE).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The files of the version before, and folders of updates that never came to an end (an hour old, or `done` = the one that just did).
/// What is still in use stays for the next start. An old file whose place is empty gets its name back.
pub fn clean(dir: &Path, done: Option<&Path>) {
    if open(dir) {
        return;
    }
    clean_in(dir, done, true);
}

fn clean_in(dir: &Path, done: Option<&Path>, below: bool) {
    let old = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|a| a.as_secs() > 3600);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (name, p) = (e.file_name().to_string_lossy().to_string(), e.path());
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        if is_dir && is_stage(&name) && (done == Some(p.as_path()) || old(&p)) {
            let _ = std::fs::remove_dir_all(&p);
        } else if is_dir && below && !is_stage(&name) {
            // Aimdot has files one folder down
            clean_in(&p, None, false);
        } else if let Some(real) = old_name(&name).filter(|_| !is_dir) {
            let real = p.with_file_name(real);
            let _ = if real.exists() { std::fs::remove_file(&p) } else { std::fs::rename(&p, real) };
        }
    }
}

// ----- Windows itself -----

#[cfg(windows)]
mod win {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn SetErrorMode(mode: u32) -> u32;
        pub fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        pub fn RegSetKeyValueW(key: isize, sub: *const u16, name: *const u16, kind: u32, data: *const u16, bytes: u32) -> i32;
    }
    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
}

/// bytes free on this folder's drive, 0 = unknown
pub fn free(dir: &Path) -> u64 {
    #[cfg(windows)]
    {
        let (d, mut n) = (win::wide(&dir.to_string_lossy()), 0u64);
        // SAFETY: a text that ends with 0 and a number of my own; the two that aren't asked for may be null.
        let ok = unsafe { win::GetDiskFreeSpaceExW(d.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) };
        if ok != 0 { n } else { 0 }
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        0
    }
}

/// The new version's number in Windows' list of programs (winget reads it, too). The setup left the old one there.
pub fn listed(app: &App, version: &str) {
    #[cfg(windows)]
    {
        const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
        let key = win::wide(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{}", app.name));
        let (name, v) = (win::wide("DisplayVersion"), win::wide(version));
        // SAFETY: three texts that end with 0, and the last one's length in bytes. 1 = a text value.
        unsafe { win::RegSetKeyValueW(CURRENT_USER, key.as_ptr(), name.as_ptr(), 1, v.as_ptr(), (v.len() * 2) as u32) };
    }
    #[cfg(not(windows))]
    let _ = (app, version);
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: App = App { name: "Test", exe: "main.exe", others: &["other.exe"] };

    /// an installed version with a file of somebody's own, and a new one in its folder
    fn setup(name: &str) -> (PathBuf, PathBuf) {
        let d = std::env::temp_dir().join(format!("updswap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = stage(&d);
        std::fs::create_dir_all(s.join("more")).unwrap();
        for f in ["main.exe", "other.exe", "LICENSE.txt"] {
            std::fs::write(d.join(f), format!("old {f}")).unwrap();
            std::fs::write(s.join(f), format!("new {f}")).unwrap();
        }
        std::fs::write(d.join("mine.txt"), "mine").unwrap();
        std::fs::write(s.join("more/added.dll"), "new added").unwrap();
        std::fs::write(s.join(READY), "4").unwrap();
        (d, s)
    }

    fn version(d: &Path) -> String {
        let r = |f: &str| std::fs::read_to_string(d.join(f)).unwrap_or("-".into()).split(' ').next().unwrap().to_string();
        assert_eq!(r("mine.txt"), "mine", "a file of somebody's own");
        [r("main.exe"), r("other.exe"), r("LICENSE.txt"), r("more/added.dll")].join(" ")
    }

    #[test]
    fn a_good_exchange_and_nothing_is_left() {
        let (d, s) = setup("good");
        whole(&APP, &s).unwrap();
        let x = swap(&APP, &d, &s).unwrap();
        assert!(open(&d));
        assert_eq!(version(&d), "new new new new");
        x.keep();
        clean(&d, Some(&s));
        let mut left: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["LICENSE.txt", "main.exe", "mine.txt", "more", "other.exe"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_new_version_doesnt_come_up_and_the_old_one_is_back() {
        let (d, s) = setup("undo");
        swap(&APP, &d, &s).unwrap().undo().unwrap();
        assert!(!open(&d));
        assert_eq!(version(&d), "old old old -");
        // the new files are in their folder again: the next try finds a whole version
        whole(&APP, &s).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_that_cant_go_in_puts_all_of_them_back() {
        for gone in ["LICENSE.txt", "more/added.dll", "other.exe", "main.exe"] {
            let (d, s) = setup("held");
            let mut names = list(&s).unwrap();
            names.sort_by_key(|n| (n == APP.exe, n.clone()));
            let note = Note { stage: s.file_name().unwrap().to_string_lossy().into(), tag: ".7.old".into(), files: names.into_iter().map(|n| (n.clone(), d.join(&n).exists())).collect() };
            std::fs::remove_file(s.join(gone)).unwrap();
            assert!(forward(&d, &note).unwrap_err().starts_with(gone));
            back(&d, &note).unwrap();
            assert_eq!(version(&d), "old old old -", "{gone}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn a_power_cut_after_each_step_ends_in_one_whole_version() {
        // 0 = after the list, then after each rename: two for a file that was there, one for a new one. 7 of them
        for cut in 0..=7 {
            let (d, s) = setup("cut");
            let note = Note {
                stage: s.file_name().unwrap().to_string_lossy().into(),
                tag: ".7.old".into(),
                files: vec![("LICENSE.txt".into(), true), ("more/added.dll".into(), false), ("other.exe".into(), true), ("main.exe".into(), true)],
            };
            std::fs::write(d.join(NOTE), note.text()).unwrap();
            std::fs::create_dir_all(d.join("more")).unwrap();
            let mut steps = Vec::new();
            for (n, had) in &note.files {
                let (to, old, new) = note.at(&d, n);
                if *had {
                    steps.push((to.clone(), old));
                }
                steps.push((new, to));
            }
            assert_eq!(steps.len(), 7);
            for (from, to) in &steps[..cut] {
                std::fs::rename(from, to).unwrap();
            }
            let said = mend(&d).unwrap();
            assert_eq!(version(&d), if cut == 7 { "new new new new" } else { "old old old -" }, "cut after {cut}: {said}");
            assert!(!open(&d) && mend(&d).is_none());
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn a_list_that_wasnt_finished_changes_nothing() {
        let (d, _) = setup("half");
        for text in ["", "update-7\n.7.old\nold main.exe\n", "update-7\n.7.old\nold ../main.exe\nend\n"] {
            std::fs::write(d.join(NOTE), text).unwrap();
            assert!(mend(&d).unwrap().contains("nothing had changed places"));
            assert_eq!(version(&d), "old old old -");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_whole_version_goes_in() {
        let (d, s) = setup("whole");
        std::fs::remove_file(s.join("more/added.dll")).unwrap();
        assert!(matches!(whole(&APP, &s), Err(No::Broken(_))));
        std::fs::remove_file(s.join("other.exe")).unwrap();
        assert!(matches!(whole(&APP, &s), Err(No::DoesNotStart(_))), "taken away after the setup had ended");
        std::fs::remove_file(s.join(READY)).unwrap();
        assert!(matches!(whole(&APP, &s), Err(No::Broken(_))), "the setup didn't finish");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cleaning_leaves_what_isnt_ours() {
        let (d, s) = setup("clean");
        std::fs::create_dir_all(d.join("more")).unwrap();
        std::fs::write(d.join("more/added.dll"), "x").unwrap();
        for f in ["main.exe.12.old", "notes.old", "backup.x.old", "lost.dll.12.old", "more/added.dll.12.old"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::fs::create_dir_all(d.join("update-notes")).unwrap();
        clean(&d, None);
        assert!(!d.join("main.exe.12.old").exists() && d.join("notes.old").exists() && d.join("backup.x.old").exists());
        assert!(d.join("lost.dll").exists(), "better the old file than none");
        assert!(d.join("more/added.dll").exists() && !d.join("more/added.dll.12.old").exists(), "one folder down, too");
        assert!(s.exists() && d.join("update-notes").exists(), "an update that may still be going on, and a folder of somebody's own");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn which_way_an_update_goes() {
        assert!(way(true, false, false, false, 0).is_ok() && way(true, false, false, false, ROOM).is_ok());
        assert!(way(false, false, false, false, 0).is_err() && way(true, true, false, false, 0).is_err());
        assert!(way(true, false, true, false, 0).is_err() && way(true, false, false, true, 0).is_err());
        assert!(way(true, false, false, false, ROOM - 1).is_err());
        let mark: Vec<u8> = "xSonelaSwap1x".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(knows(&mark) && !knows(b"SonelaSwap1") && !knows(b""));
    }

    #[test]
    fn a_program_that_ends_at_once_is_no_new_version() {
        let d = std::env::temp_dir();
        let me = || spawn(Command::new(std::env::current_exe().unwrap()).arg("--list").stdout(std::process::Stdio::null())).unwrap();
        assert!(matches!(got_there(me(), &d.join("updswap-no-such-sign")), Err(No::DoesNotStart(_))));
        assert!(matches!(spawn(&mut Command::new(d.join("updswap-no-such-program"))), Err(No::DoesNotStart(_))));
    }
}
