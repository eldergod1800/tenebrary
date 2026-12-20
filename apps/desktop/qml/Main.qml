import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami
import org.pim.desktop

Kirigami.ApplicationWindow {
    id: root
    title: "pim"
    width: 1000; height: 700
    AppInfo { id: info }
    pageStack.initialPage: Kirigami.Page {
        title: "pim " + info.version
        Controls.Label { anchors.centerIn: parent; text: "Hello from Rust + Kirigami" }
    }
}
