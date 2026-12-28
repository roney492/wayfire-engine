//! `wayfire apk`: pack the game of this folder into a signed APK, and with `--install` or `--run`
//! put it on a phone over adb. It takes the Android SDK with an NDK, and a JDK; no Gradle.
//!
//! The game's `src/lib.rs` says where it starts, `wayfire_engine::android_main!(build);`, and its
//! `Cargo.toml` what is packed:
//!
//! ```toml
//! [package.metadata.apk]
//! id = "com.example.mygame"              # its name on the phone, and in a store
//! label = "My game"                      # under its icon
//! icon = "art/icon.png"
//! version-code = 1                       # higher for each version given out
//! assets = { "models" = "art/models" }   # in the game's working folder on the phone = from here
//! ```
//!
//! Without `--keystore` it is signed with the debug key of the SDK, which a store does not take.
//! A key's password is never given on the command line: it is read from `--password-file`, or from
//! `WAYFIRE_KEYSTORE_PASSWORD`.
//!
//! A store takes only libraries made for 16 KB pages, so with `--keystore` one that is not fails the
//! build. NDK r28 and newer have them so; `WAYFIRE_LIBCXX` names a `libc++_shared.so` to pack in
//! place of an older NDK's.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

pub const USAGE: &str = "wayfire apk [--install] [--run] [--emulator] [--keystore FILE --alias NAME [--password-file FILE]] [cargo build arguments]";

/// The oldest Android that has the sound the engine plays through.
const MIN_SDK: u32 = 26;

#[derive(Default)]
struct Asked {
    install: bool,
    run: bool,
    emulator: bool,
    keystore: Option<String>,
    alias: Option<String>,
    password_file: Option<String>,
    cargo: Vec<String>,
}

fn asked(args: Vec<String>) -> Result<Asked, String> {
    let mut asked = Asked::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} takes a value\nusage: {USAGE}"));
        match arg.as_str() {
            "--install" => asked.install = true,
            "--run" => (asked.install, asked.run) = (true, true),
            "--emulator" => asked.emulator = true,
            "--keystore" => asked.keystore = Some(value()?),
            "--alias" => asked.alias = Some(value()?),
            "--password-file" => asked.password_file = Some(value()?),
            "--" => {}
            _ => asked.cargo.push(arg),
        }
    }
    if asked.keystore.is_some() && asked.alias.is_none() {
        return Err("--keystore takes an --alias, the key's name in it".into());
    }
    Ok(asked)
}

pub fn apk(args: Vec<String>) -> i32 {
    match asked(args).and_then(pack) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Run a tool to its end, its words shown; an error if it cannot, or does not succeed.
fn tool(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{name} ended with {status}")),
        Err(e) => Err(format!("cannot run {name}: {e}")),
    }
}

/// The numbers in a folder's name, to say which of two versions is the later.
fn version(path: &Path) -> Vec<u32> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}

/// The latest of the versions that are folders of `folder`.
fn newest(folder: &Path) -> Result<PathBuf, String> {
    let found = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
    found.max_by_key(|p| version(p)).ok_or_else(|| format!("there is nothing in {}", folder.display()))
}

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn sdk() -> Result<PathBuf, String> {
    let usual = [("LOCALAPPDATA", "Android/Sdk"), ("HOME", "Android/Sdk"), ("HOME", "Library/Android/sdk")];
    var("ANDROID_HOME")
        .or_else(|| var("ANDROID_SDK_ROOT"))
        .into_iter()
        .chain(usual.into_iter().filter_map(|(home, rest)| var(home).map(|h| h.join(rest))))
        .find(|folder| folder.is_dir())
        .ok_or_else(|| "no Android SDK: set ANDROID_HOME to its folder".into())
}

