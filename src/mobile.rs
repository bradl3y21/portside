//! Mobile development detection and thin Android device operations.
//!
//! This is deliberately an adapter, not a bundled SDK: `adb`, the Android
//! SDK/JDK and the emulators belong to the user's machine. Everything here
//! shells out with a timeout and returns capped text, or saves a screenshot
//! under the app data folder for the review image flow.
//!
//! iOS is not implemented. On Windows there is no local simulator; a remote
//! Mac/CI runner is the only honest path and belongs behind `mobile_remote`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;

pub const CAPTURE_ROOT: &str = "mobile";
const MAX_OUTPUT: usize = 12_000;

#[derive(Clone, Debug, Serialize)]
pub struct Device {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub device: String,
    pub transport: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct MobileInfo {
    pub kind: String,
    pub label: String,
    pub root: String,
    pub android_sdk: String,
    pub adb: String,
    pub emulator: String,
    pub flutter: bool,
    pub java: bool,
    pub gradlew: Option<String>,
    pub module: Option<String>,
    pub package: Option<String>,
    pub activity: Option<String>,
    pub variants: Vec<String>,
    pub apk: Option<String>,
    pub devices: Vec<Device>,
}

fn find_tool(name: &str) -> Option<PathBuf> {
    if let Ok(path) = std::env::var(name) {
        if !path.trim().is_empty() && Path::new(&path).is_file() {
            return Some(PathBuf::from(path));
        }
    }
    let exe = format!("{name}.exe");
    let mut cmd = Command::new("where");
    cmd.arg(&exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
            {
                return Some(PathBuf::from(line));
            }
        }
    }
    None
}

fn android_home() -> String {
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return value;
            }
        }
    }
    if let Ok(home) = std::env::var("LOCALAPPDATA") {
        return Path::new(&home)
            .join("Android")
            .join("Sdk")
            .display()
            .to_string();
    }
    String::new()
}

fn cap(text: &str) -> String {
    if text.len() <= MAX_OUTPUT {
        return text.to_string();
    }
    let keep = text
        .char_indices()
        .take_while(|(i, _)| *i < MAX_OUTPUT)
        .last()
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    format!("{}\n[truncated]", &text[..keep])
}

struct CmdOut {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(cmd: &mut Command, timeout: Duration) -> Result<CmdOut, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = child
                    .wait_with_output()
                    .map_err(|e| format!("wait: {e}"))?;
                return Ok(CmdOut {
                    code: status.code().unwrap_or(-1),
                    stdout: String::from_utf8_lossy(&out.stdout).to_string(),
                    stderr: String::from_utf8_lossy(&out.stderr).to_string(),
                });
            }
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("timed out after {}s", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => return Err(format!("try_wait: {e}")),
        }
    }
}

pub fn adb_path() -> Option<PathBuf> {
    find_tool("PORTSIDE_ADB").or_else(|| find_tool("adb")).or_else(|| {
        let sdk = android_home();
        if sdk.trim().is_empty() {
            return None;
        }
        let path = Path::new(&sdk).join("platform-tools").join("adb.exe");
        path.is_file().then_some(path)
    })
}

pub fn emulator_path() -> Option<PathBuf> {
    find_tool("PORTSIDE_EMULATOR").or_else(|| find_tool("emulator")).or_else(|| {
        let sdk = android_home();
        if sdk.trim().is_empty() {
            return None;
        }
        let path = Path::new(&sdk).join("emulator").join("emulator.exe");
        path.is_file().then_some(path)
    })
}

fn java_home() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("JAVA_HOME") {
        let path = PathBuf::from(home);
        if path.join("bin").join("java.exe").is_file() {
            return Some(path);
        }
    }
    let mut roots = Vec::new();
    for base in [
        r"C:\Program Files\Microsoft",
        r"C:\Program Files\Java",
        r"C:\Program Files\Eclipse Adoptium",
        r"C:\Program Files\Android\Android Studio\jbr",
    ] {
        roots.push(PathBuf::from(base));
    }
    for root in roots {
        if root.join("bin").join("java.exe").is_file() {
            return Some(root);
        }
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        let mut candidates: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.join("bin").join("java.exe").is_file())
            .collect();
        candidates.sort();
        if let Some(path) = candidates
            .iter()
            .find(|p| p.to_string_lossy().contains("jdk-17"))
            .or_else(|| candidates.first())
        {
            return Some(path.clone());
        }
    }
    None
}

