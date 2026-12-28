//! Android: a game packed by `wayfire apk` is started by Android through `android_main`, which
//! [`android_main!`](crate::android_main) writes, and finds the files it was packed with unpacked in
//! its working folder.

#[cfg(target_os = "android")]
pub use app::{APP, AndroidApp, run_android, run_android_with};
#[cfg(target_os = "android")]
pub(crate) use app::{ask_cutout, buzz, cutout, immerse};

/// Write the entry point an Android app is started through, in a game's `src/lib.rs`.
/// `build` makes the world: `wayfire_engine::android_main!(build);`, or `android_main!(front, build)` for a
/// game with a title, icon and splash of its own. Elsewhere it writes nothing.
#[macro_export]
macro_rules! android_main {
    ($build:expr) => {
        $crate::android_main!($crate::Front::default(), $build);
    };
    ($front:expr, $build:expr) => {
        #[cfg(target_os = "android")]
        #[unsafe(no_mangle)]
        fn android_main(app: $crate::AndroidApp) {
            $crate::run_android_with(app, $front, $build)
        }
    };
}

#[cfg(target_os = "android")]
mod app {
    use std::ffi::CString;
    use std::io::{Error, ErrorKind, Read};
    use std::path::Path;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use jni::objects::{JObject, JValue};
    use jni::vm::JavaVM;
    use jni::{jni_sig, jni_str};
    pub use winit::platform::android::activity::AndroidApp;

    use crate::{Front, World, window};

    /// The app as Android gave it, which the event loop is built of.
    pub static APP: OnceLock<AndroidApp> = OnceLock::new();