/// A program of the JDK.
fn java(name: &str) -> Command {
    let program = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    match var("JAVA_HOME") {
        Some(home) => Command::new(home.join("bin").join(program)),
        None => Command::new(program),
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// What the game's `Cargo.toml` says of it, and of the APK to be made of it.
struct Game {
    id: String,
    label: String,
    icon: Option<PathBuf>,
    version_code: u64,
    version_name: String,
    orientation: String,
    /// The game shakes the phone (`World::buzz`), which Android wants asked for.
    vibrates: bool,
    /// Where in the game's working folder on the phone, and from where here.
    assets: Vec<(String, PathBuf)>,
    /// The library cargo makes, by its name with no `lib` before it.
    library: String,
    target: PathBuf,
}

fn game() -> Result<Game, String> {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let all: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let here = std::env::current_dir().and_then(std::fs::canonicalize).map_err(|e| e.to_string())?;
    let package = all["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| {
            let manifest = p["manifest_path"].as_str().map(Path::new).and_then(Path::parent);
            manifest.and_then(|folder| std::fs::canonicalize(folder).ok()).as_deref() == Some(&here)
        })
        .ok_or("no game here: run this in the folder of the game's Cargo.toml")?;
    let said = &package["metadata"]["apk"];
    let text = |key: &str| said[key].as_str().map(str::to_string);
    let name = package["name"].as_str().unwrap_or_default();
    let library = package["targets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["kind"].as_array().into_iter().flatten().any(|k| k.as_str().is_some_and(|k| k.ends_with("lib"))))
        .and_then(|t| t["name"].as_str())
        .ok_or("an app is started through src/lib.rs, which this game has none of")?
        .replace('-', "_");
    Ok(Game {
        id: text("id").ok_or("say the app's id in Cargo.toml: [package.metadata.apk] id = \"com.example.mygame\"")?,
        label: text("label").unwrap_or_else(|| name.to_string()),
        icon: text("icon").map(PathBuf::from),
        version_code: said["version-code"].as_u64().unwrap_or(1),
        version_name: text("version-name").unwrap_or_else(|| package["version"].as_str().unwrap_or("1").to_string()),
        orientation: text("orientation").unwrap_or_else(|| "sensorLandscape".into()),
        vibrates: said["vibrates"].as_bool().unwrap_or(false),
        assets: said["assets"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(to, from)| from.as_str().map(|from| (to.clone(), PathBuf::from(from))))
            .collect(),
        library,
        target: all["target_directory"].as_str().map(PathBuf::from).ok_or("cargo says no target folder")?,
    })
}

fn xml(game: &Game, target_sdk: u32, debuggable: bool) -> String {
    let icon = if game.icon.is_some() { "\n        android:icon=\"@mipmap/icon\"" } else { "" };
    let vibrate = if game.vibrates { "\n    <uses-permission android:name=\"android.permission.VIBRATE\"/>" } else { "" };
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="{id}" android:versionCode="{code}" android:versionName="{name}">
    <uses-sdk android:minSdkVersion="{MIN_SDK}" android:targetSdkVersion="{target_sdk}"/>{vibrate}
    <application android:label="{label}"{icon}
        android:hasCode="false" android:extractNativeLibs="true" android:debuggable="{debuggable}">
        <activity android:name="android.app.NativeActivity" android:exported="true"
            android:screenOrientation="{orientation}"
            android:theme="@android:style/Theme.NoTitleBar.Fullscreen"
            android:configChanges="orientation|keyboard|keyboardHidden|screenSize|smallestScreenSize|screenLayout|uiMode|density">
            <meta-data android:name="android.app.lib_name" android:value="{library}"/>
            <intent-filter>
                <action android:name="android.intent.action.MAIN"/>
                <category android:name="android.intent.category.LAUNCHER"/>
            </intent-filter>
        </activity>
    </application>
</manifest>
"#,
        id = escaped(&game.id),
        code = game.version_code,
        name = escaped(&game.version_name),
        label = escaped(&game.label),
        orientation = escaped(&game.orientation),
        library = game.library,
    )
}

/// Copy a file or a folder, noting each file by its path under the assets. Names beginning with `.`
/// and folders with `_` are not the game's to ship.
fn copy(from: &Path, to: &Path, name: &str, list: &mut Vec<String>) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("cannot copy {}: {e}", from.display());
    if from.is_dir() {
        for entry in std::fs::read_dir(from).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            let child = entry.file_name().to_string_lossy().into_owned();
            if !child.starts_with('.') && !(child.starts_with('_') && entry.path().is_dir()) {
                copy(&entry.path(), &to.join(&child), &format!("{name}/{child}"), list)?;
            }
        }
    } else {
        std::fs::create_dir_all(to.parent().expect("a file is in a folder")).map_err(fail)?;
        std::fs::copy(from, to).map_err(fail)?;
        list.push(name.to_string());
    }
    Ok(())
}

/// What is put into the APK after it is linked, by the names it is to have in it. The assets are not
/// given to `aapt2`, which on Windows writes their names with backslashes, and Android finds none.
fn added(abi: &str, library: &str, assets: &[String]) -> Vec<String> {
    let libraries = [library, "libc++_shared.so"].map(|name| format!("lib/{abi}/{name}"));
    let assets = assets.iter().map(String::as_str).chain(["wayfire.files"]).map(|name| format!("assets/{name}"));
    libraries.into_iter().chain(assets).collect()
}