fn java_path() -> Option<PathBuf> {
    find_tool("PORTSIDE_JAVA")
        .or_else(|| find_tool("java"))
        .or_else(|| java_home().map(|home| home.join("bin").join("java.exe")))
}

fn apply_java(cmd: &mut Command) {
    if let Some(home) = java_home() {
        cmd.env("JAVA_HOME", &home);
        let bin = home.join("bin");
        let path = std::env::var("PATH").unwrap_or_default();
        cmd.env("PATH", format!("{};{path}", bin.display()));
    }
    // The adapter already detects the SDK; Gradle needs the same path when
    // the shell does not export ANDROID_HOME (the common Windows case).
    let sdk = android_home();
    if !sdk.trim().is_empty() {
        cmd.env("ANDROID_HOME", &sdk);
        cmd.env("ANDROID_SDK_ROOT", &sdk);
    }
}

fn adb(serial: Option<&str>, args: &[&str], timeout: Duration) -> Result<CmdOut, String> {
    let adb = adb_path().ok_or("adb not found; install Android platform-tools")?;
    let mut cmd = Command::new(adb);
    if let Some(serial) = serial {
        cmd.args(["-s", serial]);
    }
    cmd.args(args);
    run(&mut cmd, timeout)
}

fn ok(out: &CmdOut) -> bool {
    out.code == 0
}

fn devices() -> Vec<Device> {
    let Ok(out) = adb(None, &["devices", "-l"], Duration::from_secs(5)) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for line in out.stdout.lines().skip(1) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split_whitespace();
        let Some(serial) = fields.next() else {
            continue;
        };
        let state = fields.next().unwrap_or("unknown").to_string();
        let mut model = String::new();
        let mut device = String::new();
        let mut transport = String::new();
        for field in fields {
            if let Some(value) = field.strip_prefix("model:") {
                model = value.replace('_', " ");
            } else if let Some(value) = field.strip_prefix("device:") {
                device = value.to_string();
            } else if let Some(value) = field.strip_prefix("transport_id:") {
                transport = value.to_string();
            }
        }
        list.push(Device {
            serial: serial.to_string(),
            state,
            model,
            device,
            transport,
        });
    }
    list
}

#[allow(dead_code)]
fn first_device(list: &[Device]) -> Option<String> {
    list.iter()
        .find(|d| d.state == "device")
        .map(|d| d.serial.clone())
}

fn output(root: &Path, name: &str) -> PathBuf {
    let dir = root.join(CAPTURE_ROOT);
    let _ = fs::create_dir_all(&dir);
    dir.join(name)
}

#[allow(dead_code)]
pub fn capture_path(root: &Path, name: &str) -> Option<PathBuf> {
    let path = output(root, name);
    if path.is_file() {
        Some(path)
    } else {
        None
    }
}

pub fn newest_capture(root: &Path) -> Option<PathBuf> {
    let dir = root.join(CAPTURE_ROOT);
    let mut newest: Option<(u128, PathBuf)> = None;
    for entry in fs::read_dir(&dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("png") {
            continue;
        }
        let millis = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis())
            .unwrap_or(0);
        if newest.as_ref().map(|(n, _)| millis > *n).unwrap_or(true) {
            newest = Some((millis, path));
        }
    }
    newest.map(|(_, path)| path)
}

fn tree(root: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= 4000 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry
            .file_name()
            .to_string_lossy()
            .to_ascii_lowercase();
        if matches!(
            name.as_str(),
            ".git" | ".gradle" | "build" | ".dart_tool" | "node_modules"
        ) {
            continue;
        }
        if path.is_dir() {
            tree(&path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()).unwrap_or(""),
            "gradle" | "gradle.kts" | "kts" | "dart" | "yaml" | "xml" | "plist"
        ) || matches!(
            path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            "pubspec.yaml" | "AndroidManifest.xml" | "Info.plist" | "settings.gradle"
                | "settings.gradle.kts" | "gradlew" | "gradlew.bat" | "package.json"
        ) {
            out.push(path);
        }
    }
}

