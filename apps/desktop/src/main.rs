// SPDX-License-Identifier: GPL-3.0-or-later
mod bridge;
mod fido;
mod syncing;

use cxx_qt_lib::{QQmlApplicationEngine, QString, QUrl};
use cxx_qt_lib_extras::QApplication;

/// pim's look: the Ink color scheme (written next to the app's data so
/// KColorScheme can read it) and the bundled Inter font.
fn apply_ink() {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir)
        .join("pim"); // the data folder keeps its first name (see docs/DESIGN.md)
    let path = base.join("Ink.colors");
    let text = include_str!("../theme/Ink.colors");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
        let _ = std::fs::create_dir_all(&base);
        let _ = std::fs::write(&path, text);
    }
    bridge::qobject::pim_apply_ink(&QString::from(path.to_string_lossy().as_ref()));
}

fn main() {
    cxx_qt::init_crate!(cxx_qt_lib);
    cxx_qt::init_qml_module!("org.pim.desktop");

    // Follow the Plasma look when nothing else is set.
    if std::env::var_os("QT_QUICK_CONTROLS_STYLE").is_none() {
        std::env::set_var("QT_QUICK_CONTROLS_STYLE", "org.kde.desktop");
    }

    let mut app = QApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("tenebrary"));
        app.as_mut().set_organization_name(&QString::from("tenebrary"));
        app.as_mut().set_organization_domain(&QString::from("4mortals.com"));
    }
    apply_ink();
    let mut engine = QQmlApplicationEngine::new();
    if let Some(engine) = engine.as_mut() {
        engine.load(&QUrl::from("qrc:/qt/qml/org/pim/desktop/qml/Main.qml"));
    }
    if let Some(app) = app.as_mut() {
        std::process::exit(app.exec());
    }
}