/// Whether a 64-bit library loads where memory pages are 16 KB: all of it that is loaded is aligned
/// to that.
fn aligned(library: &[u8]) -> bool {
    let number = |at: usize, long: usize| library.get(at..at + long).map(|b| b.iter().rev().fold(0u64, |n, &b| n << 8 | u64::from(b)));
    let (Some(first), Some(size), Some(count)) = (number(32, 8), number(54, 2), number(56, 2)) else { return false };
    let mut headers = (0..count).map(|i| (first + i * size) as usize);
    library.starts_with(b"\x7fELF") && headers.all(|at| number(at, 4) != Some(1) || number(at + 48, 8).is_some_and(|to| to >= 0x4000))
}

/// Have cargo give these flags to rustc, after those that are set. With some in the environment, one to
/// a \x1f or one to a space, cargo looks at none in its settings, and so they are put there with them.
fn with_flags<'a>(cargo: &'a mut Command, triple: &str, flags: &[String], encoded: Option<String>, spaced: Option<String>) -> &'a mut Command {
    match encoded.or(spaced.map(|s| s.split_whitespace().collect::<Vec<_>>().join("\x1f"))) {
        Some(set) => {
            let all: Vec<&str> = set.split('\x1f').filter(|f| !f.is_empty()).chain(flags.iter().map(String::as_str)).collect();
            cargo.env("CARGO_ENCODED_RUSTFLAGS", all.join("\x1f"))
        }
        // (a list in TOML, as a folder's name may have a space in it)
        None => cargo.arg("--config").arg(format!("target.{triple}.rustflags={flags:?}")),
    }
}