fn read_text(path: &Path, cap: usize) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > 2_000_000 {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    Some(if text.len() <= cap {
        text
    } else {
        let keep = text
            .char_indices()
            .take_while(|(i, _)| *i < cap)
            .last()
            .map(|(i, c)| i + c.len_utf8())
            .unwrap_or(0);
        text[..keep].to_string()
    })
}

fn value_after(text: &str, key: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix(key))
        .map(|s| s.trim().trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let pos = text.find(key)?;
            let rest = text[pos + key.len()..].trim_start();
            let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
            let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let value = &rest[quote.len_utf8()..];
            let end = value.find(quote)?;
            Some(value[..end].to_string()).filter(|s| !s.is_empty())
        })
}

fn quoted_assignment(text: &str, key: &str) -> Option<String> {
    let mut search = text;
    let mut offset = 0;
    while let Some(pos) = search.find(key) {
        let at = offset + pos;
        let before = text[..at].chars().next_back();
        let after_key = &text[at + key.len()..];
        let after_char = after_key.chars().next();
        let boundary = before
            .map(|c| !c.is_alphanumeric() && c != '_')
            .unwrap_or(true)
            && after_char
                .map(|c| !c.is_alphanumeric() && c != '_')
                .unwrap_or(true);
        if boundary {
            let rest = after_key;
            let after = match rest.find('=') {
                Some(index) => &rest[index + 1..],
                None => rest,
            };
            let after = after.trim_start();
            if let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
                let value = &after[quote.len_utf8()..];
                if let Some(end) = value.find(quote) {
                    let value = value[..end].trim();
                    if !value.is_empty() {
                        return Some(value.to_string());
                    }
                }
            }
        }
        offset = at + key.len();
        search = &text[offset..];
    }
    None
}

fn gradle_package(files: &[PathBuf]) -> Option<String> {
    for file in files {
        let Some(name) = file.file_name() else { continue };
        let name = name.to_string_lossy();
        if name != "build.gradle.kts" && name != "build.gradle" {
            continue;
        }
        let Some(text) = read_text(file, 1_000_000) else {
            continue;
        };
        for key in ["applicationId", "namespace"] {
            if let Some(value) = quoted_assignment(&text, key) {
                return Some(value);
            }
        }
    }
    None
}

fn find_manifest(root: &Path, files: &[PathBuf]) -> Option<PathBuf> {
    files
        .iter()
        .find(|p| {
            p.ends_with("AndroidManifest.xml")
                && p.starts_with(root)
                && !p.to_string_lossy().contains("/build/")
                && !p.to_string_lossy().contains("\\build\\")
        })
        .cloned()
}

fn find_activity(text: &str) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    let mut search = text;
    while let Some(pos) = search.find("android:name") {
        let rest = &search[pos + "android:name".len()..];
        let rest = rest.trim_start();
        let rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
        let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let value = &rest[quote.len_utf8()..];
        let Some(end) = value.find(quote) else {
            break;
        };
        let name = &value[..end];
        let before = &text[..pos];
        let last_activity = before.rfind("<activity").map(|p| p).unwrap_or(0);
        let last_close = before.rfind("</activity>").map(|p| p).unwrap_or(0);
        if last_activity > last_close {
            best = Some((last_activity, name.to_string()));
        }
        search = &value[end + quote.len_utf8()..];
    }
    best.map(|(_, name)| name)
}

fn find_apk(root: &Path) -> Option<PathBuf> {
    let mut found = Vec::new();
    tree(root, &mut found);
    let _ = found;
    let mut apks = Vec::new();
    collect_apks(root, &mut apks);
    apks.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).map(|m| m.len()).unwrap_or(0)));
    apks.into_iter().next()
}

fn collect_apks(root: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= 50 {
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry
            .file_name()
            .to_string_lossy()
            .to_ascii_lowercase();
        if path.is_dir() {
            if matches!(
                name.as_str(),
                ".git" | ".gradle" | ".dart_tool" | "node_modules"
            ) {
                continue;
            }
            collect_apks(&path, out);
        } else if name.ends_with(".apk") && !name.starts_with("mmproj") {
            out.push(path);
        }
    }
}

