use super::{parse_semver, EventBus, UpdateInfo};
use crate::{events::AppEvent, i18n};
use std::ffi::{c_char, CString};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use tempfile::TempDir;

extern "C" {
    fn pal_swap_apps(current: *const c_char, candidate: *const c_char) -> bool;
    fn pal_mark_download(path: *const c_char, url: *const c_char) -> bool;
}
static BUSY: AtomicBool = AtomicBool::new(false);
const BASE: &str = "https://github.com/vaban-ru/pixel-pal/releases/download/";
const NAME: &str = "Pixel Pal.app";

fn trusted_asset(version: &str, url: &str) -> bool {
    let (a, b, c) = parse_semver(version);
    version == format!("{a}.{b}.{c}") && url == format!("{BASE}v{version}/Pixel-Pal.dmg")
}

fn output(cmd: &mut Command) -> Result<String, ()> {
    let out = cmd.output().map_err(|_| ())?;
    if !out.status.success() {
        return Err(());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn check_digest(dmg: &Path, digest: &str) -> Result<(), ()> {
    let expected = digest.strip_prefix("sha256:").ok_or(())?;
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(());
    }
    let actual = output(Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(dmg))?;
    (actual.split_whitespace().next() == Some(expected))
        .then_some(())
        .ok_or(())
}

fn validate(app: &Path, version: &str) -> Result<(), ()> {
    if app.is_symlink() || app.join("Contents/MacOS/pixel-pal").is_symlink() {
        return Err(());
    }
    output(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--all-architectures"])
            .arg(app),
    )?;
    let read = |key| {
        output(
            Command::new("/usr/bin/plutil")
                .args(["-extract", key, "raw", "-o", "-"])
                .arg(app.join("Contents/Info.plist")),
        )
    };
    if read("CFBundleIdentifier")? != "com.vaban.pixel-pal"
        || read("CFBundleExecutable")? != "pixel-pal"
        || read("CFBundleShortVersionString")? != version
    {
        return Err(());
    }
    Ok(())
}

fn stage(dmg: &Path, digest: &str, destination: &Path, version: &str, url: &str) -> Result<(), ()> {
    check_digest(dmg, digest)?;
    let mount = TempDir::new().map_err(|_| ())?;
    output(
        Command::new("/usr/bin/hdiutil")
            .args(["attach", "-readonly", "-nobrowse", "-mountpoint"])
            .arg(mount.path())
            .arg(dmg),
    )?;
    let copy = (|| {
        let source = mount.path().join(NAME);
        validate(&source, version)?;
        output(Command::new("/usr/bin/ditto").arg(source).arg(destination))?;
        Ok::<_, ()>(())
    })();
    if output(
        Command::new("/usr/bin/hdiutil")
            .arg("detach")
            .arg(mount.path()),
    )
    .is_err()
    {
        // Never recursively clean up a mount point while a volume is attached.
        let _ = mount.keep();
        return Err(());
    }
    copy?;
    let path = CString::new(destination.as_os_str().as_bytes()).map_err(|_| ())?;
    let origin = CString::new(url).map_err(|_| ())?;
    if !unsafe { pal_mark_download(path.as_ptr(), origin.as_ptr()) } {
        return Err(());
    }
    validate(destination, version)
}

// Both bundles are on the same filesystem. A failed launch swaps them back.
// Preserve the private staging directory if even rollback failed.
fn replace(current: &Path, staging: TempDir, launch: impl FnOnce(&Path) -> bool) -> Result<(), ()> {
    let candidate = staging.path().join(NAME);
    let from = CString::new(current.as_os_str().as_bytes()).map_err(|_| ())?;
    let to = CString::new(candidate.as_os_str().as_bytes()).map_err(|_| ())?;
    let swap = || unsafe { pal_swap_apps(from.as_ptr(), to.as_ptr()) };
    if !swap() {
        return Err(());
    }
    if launch(current) {
        return Ok(());
    }
    if !swap() {
        let _ = staging.keep();
    }
    Err(())
}

fn attempt(bus: &EventBus, info: &UpdateInfo, url: &str) -> Result<(), ()> {
    if !trusted_asset(&info.latest_version, url)
        || parse_semver(&info.latest_version) <= parse_semver(env!("CARGO_PKG_VERSION"))
    {
        return Err(());
    }
    let exe = std::env::current_exe().map_err(|_| ())?;
    let app = exe.ancestors().nth(3).ok_or(())?;
    if !exe.ends_with("Pixel Pal.app/Contents/MacOS/pixel-pal") {
        return Err(());
    }
    let digest = info.digest.as_deref().ok_or(())?;
    let staging = tempfile::Builder::new()
        .prefix(".pixel-pal-")
        .tempdir_in(app.parent().ok_or(())?)
        .map_err(|_| ())?;
    let dmg = staging.path().join("Pixel-Pal.dmg");
    output(
        Command::new("/usr/bin/curl")
            .args([
                "-q",
                "--fail",
                "--silent",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--max-filesize",
                "134217728",
                "--max-time",
                "120",
                "--output",
            ])
            .arg(&dmg)
            .arg(url),
    )?;
    let candidate = staging.path().join(NAME);
    stage(&dmg, digest, &candidate, &info.latest_version, url)?;
    replace(app, staging, |path| {
        output(
            Command::new("/usr/bin/open")
                .arg("-n")
                .arg(path)
                .arg("--args")
                .arg(format!("--updated-from={}", std::process::id())),
        )
        .is_ok()
    })?;
    bus.send(AppEvent::Quit);
    Ok(())
}

pub(super) fn install(bus: &EventBus, info: &UpdateInfo, url: &str) -> Result<(), String> {
    if BUSY.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let result = attempt(bus, info, url);
    if result.is_err() {
        BUSY.store(false, Ordering::Release);
    }
    result.map_err(|_| {
        let lang = if crate::storage::load_settings().is_en() {
            i18n::Lang::En
        } else {
            i18n::Lang::Ru
        };
        i18n::mac_text(lang, "update_failed").to_owned()
    })
}

#[test]
fn rejects_unexpected_assets() {
    assert!(trusted_asset(
        "2.2.4",
        &format!("{BASE}v2.2.4/Pixel-Pal.dmg")
    ));
    assert!(!trusted_asset(
        "2.2.4",
        &format!("{BASE}v2.2.3/Pixel-Pal.dmg")
    ));
    assert!(!trusted_asset("2.2.4", "https://example.com/Pixel-Pal.dmg"));
    assert!(!trusted_asset("../", &format!("{BASE}v..//Pixel-Pal.dmg")));
}

#[test]
#[ignore = "requires a packaged disk image"]
fn packaged_update() {
    let root = TempDir::new().unwrap();
    let app = root.path().join(NAME);
    std::fs::create_dir(&app).unwrap();
    std::fs::write(app.join("old"), b"before").unwrap();
    let dir = TempDir::new_in(root.path()).unwrap();
    let dmg = std::env::current_dir()
        .unwrap()
        .join("target/Pixel-Pal.dmg");
    let digest = std::env::var("PIXEL_PAL_TEST_DIGEST").unwrap();
    assert!(check_digest(&dmg, &format!("sha256:{}", "0".repeat(64))).is_err());
    let version = env!("CARGO_PKG_VERSION");
    let url = format!("{BASE}v{version}/Pixel-Pal.dmg");
    stage(&dmg, &digest, &dir.path().join(NAME), version, &url).unwrap();
    assert!(validate(&dir.path().join(NAME), "0.0.1").is_err());
    let mut attempted = false;
    assert!(replace(&app, dir, |candidate| {
        validate(candidate, version).unwrap();
        attempted = true;
        false
    })
    .is_err());
    assert!(attempted && app.join("old").is_file());
    let dir = TempDir::new_in(root.path()).unwrap();
    std::fs::create_dir(dir.path().join(NAME)).unwrap();
    replace(&app, dir, |_| true).unwrap();
    assert!(app.is_dir() && !app.join("old").exists());
}