    /// Put the status and navigation bars away, until a swipe brings them for a moment. Android has
    /// them back after the window has lost focus, so this is asked for each time it is gained. A
    /// screen's notch is left to Android, which keeps the window clear of it.
    pub(crate) fn immerse() {
        let Some(app) = APP.get().cloned() else { return };
        let again = app.clone();
        again.run_on_java_main_thread(Box::new(move || {
            // SAFETY: the pointers are the running app's own, and this is Java's main thread
            let jvm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
            let done = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
                let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as _) };
                let window = env.call_method(&activity, jni_str!("getWindow"), jni_sig!(() -> android.view.Window), &[])?.l()?;
                let view = env.call_method(&window, jni_str!("getDecorView"), jni_sig!(() -> android.view.View), &[])?.l()?;
                // stable layout under both bars, both hidden, back again only for a moment on a swipe
                let flags = [JValue::Int(0x100 | 0x200 | 0x400 | 0x2 | 0x4 | 0x1000)];
                env.call_method(&view, jni_str!("setSystemUiVisibility"), jni_sig!((jint) -> ()), &flags)?;
                Ok(())
            });
            if let Err(e) = done {
                eprintln!("cannot hide the system bars: {e}");
            }
        }));
    }

    /// Pixels in from the left, top, right and bottom of the window that the screen's cutout takes,
    /// as Android last said.
    static CUTOUT: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];

    pub(crate) fn cutout() -> [u32; 4] {
        [0, 1, 2, 3].map(|side| CUTOUT[side].load(Relaxed))
    }

    /// Ask Android what the screen's cutout takes of the window; `cutout` has the answer once Java's
    /// main thread has given it. A window that Android keeps clear of the cutout is told of none.
    pub(crate) fn ask_cutout() {
        // before Android 9 no screen says that it has one, and there is nothing to ask
        if AndroidApp::sdk_version() < 28 {
            return;
        }
        let Some(app) = APP.get().cloned() else { return };
        let again = app.clone();
        again.run_on_java_main_thread(Box::new(move || {
            // SAFETY: the pointers are the running app's own, and this is Java's main thread
            let jvm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
            let done = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
                let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as _) };
                let window = env.call_method(&activity, jni_str!("getWindow"), jni_sig!(() -> android.view.Window), &[])?.l()?;
                let view = env.call_method(&window, jni_str!("getDecorView"), jni_sig!(() -> android.view.View), &[])?.l()?;
                let insets = env.call_method(&view, jni_str!("getRootWindowInsets"), jni_sig!(() -> android.view.WindowInsets), &[])?.l()?;
                // none before the window is laid out, and no cutout on most screens
                let mut found = [0; 4];
                if !insets.is_null() {
                    let cut = env.call_method(&insets, jni_str!("getDisplayCutout"), jni_sig!(() -> android.view.DisplayCutout), &[])?.l()?;
                    if !cut.is_null() {
                        found = [
                            env.call_method(&cut, jni_str!("getSafeInsetLeft"), jni_sig!(() -> jint), &[])?.i()?,
                            env.call_method(&cut, jni_str!("getSafeInsetTop"), jni_sig!(() -> jint), &[])?.i()?,
                            env.call_method(&cut, jni_str!("getSafeInsetRight"), jni_sig!(() -> jint), &[])?.i()?,
                            env.call_method(&cut, jni_str!("getSafeInsetBottom"), jni_sig!(() -> jint), &[])?.i()?,
                        ];
                    }
                }
                for (kept, pixels) in CUTOUT.iter().zip(found) {
                    kept.store(pixels.max(0) as u32, Relaxed);
                }
                Ok(())
            });
            if let Err(e) = done {
                eprintln!("cannot ask for the screen's cutout: {e}");
            }
        }));
    }

    /// Shake the phone for so many milliseconds. Without the permission Android refuses, and that is
    /// said once a call.
    pub(crate) fn buzz(milliseconds: u32) {
        let Some(app) = APP.get().cloned() else { return };
        let again = app.clone();
        again.run_on_java_main_thread(Box::new(move || {
            // SAFETY: the pointers are the running app's own, and this is Java's main thread
            let jvm = unsafe { JavaVM::from_raw(app.vm_as_ptr() as _) };
            let done = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
                let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as _) };
                let service = env.new_string("vibrator")?;
                let asked = [JValue::Object(&service)];
                let vibrator = env.call_method(&activity, jni_str!("getSystemService"), jni_sig!((java.lang.String) -> java.lang.Object), &asked)?.l()?;
                env.call_method(&vibrator, jni_str!("vibrate"), jni_sig!((jlong) -> ()), &[JValue::Long(milliseconds.into())])?;
                Ok(())
            });
            if let Err(e) = done {
                eprintln!("cannot shake the phone: {e}");
            }
        }));
    }

    /// The list `wayfire apk` writes of the files it packed: a stamp, then a path a line.
    const LIST: &str = "wayfire.files";

    /// `run` on Android. The packed files are in the working folder, so a game reads them by the
    /// paths they were packed under. `data_dir` is a folder beside it, which an update leaves be.
    pub fn run_android(app: AndroidApp, build: impl FnOnce() -> World + 'static) {
        run_android_with(app, Front::default(), build)
    }

    /// `run_with` on Android: `run_android` with a game's own `Front`.
    pub fn run_android_with(app: AndroidApp, front: Front, build: impl FnOnce() -> World + 'static) {
        let home = app.internal_data_path().expect("an app has a folder of its own");
        let files = home.join("game");
        if let Err(e) = unpack(&app, &files) {
            eprintln!("cannot unpack the game's files: {e}");
        }
        // SAFETY: the game has only just started, and nothing of it reads the environment yet
        unsafe { std::env::set_var("XDG_DATA_HOME", home.join("data")) };
        // what the card compiles of pipelines is kept for the next start (`Card::open_keeping`)
        // SAFETY: as above
        unsafe { std::env::set_var("WAYFIRE_PIPELINES", home.join("pipelines")) };
        if let Err(e) = std::env::set_current_dir(&files) {
            eprintln!("cannot go to {}: {e}", files.display());
        }
        let _ = APP.set(app);
        window::open(front, Box::new(build));
        // A process has one event loop: a game left and opened again starts anew. Not by
        // `std::process::exit`: that first runs what C++ has left to do at the end of a program,
        // which takes apart what Android's own threads are still using, and the app is killed for
        // it as it closes (`pthread_mutex_lock called on a destroyed mutex`). The game has saved
        // what it keeps when it was told it was closing.
        unsafe extern "C" {
            fn _exit(code: i32) -> !;
        }
        let _ = std::io::Write::flush(&mut std::io::stdout());
        // SAFETY: C's own way out of a process at once, which takes a number and never comes back
        unsafe { _exit(0) }
    }

    /// Copy the APK's files into `to`, once for each build of it.
    fn unpack(app: &AndroidApp, to: &Path) -> std::io::Result<()> {
        let assets = app.asset_manager();
        let open = |name: &str| -> std::io::Result<_> {
            assets.open(&CString::new(name)?).ok_or_else(|| Error::new(ErrorKind::NotFound, name.to_string()))
        };
        std::fs::create_dir_all(to)?;
        // no list: nothing was packed
        let Ok(mut list) = open(LIST) else { return Ok(()) };
        let mut packed = String::new();
        list.read_to_string(&mut packed)?;
        let done = to.join(LIST);
        if std::fs::read_to_string(&done).is_ok_and(|had| had == packed) {
            return Ok(());
        }
        std::fs::remove_dir_all(to)?;
        std::fs::create_dir_all(to)?;
        for name in packed.lines().skip(1) {
            let file = to.join(name);
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            std::io::copy(&mut open(name)?, &mut std::fs::File::create(file)?)?;
        }
        // last, so that a copy cut short is made again
        std::fs::write(done, packed)
    }
}