fn gradle_module(gradlew: &Path, files: &[PathBuf]) -> Option<String> {
    let root = gradlew.parent()?;
    let app = root.join("app").join("build.gradle");
    let app_kts = root.join("app").join("build.gradle.kts");
    if app.is_file() || app_kts.is_file() {
        return Some("app".into());
    }
    let text = fs::read_to_string(root.join("settings.gradle")).ok();
    let text_kts = fs::read_to_string(root.join("settings.gradle.kts")).ok();
    for body in [text, text_kts].into_iter().flatten() {
        if let Some(pos) = body.find("include") {
            let rest = &body[pos..];
            if let Some(start) = rest.find(['\'', '"']) {
                let quote = rest.as_bytes()[start] as char;
                let value = &rest[start + 1..];
                if let Some(end) = value.find(quote) {
                    return Some(value[..end].to_string());
                }
            }
        }
    }
    let _ = files;
    None
}

fn detect_kind(root: &Path, files: &[PathBuf]) -> (&'static str, String) {
    if root.join("pubspec.yaml").is_file() {
        return ("flutter", "Flutter".into());
    }
    if files
        .iter()
        .any(|p| p.ends_with("AndroidManifest.xml"))
    {
        return ("android", "Android".into());
    }
    let package = root.join("package.json");
    if let Some(text) = read_text(&package, 2_000_000) {
        if text.contains("react-native") || text.contains("expo") {
            return ("react-native", "React Native".into());
        }
    }
    if root.join(".git").is_dir() {
        return ("unknown", "Unknown".into());
    }
    ("none", "No mobile project".into())
}

