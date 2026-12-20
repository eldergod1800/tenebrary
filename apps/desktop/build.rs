use cxx_qt_build::{CxxQtBuilder, QmlModule};

fn main() {
    CxxQtBuilder::new_qml_module(QmlModule::new("org.pim.desktop").qml_files([
        "qml/Main.qml",
        "qml/UnlockPage.qml",
        "qml/NotesPage.qml",
        "qml/NoteEditorPage.qml",
        "qml/RichEditor.qml",
        "qml/LinkPicker.qml",
        "qml/MemosPage.qml",
        "qml/MemoCard.qml",
        "qml/MemoDialog.qml",
        "qml/TrashPage.qml",
        "qml/SettingsPage.qml",
        "qml/ComingSoonPage.qml",
        "qml/SelfTest.qml",
        "qml/ExportDialog.qml",
        "qml/ImportDialog.qml",
        "qml/TasksPage.qml",
        "qml/TaskRow.qml",
        "qml/TaskDetailPage.qml",
    ]))
    .qt_module("Widgets")
    .qt_module("Quick")
    .qt_module("Gui")
    .cpp_files(["cpp/documenthandler.h", "cpp/documenthandler.cpp", "cpp/devtools.h"])
    .files(["src/bridge.rs"])
    .build();
}
