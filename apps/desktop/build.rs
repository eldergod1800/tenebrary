use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("org.pim.desktop").qml_files(["qml/Main.qml"]))
        .qt_module("Widgets")
        .qt_module("Quick")
        .files(["src/bridge.rs"])
        .build();
}
