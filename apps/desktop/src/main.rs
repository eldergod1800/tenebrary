// SPDX-License-Identifier: GPL-3.0-or-later
mod bridge;
mod clipping;
mod fido;
mod syncing;

use cxx_qt_lib::{QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;

/// The app's look: the Ink color schemes (written next to the app's data so
/// KColorScheme can read it) and the bundled Inter font.
fn apply_ink() {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("pim"); // the data folder keeps its first name (see docs/DESIGN.md)
    for (name, text) in [("Ink.colors", include_str!("../theme/Ink.colors")), ("InkLight.colors", include_str!("../theme/InkLight.colors"))] {
        let path = base.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            let _ = std::fs::create_dir_all(&base);
            let _ = std::fs::write(&path, text);
        }
    }
    bridge::qobject::pim_apply_ink(&QString::from(base.to_string_lossy().as_ref()));
}

/// No crash files: they would hold the notes and the key.
fn no_crash_files() {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: plain system calls with valid arguments.
    let ok = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &none) == 0 };
    if !ok {
        eprintln!("tenebrary: couldn't turn off crash files: {}", std::io::Error::last_os_error());
    }
}

/// Keeps the open vault out of reach of other programs of the same user: no
/// reading of this program's memory through /proc or a debugger.
fn protect_memory() {
    // SAFETY: plain system call with valid arguments.
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        eprintln!("tenebrary: couldn't protect its memory: {}", std::io::Error::last_os_error());
    }
}

fn main() {
    no_crash_files();
    cxx_qt::init_crate!(cxx_qt_lib);
    cxx_qt::init_qml_module!("org.pim.desktop");

    // Follow the Plasma look when nothing else is set.
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
        std::env::set_var("QT_QUICK_CONTROLS_STYLE", "org.kde.desktop");
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    // Read before Qt starts: Qt uses up the token (Wayland's permission to
    // bring a window to the front) for its own first window.
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();

    // An AppImage brings its own icons; Qt and KDE both look in these folders.
    if let (Some(_), Some(app)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
        let mut dirs = std::env::var_os("XDG_DATA_DIRS").filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        dirs.push(":");
        dirs.push(std::path::Path::new(&app).join("usr/share"));
        std::env::set_var("XDG_DATA_DIRS", dirs);
    }
    // An AppImage has one platform theme: the one with the desktop's own file
    // dialogs. Programs started from here shouldn't get that setting.
    let own_theme = std::env::var_os("APPIMAGE").is_some() && std::env::var_os("QT_QPA_PLATFORMTHEME").is_none();
    if own_theme {
        std::env::set_var("QT_QPA_PLATFORMTHEME", "xdgdesktopportal");
    }
    let mut app = QApplication::new();
    if own_theme {
        std::env::remove_var("QT_QPA_PLATFORMTHEME");
    }
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("tenebrary"));
        app.as_mut().set_organization_name(&QString::from("tenebrary"));
        app.as_mut().set_organization_domain(&QString::from("4mortals.com"));
    }
    bridge::qobject::pim_desktop_file();
    // One running copy per vault: starting it again brings that one forward.
    if !has("--selftest") {
        let request = if has("--quick-memo") {
            "quick-memo"
        } else if has("--background") {
            "background"
        } else {
            "show"
        };
        let vault = std::env::var("PIM_VAULT_DIR").unwrap_or_default();
        if bridge::qobject::pim_hand_over(&QString::from(request), &QString::from(token.as_str()), &QString::from(vault.as_str())) {
            return;
        }
    }
    // The desktop's portal looks us up in /proc once, which it can't do any more
    // when our memory is protected. Nothing is unlocked yet.
    if !has("--selftest") {
        bridge::qobject::pim_meet_portal();
    }
    protect_memory();
    apply_ink();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/org/pim/desktop/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        let code = app.exec();
        bridge::clear_pictures();
        std::process::exit(code);
    }
}