fn pack(asked: Asked) -> Result<(), String> {
    let game = game()?;
    let (triple, abi) = match asked.emulator {
        true => ("x86_64-linux-android", "x86_64"),
        false => ("aarch64-linux-android", "arm64-v8a"),
    };

    let sdk = sdk()?;
    let ndk = var("ANDROID_NDK_HOME").map_or_else(|| newest(&sdk.join("ndk")), Ok)?;
    let llvm = newest(&ndk.join("toolchains/llvm/prebuilt"))?;
    let tools = newest(&sdk.join("build-tools"))?;
    let platform = newest(&sdk.join("platforms"))?;
    let target_sdk = version(&platform).first().copied().ok_or("no platform in the SDK")?;
    let program = |folder: &Path, name: &str| folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let wrapper = if cfg!(windows) { ".cmd" } else { "" };
    let clang = llvm.join(format!("bin/{triple}{MIN_SDK}-clang{wrapper}"));
    let clangpp = llvm.join(format!("bin/{triple}{MIN_SDK}-clang++{wrapper}"));

    // the game, as a library the activity loads
    let (upper, under) = (triple.to_uppercase().replace('-', "_"), triple.replace('-', "_"));
    // pages of 16 KB, which Android 15 may have; and `~` for the folder of whoever builds it, whose
    // name would else be in the library, in the path of each source file that can panic
    let mut flags = vec!["-Clink-arg=-Wl,-z,max-page-size=16384".to_string()];
    flags.extend(var("USERPROFILE").or_else(|| var("HOME")).map(|home| format!("--remap-path-prefix={}=~", home.display())));
    let set = |name: &str| std::env::var(name).ok();
    tool(with_flags(&mut Command::new("cargo"), triple, &flags, set("CARGO_ENCODED_RUSTFLAGS"), set("RUSTFLAGS"))
        .args(["rustc", "--lib", "--release", "--target", triple, "--crate-type", "cdylib"])
        .args(&asked.cargo)
        // meshopt asks for Linux's C++ library, of which Android has only a stub; and a symbol
        // nothing has is to fail the build here, not the game's start on the phone
        .args(["--", "-Clink-arg=-lc++_shared", "-Clink-arg=-Wl,--no-undefined"])
        .env(format!("CARGO_TARGET_{upper}_LINKER"), &clang)
        .env(format!("CC_{under}"), &clang)
        .env(format!("CXX_{under}"), &clangpp)
        .env(format!("AR_{under}"), program(&llvm.join("bin"), "llvm-ar")))?;

    // what goes into the APK, laid out afresh
    let out = game.target.join("apk").join(&game.library);
    let staging = out.join(abi);
    let _ = std::fs::remove_dir_all(&staging);
    let libs = staging.join("lib").join(abi);
    let fail = |e: std::io::Error| format!("cannot write in {}: {e}", staging.display());
    std::fs::create_dir_all(&libs).map_err(fail)?;
    let library = format!("lib{}.so", game.library);
    std::fs::copy(game.target.join(triple).join("release").join(&library), libs.join(&library)).map_err(fail)?;
    // the C++ the meshes' library is written in
    let cxx = var("WAYFIRE_LIBCXX").unwrap_or_else(|| llvm.join("sysroot/usr/lib").join(triple).join("libc++_shared.so"));
    std::fs::copy(cxx, libs.join("libc++_shared.so")).map_err(fail)?;
    for name in [library.as_str(), "libc++_shared.so"] {
        if !aligned(&std::fs::read(libs.join(name)).map_err(fail)?) {
            let said = format!("{name} is not made for 16 KB pages, which a store asks for: build with NDK r28 or newer (ANDROID_NDK_HOME), or name a libc++_shared.so that is in WAYFIRE_LIBCXX");
            if asked.keystore.is_some() {
                return Err(said);
            }
            eprintln!("warning: {said}");
        }
    }

    let assets = staging.join("assets");
    let mut list = Vec::new();
    for (to, from) in &game.assets {
        copy(from, &assets.join(to), to, &mut list)?;
    }
    std::fs::create_dir_all(&assets).map_err(fail)?;
    // the first line tells one build from another, so that the files are unpacked anew
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis());
    std::fs::write(assets.join("wayfire.files"), format!("{stamp}\n{}\n", list.join("\n"))).map_err(fail)?;

    let manifest = staging.join("AndroidManifest.xml");
    std::fs::write(&manifest, xml(&game, target_sdk, asked.keystore.is_none())).map_err(fail)?;

    let unaligned = staging.join("unaligned.apk");
    let mut link = Command::new(program(&tools, "aapt2"));
    link.args(["link", "-o"]).arg(&unaligned).arg("--manifest").arg(&manifest);
    link.arg("-I").arg(platform.join("android.jar"));
    if let Some(icon) = &game.icon {
        let folder = staging.join("res/mipmap-xxxhdpi");
        std::fs::create_dir_all(&folder).map_err(fail)?;
        std::fs::copy(icon, folder.join("icon.png")).map_err(|e| format!("the icon {}: {e}", icon.display()))?;
        let compiled = staging.join("res.zip");
        tool(Command::new(program(&tools, "aapt2")).args(["compile", "--dir"]).arg(staging.join("res")).arg("-o").arg(&compiled))?;
        link.arg(compiled);
    }
    tool(&mut link)?;
    for some in added(abi, &library, &list).chunks(100) {
        // (a command line on Windows has an end)
        tool(Command::new(program(&tools, "aapt"))
            .current_dir(&staging)
            .args(["add", "unaligned.apk"])
            .args(some)
            .stdout(std::process::Stdio::null()))?;
    }
    let aligned = staging.join("aligned.apk");
    tool(Command::new(program(&tools, "zipalign")).args(["-f", "4"]).arg(&unaligned).arg(&aligned))?;

    let apk = out.join(format!("{}-{abi}.apk", game.library));
    let signer = tools.join("lib/apksigner.jar");
    let mut sign = java("java");
    sign.arg("-jar").arg(&signer).args(["sign", "--ks"]);
    match &asked.keystore {
        Some(keystore) => {
            let password = match &asked.password_file {
                Some(file) => format!("file:{file}"),
                None => "env:WAYFIRE_KEYSTORE_PASSWORD".into(),
            };
            sign.arg(keystore).args(["--ks-key-alias", asked.alias.as_deref().unwrap_or_default(), "--ks-pass", &password]);
        }
        None => {
            sign.arg(debug_keystore()?).args(["--ks-key-alias", "androiddebugkey", "--ks-pass", "pass:android"]);
        }
    }
    tool(sign.arg("--out").arg(&apk).arg(&aligned))?;
    tool(java("java").arg("-jar").arg(&signer).arg("verify").arg(&apk))?;
    let size = std::fs::metadata(&apk).map_or(0, |m| m.len()) as f64 / 1e6;
    let key = if asked.keystore.is_some() { "your key" } else { "the debug key" };
    println!("made {} ({size:.1} MB), signed with {key}", apk.display());

    let adb = program(&sdk.join("platform-tools"), "adb");
    if asked.install {
        tool(Command::new(&adb).args(["install", "-r"]).arg(&apk))?;
    }
    if asked.run {
        tool(Command::new(&adb).args(["shell", "am", "start", "-n"]).arg(format!("{}/android.app.NativeActivity", game.id)))?;
        println!("what it prints: adb logcat -s RustStdoutStderr");
    }
    Ok(())
}

