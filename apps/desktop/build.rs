use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() {
    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("org.pim.desktop").qml_file(QmlFile::from("qml/Ink.qml").singleton(true)).qml_files([
        "qml/Main.qml",
        "qml/UnlockPage.qml",
        "qml/NotesPage.qml",
        "qml/NoteEditorPage.qml",
        "qml/RichEditor.qml",
        "qml/LinkPicker.qml",
        "qml/MemosPage.qml",
        "qml/MemoCard.qml",
        "qml/MemoDialog.qml",
        "qml/QuickMemo.qml",
        "qml/TrashPage.qml",
        "qml/SettingsPage.qml",
        "qml/AboutPage.qml",
        "qml/ComingSoonPage.qml",
        "qml/SelfTest.qml",
        "qml/ExportDialog.qml",
        "qml/ImportDialog.qml",
        "qml/RecoveryDialog.qml",
        "qml/TasksPage.qml",
        "qml/TaskRow.qml",
        "qml/DatePickerPopup.qml",
        "qml/TimePickerPopup.qml",
        "qml/TaskDetailPage.qml",
        "qml/TaskCalendar.qml",
        "qml/HabitsPage.qml",
        "qml/HabitRow.qml",
        "qml/HabitDetailPage.qml",
        "qml/JournalPage.qml",
        "qml/JournalEntryPage.qml",
        "qml/DatesPage.qml",
        "qml/MoveToJournalDialog.qml",
        "qml/DateDetailPage.qml",
        "qml/ItemMenu.qml",
        "qml/MoveDialog.qml",
        "qml/NavItem.qml",
        "qml/TitleField.qml",
        "qml/SectionLabel.qml",
        "qml/Sidebar.qml",
        "qml/PaneHeader.qml",
        "qml/PaneWidth.qml",
        "qml/PaneDivider.qml",
        "qml/InkButton.qml",
        "qml/InkHeader.qml",
        "qml/HeaderBand.qml",
    ]))
    .qt_module("Widgets")
    .qt_module("Quick")
    .qt_module("Gui")
    .qt_module("DBus")
    .cpp_files(["cpp/documenthandler.h", "cpp/documenthandler.cpp", "cpp/devtools.h", "cpp/notifier.h", "cpp/theme.h", "cpp/desktop.h"])
    .qrc_resources(["fonts/InterVariable.ttf", "icons/tenebrary.svg"])
    .files(["src/bridge.rs"]);
    // SAFETY: only adds the crate directory to the include path, so the
    // bridge can `include!("cpp/theme.h")`; no other compiler settings change.
    let builder = unsafe {
        builder.cc_builder(|cc| {
            cc.include(env!("CARGO_MANIFEST_DIR"));
        })
    };
    builder.build();
    // cxx-qt lists Qt6DBus before its generated static library, so with
    // --as-needed the D-Bus symbols the notifier uses go missing: link it
    // again after.
    println!("cargo:rustc-link-lib=dylib=Qt6DBus");
}