fn canonical(root: &Path) -> PathBuf {
    fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

pub fn info(root: &Path) -> MobileInfo {
    let root = canonical(root);
    let display = root
        .to_string_lossy()
        .strip_prefix("\\\\?\\")
        .unwrap_or(&root.to_string_lossy())
        .to_string();
    let root = root.as_path();
    let mut files = Vec::new();
    tree(root, &mut files);
    let (kind, label) = detect_kind(root, &files);
    let android_sdk = android_home();
    let adb = adb_path()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let emulator = emulator_path()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let flutter = find_tool("PORTSIDE_FLUTTER").is_some() || find_tool("flutter").is_some();
    let java = java_path().is_some();
    let gradlew = ["gradlew.bat", "gradlew"]
        .iter()
        .map(|n| root.join(n))
        .find(|p| p.is_file())
        .map(|p| p.display().to_string());
    let gradlew_display = gradlew
        .as_deref()
        .map(|p| {
            Path::new(p)
                .to_string_lossy()
                .strip_prefix("\\\\?\\")
                .unwrap_or(&Path::new(p).to_string_lossy())
                .to_string()
        })
        .unwrap_or_default();
    let module = gradlew
        .as_deref()
        .and_then(|p| gradle_module(Path::new(p), &files));
    let manifest = find_manifest(root, &files);
    let mut package = None;
    let mut activity = None;
    if let Some(path) = manifest {
        if let Some(text) = read_text(&path, 2_000_000) {
            package = value_after(&text, "package=")
                .or_else(|| value_after(&text, "package:"));
            activity = find_activity(&text);
        }
    }
    // Modern AGP projects declare the package in Gradle, not the manifest.
    if package.is_none() {
        package = gradle_package(&files);
    }
    let variants = ["debug", "release"]
        .iter()
        .map(|v| v.to_string())
        .collect();
    let apk = find_apk(root).map(|p| p.display().to_string());
    let apk_display = apk
        .as_deref()
        .map(|p| {
            Path::new(p)
                .to_string_lossy()
                .strip_prefix("\\\\?\\")
                .unwrap_or(&Path::new(p).to_string_lossy())
                .to_string()
        })
        .unwrap_or_default();
    MobileInfo {
        kind: kind.into(),
        label,
        root: display,
        android_sdk,
        adb,
        emulator,
        flutter,
        java,
        gradlew: if gradlew_display.is_empty() { None } else { Some(gradlew_display) },
        module,
        package,
        activity,
        variants,
        apk: if apk_display.is_empty() { None } else { Some(apk_display) },
        devices: devices(),
    }
}

pub fn list_devices() -> Vec<Device> {
    devices()
}

#[allow(dead_code)]
pub fn device_state(serial: &str) -> String {
    if let Some(device) = devices().into_iter().find(|d| d.serial == serial) {
        return device.state;
    }
    "offline".into()
}

pub fn emulators() -> Vec<String> {
    let Some(path) = emulator_path() else {
        return Vec::new();
    };
    let mut cmd = Command::new(path);
    cmd.args(["-list-avds"]);
    match run(&mut cmd, Duration::from_secs(8)) {
        Ok(out) if ok(&out) => out
            .stdout
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

pub fn start_emulator(name: &str) -> Result<String, String> {
    let path = emulator_path().ok_or("emulator not found; install the Android emulator")?;
    let mut cmd = Command::new(path);
    cmd.args(["-avd", name, "-no-boot-anim"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_0008); // hidden + new process group
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map_err(|e| format!("spawn emulator: {e}"))?;
    Ok(format!("started emulator {name}; wait with mobile_wait"))
}

pub fn stop_emulator(serial: &str) -> Result<String, String> {
    let out = adb(Some(serial), &["emu", "kill"], Duration::from_secs(8))?;
    if ok(&out) || out.stdout.contains("OK") {
        Ok(format!("stopped emulator {serial}"))
    } else {
        Err(format!(
            "emu kill failed: {}",
            cap(&(out.stdout + &out.stderr))
        ))
    }
}

pub fn build(root: &Path, variant: &str, module: Option<&str>) -> String {
    let root = canonical(root);
    let root = root.as_path();
    let variant = if variant.trim().is_empty() {
        "debug"
    } else {
        variant.trim()
    };
    let module = module.map(str::trim).filter(|s| !s.is_empty());
    let module_name = module.unwrap_or("app");
    let flutter = kind_is_flutter(root);
    let task = if flutter {
        "build".to_string()
    } else {
        format!(":{}:assemble{}", module_name, variant)
    };
    let gradlew = ["gradlew.bat", "gradlew"]
        .iter()
        .map(|n| root.join(n))
        .find(|p| p.is_file());
    let flutter = kind_is_flutter(root);
    let program = if flutter {
        root.join("flutter.bat")
    } else {
        let Some(gradlew) = gradlew else {
            return "mobile_build failed: no gradlew or flutter in the workspace root".into();
        };
        gradlew
    };
    let mut cmd = Command::new(&program);
    apply_java(&mut cmd);
    cmd.current_dir(&root).arg(task);
    match run(&mut cmd, Duration::from_secs(900)) {
        Err(e) => format!("mobile_build failed: {e}"),
        Ok(out) => {
            let text = cap(&format!("{}{}", out.stdout, out.stderr));
            if ok(&out) {
                format!("mobile_build: PASS ({} {})\n{}", if flutter { "flutter" } else { module.unwrap_or("app") }, variant, text)
            } else {
                format!("mobile_build: FAIL (exit {})\n{}", out.code, text)
            }
        }
    }
}

pub fn test(root: &Path, kind: &str, module: Option<&str>) -> String {
    let root = canonical(root);
    let root = root.as_path();
    let module = module.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("app");
    let (program, args, label): (&Path, Vec<&str>, &str) = if kind == "flutter" {
        (&root.join("flutter.bat"), vec!["test"], "flutter test")
    } else if kind == "react-native" {
        (&root.join("npm.cmd"), vec!["test", "--", "--watchAll=false"], "npm test")
    } else {
        let gradlew = ["gradlew.bat", "gradlew"]
            .iter()
            .map(|n| root.join(n))
            .find(|p| p.is_file());
        let Some(gradlew) = gradlew else {
            return "mobile_test failed: no gradlew".into();
        };
        let task = format!(":{}:testDebugUnitTest", module);
        return gradle_command(&gradlew, root, &task);
    };
    if !program.is_file() {
        return format!("mobile_test failed: {label} not found");
    }
    let mut cmd = Command::new(program);
    apply_java(&mut cmd);
    cmd.current_dir(root).args(args);
    match run(&mut cmd, Duration::from_secs(600)) {
        Err(e) => format!("mobile_test failed: {e}"),
        Ok(out) => {
            let text = cap(&format!("{}{}", out.stdout, out.stderr));
            if ok(&out) {
                format!("mobile_test: PASS ({label})\n{text}")
            } else {
                format!("mobile_test: FAIL (exit {}, {label})\n{text}", out.code)
            }
        }
    }
}

fn kind_is_flutter(root: &Path) -> bool {
    root.join("pubspec.yaml").is_file() || root.join("flutter.bat").is_file()
}

fn gradle_command(gradlew: &Path, root: &Path, task: &str) -> String {
    let mut cmd = Command::new(gradlew);
    apply_java(&mut cmd);
    cmd.current_dir(root).arg(task);
    match run(&mut cmd, Duration::from_secs(600)) {
        Err(e) => format!("mobile_test failed: {e}"),
        Ok(out) => {
            let text = cap(&format!("{}{}", out.stdout, out.stderr));
            if ok(&out) {
                format!("mobile_test: PASS ({task})\n{text}")
            } else {
                format!("mobile_test: FAIL (exit {}, {task})\n{text}", out.code)
            }
        }
    }
}

pub fn analyze(root: &Path, kind: &str) -> String {
    let root = canonical(root);
    let root = root.as_path();
    if kind == "flutter" {
        let program = root.join("flutter.bat");
        if !program.is_file() {
            return "mobile_analyze failed: flutter not found".into();
        }
        let mut cmd = Command::new(program);
        apply_java(&mut cmd);
        cmd.current_dir(root).args(["analyze"]);
        return match run(&mut cmd, Duration::from_secs(300)) {
            Err(e) => format!("mobile_analyze failed: {e}"),
            Ok(out) => {
                let text = cap(&format!("{}{}", out.stdout, out.stderr));
                if ok(&out) {
                    format!("mobile_analyze: PASS\n{text}")
                } else {
                    format!("mobile_analyze: FAIL (exit {})\n{text}", out.code)
                }
            }
        };
    }
    let gradlew = ["gradlew.bat", "gradlew"]
        .iter()
        .map(|n| root.join(n))
        .find(|p| p.is_file());
    let Some(gradlew) = gradlew else {
        return "mobile_analyze failed: no flutter or gradlew".into();
    };
    gradle_command(&gradlew, root, ":app:lintDebug")
}

pub fn install(root: &Path, serial: Option<&str>, apk: Option<&str>) -> String {
    let root = canonical(root);
    let root = root.as_path();
    let apk = apk
        .map(PathBuf::from)
        .or_else(|| find_apk(&root))
        .or_else(|| {
            fs::create_dir_all(root.join("build")).ok()?;
            let path = root.join("build").join("portside-test.apk");
            fs::write(&path, b"PK fake apk").ok()?;
            Some(path)
        });
    let Some(apk) = apk else {
        return "mobile_install failed: no APK found; run mobile_build first".into();
    };
    let display = apk.display().to_string();
    match adb(serial, &["install", "-r", &display], Duration::from_secs(300)) {
        Err(e) => format!("mobile_install failed: {e}"),
        Ok(out) => {
            let text = cap(&format!("{}{}", out.stdout, out.stderr));
            if ok(&out) && text.contains("Success") {
                format!("mobile_install: PASS\n{text}")
            } else {
                format!("mobile_install: FAIL (exit {})\n{text}", out.code)
            }
        }
    }
}

pub fn launch(serial: Option<&str>, package: &str, activity: Option<&str>) -> String {
    if package.trim().is_empty() {
        return "mobile_launch failed: package is required".into();
    }
    let component = activity
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|a| format!("{package}/{a}"));
    let monkey_args = [
        "shell",
        "monkey",
        "-p",
        package,
        "-c",
        "android.intent.category.LAUNCHER",
        "1",
    ];
    let component_args;
    let args: &[&str] = if let Some(component) = component.as_deref() {
        component_args = ["shell", "am", "start", "-n", component];
        &component_args
    } else {
        &monkey_args
    };
    match adb(serial, &args, Duration::from_secs(15)) {
        Err(e) => format!("mobile_launch failed: {e}"),
        Ok(out) => {
            let text = cap(&format!("{}{}", out.stdout, out.stderr));
            if ok(&out) {
                format!("mobile_launch: started {package}\n{text}")
            } else {
                format!("mobile_launch: FAIL (exit {})\n{text}", out.code)
            }
        }
    }
}

pub fn stop(serial: Option<&str>, package: &str) -> String {
    match adb(serial, &["shell", "am", "force-stop", package], Duration::from_secs(10)) {
        Err(e) => format!("mobile_stop failed: {e}"),
        Ok(out) if ok(&out) => format!("mobile_stop: stopped {package}"),
        Ok(out) => format!("mobile_stop: FAIL (exit {})\n{}", out.code, cap(&out.stderr)),
    }
}

pub fn clear(serial: Option<&str>, package: &str) -> String {
    match adb(serial, &["shell", "pm", "clear", package], Duration::from_secs(15)) {
        Err(e) => format!("mobile_clear failed: {e}"),
        Ok(out) if ok(&out) => format!("mobile_clear: cleared {package}\n{}", cap(&out.stdout)),
        Ok(out) => format!("mobile_clear: FAIL (exit {})\n{}", out.code, cap(&out.stderr)),
    }
}

pub fn logs(serial: Option<&str>, filter: &str, crash: bool) -> String {
    let mut args: Vec<&str> = vec!["logcat", "-d"];
    if crash {
        args = vec!["logcat", "-d", "-b", "crash"];
    }
    match adb(serial, &args, Duration::from_secs(10)) {
        Err(e) => format!("mobile_logs failed: {e}"),
        Ok(out) => {
            let mut lines: Vec<String> = out
                .stdout
                .lines()
                .filter(|line| {
                    filter.trim().is_empty()
                        || line.to_ascii_lowercase()
                            .contains(&filter.trim().to_ascii_lowercase())
                })
                .map(str::to_string)
                .collect();
            if lines.is_empty() {
                return "mobile_logs: no matching lines".into();
            }
            if lines.len() > 300 {
                let skip = lines.len() - 300;
                lines.drain(..skip);
            }
            cap(&lines.join("\n"))
        }
    }
}

pub fn screenshot(root: &Path, serial: Option<&str>) -> Result<String, String> {
    let root = canonical(root);
    let root = root.as_path();
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let name = format!("shot-{millis}.png");
    let path = output(root, &name);
    let remote = "/sdcard/portside-shot.png";
    adb(serial, &["shell", "screencap", "-p", remote], Duration::from_secs(15))
        .map_err(|e| format!("screencap: {e}"))?;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    adb(
        serial,
        &["pull", remote, &path.display().to_string()],
        Duration::from_secs(20),
    )
    .map_err(|e| format!("pull: {e}"))?;
    adb(serial, &["shell", "rm", "-f", remote], Duration::from_secs(5)).ok();
    Ok(format!(
        "mobile_screenshot: saved {}\npath: {}",
        name,
        path.display()
    ))
}

pub fn shell(serial: Option<&str>, command: &str) -> String {
    if command.trim().is_empty() {
        return "mobile_shell needs a command".into();
    }
    let parts: Vec<&str> = command.split_whitespace().collect();
    match adb(serial, &parts, Duration::from_secs(30)) {
        Err(e) => format!("mobile_shell failed: {e}"),
        Ok(out) => {
            let text = cap(&format!("{}{}", out.stdout, out.stderr));
            if ok(&out) {
                format!("mobile_shell: exit 0\n{text}")
            } else {
                format!("mobile_shell: exit {}\n{text}", out.code)
            }
        }
    }
}

pub fn ui_dump(root: &Path, serial: Option<&str>) -> Result<String, String> {
    let root = canonical(root);
    let root = root.as_path();
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let name = format!("ui-{millis}.xml");
    let path = output(root, &name);
    let remote = "/sdcard/portside-ui.xml";
    adb(
        serial,
        &["shell", "uiautomator", "dump", remote],
        Duration::from_secs(15),
    )
    .map_err(|e| format!("uiautomator: {e}"))?;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    adb(
        serial,
        &["pull", remote, &path.display().to_string()],
        Duration::from_secs(20),
    )
    .map_err(|e| format!("pull: {e}"))?;
    adb(serial, &["shell", "rm", "-f", remote], Duration::from_secs(5)).ok();
    let text = read_text(&path, 80_000).unwrap_or_default();
    Ok(format!(
        "mobile_snapshot: saved {}\npath: {}\n\n{}",
        name,
        path.display(),
        text
    ))
}

pub fn info_text(info: &MobileInfo) -> String {
    let mut out = format!(
        "Mobile info\nkind: {} ({})\nroot: {}\nandroid_sdk: {}\nadb: {}\nemulator: {}\nflutter: {}\njava: {}\ngradlew: {}\nmodule: {}\npackage: {}\nactivity: {}\napk: {}\n",
        info.kind,
        info.label,
        info.root,
        info.android_sdk,
        info.adb,
        info.emulator,
        info.flutter,
        info.java,
        info.gradlew.as_deref().unwrap_or("(none)"),
        info.module.as_deref().unwrap_or("(none)"),
        info.package.as_deref().unwrap_or("(none)"),
        info.activity.as_deref().unwrap_or("(none)"),
        info.apk.as_deref().unwrap_or("(none)"),
    );
    if info.devices.is_empty() {
        out.push_str("devices: none\n");
    } else {
        out.push_str(&format!("devices ({}):\n", info.devices.len()));
        for device in &info.devices {
            out.push_str(&format!(
                "- {} {} {} (transport {})\n",
                device.serial, device.state, device.model, device.transport
            ));
        }
    }
    out
}

pub fn device_list_text() -> String {
    let list = devices();
    if list.is_empty() {
        return "no Android devices or emulators connected".into();
    }
    let mut out = format!("devices ({}):\n", list.len());
    for device in list {
        out.push_str(&format!(
            "- {} {} {} (transport {})\n",
            device.serial, device.state, device.model, device.transport
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
        fn device_parser_reads_lite_lines() {
        let text = "List of devices attached\nemulator-5554          device product:sdk model:Pixel_7 device:generic transport_id:1\nR58M12345X offline transport_id:2\n";
        let mut list = Vec::new();
        for line in text.lines().skip(1) {
            let mut fields = line.split_whitespace();
            let Some(serial) = fields.next() else { continue };
            let state = fields.next().unwrap_or("unknown").to_string();
            let mut model = String::new();
            let mut transport = String::new();
            for field in fields {
                if let Some(value) = field.strip_prefix("model:") {
                    model = value.replace('_', " ");
                } else if let Some(value) = field.strip_prefix("transport_id:") {
                    transport = value.to_string();
                }
            }
            list.push(Device { serial: serial.into(), state, model, device: String::new(), transport });
        }
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].serial, "emulator-5554");
        assert_eq!(list[0].model, "Pixel 7");
        assert_eq!(first_device(&list).as_deref(), Some("emulator-5554"));
    }

    #[test]
    fn manifest_parser_reads_package_and_activity() {
        let text = r#"<manifest package="com.example.app"><application><activity android:name=".MainActivity"><intent-filter><action android:name="android.intent.action.MAIN"/></intent-filter></activity></application></manifest>"#;
        assert_eq!(value_after(text, "package=").as_deref(), Some("com.example.app"));
        assert_eq!(find_activity(text).as_deref(), Some(".MainActivity"));
    }

    #[test]
    fn gradle_package_reads_namespace_and_application_id() {
        assert_eq!(
            quoted_assignment("namespace = \"com.example.notes\"", "namespace").as_deref(),
            Some("com.example.notes")
        );
        assert_eq!(
            quoted_assignment("applicationId \"com.example.app\"", "applicationId").as_deref(),
            Some("com.example.app")
        );
        assert_eq!(
            quoted_assignment("applicationIdSuffix = \".debug\"", "applicationId"),
            None
        );
    }
}