/// The key every SDK signs with for trying out, made if this one has none yet.
fn debug_keystore() -> Result<PathBuf, String> {
    let home = var("USERPROFILE").or_else(|| var("HOME")).ok_or("no home folder")?;
    let file = home.join(".android/debug.keystore");
    if !file.is_file() {
        std::fs::create_dir_all(home.join(".android")).map_err(|e| e.to_string())?;
        tool(java("keytool")
            .args(["-genkeypair", "-keystore"])
            .arg(&file)
            .args(["-storepass", "android", "-keypass", "android", "-alias", "androiddebugkey"])
            .args(["-keyalg", "RSA", "-keysize", "2048", "-validity", "10000"])
            .args(["-dname", "CN=Android Debug,O=Android,C=US"]))?;
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_says_what_the_game_said() {
        let game = Game {
            id: "com.example.game".into(),
            label: "Cats & \"dogs\"".into(),
            icon: None,
            version_code: 7,
            version_name: "1.2".into(),
            orientation: "sensorLandscape".into(),
            vibrates: false,
            assets: Vec::new(),
            library: "cats_dogs".into(),
            target: "target".into(),
        };
        let xml = xml(&game, 36, false);
        for said in ["android:label=\"Cats &amp; &quot;dogs&quot;\"", "android:versionCode=\"7\"", "value=\"cats_dogs\""] {
            assert!(xml.contains(said), "{said}");
        }
        assert!(!xml.contains("android:icon"));
    }

    #[test]
    fn everything_is_named_in_the_apk_with_forward_slashes() {
        let added = added("arm64-v8a", "libgame.so", &["models/a.glb".into()]);
        assert_eq!(added, ["lib/arm64-v8a/libgame.so", "lib/arm64-v8a/libc++_shared.so", "assets/models/a.glb", "assets/wayfire.files"]);
    }

    #[test]
    fn flags_for_rustc_go_with_those_that_are_set() {
        let flags = ["-Ca=b".to_string(), "--remap-path-prefix=C:\\Users\\Some One=~".to_string()];
        let given = |encoded: Option<&str>, spaced: Option<&str>| {
            let mut cargo = Command::new("cargo");
            with_flags(&mut cargo, "a-b", &flags, encoded.map(String::from), spaced.map(String::from));
            let said = cargo.get_args().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ");
            let env = cargo.get_envs().map(|(_, v)| v.expect("set").to_string_lossy().into_owned()).collect::<String>();
            (said, env)
        };
        let ours = "-Ca=b\x1f--remap-path-prefix=C:\\Users\\Some One=~";
        assert_eq!(given(None, None).0, r#"--config target.a-b.rustflags=["-Ca=b", "--remap-path-prefix=C:\\Users\\Some One=~"]"#);
        assert_eq!(given(None, Some("-Cx  -Cy")).1, format!("-Cx\x1f-Cy\x1f{ours}"));
        assert_eq!(given(Some("-Cx y"), Some("-Cz")).1, format!("-Cx y\x1f{ours}"));
        assert_eq!(given(None, Some("")).1, ours);
    }

    #[test]
    fn a_library_for_4_kb_pages_is_told_from_one_for_16() {
        // an ELF header and one program header after it, loaded and aligned as asked
        let library = |to: u64| {
            let mut bytes = vec![0; 64 + 56];
            bytes[..4].copy_from_slice(b"\x7fELF");
            // where the program headers are, how long each is, how many, and that it is one to load
            (bytes[32], bytes[54], bytes[56], bytes[64]) = (64, 56, 1, 1);
            bytes[64 + 48..64 + 56].copy_from_slice(&to.to_le_bytes());
            bytes
        };
        assert!(aligned(&library(0x4000)) && !aligned(&library(0x1000)));
        assert!(!aligned(b"not a library"));
    }

    #[test]
    fn the_latest_version_is_told_by_its_numbers() {
        assert!(version(Path::new("android-36")) > version(Path::new("android-9")));
        assert!(version(Path::new("26.1.10909125")) > version(Path::new("23.2.8568313")));
        let told = asked(["--run", "-j", "2"].map(String::from).to_vec()).expect("understood");
        assert!(told.install && told.run && told.cargo == ["-j", "2"]);
        assert!(asked(vec!["--keystore".into(), "k".into()]).is_err(), "a keystore with no alias");
    }
}
