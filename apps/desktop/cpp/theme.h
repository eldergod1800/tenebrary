// SPDX-License-Identifier: GPL-3.0-or-later
// The Ink look: pim's own dark color scheme and the Inter typeface,
// applied to this app only (the system theme is left alone).
#pragma once

#include <QColor>
#include <QFont>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QPalette>
#include <QString>

inline void pim_apply_ink(const QString &schemePath)
{
    // Kirigami's desktop style reads its colors through KColorScheme,
    // which honors this per-application scheme file.
    qApp->setProperty("KDE_COLOR_SCHEME_PATH", schemePath);

    // Wayland app id = the installed tenebrary.desktop, so Plasma shows its
    // name and icon (a Nix-wrapped binary would otherwise be ".tenebrary-wrapped").
    QGuiApplication::setDesktopFileName(QStringLiteral("tenebrary"));

    // Controls drawn by the Breeze QStyle use the application palette.
    QPalette p;
    const auto set = [&p](QPalette::ColorRole role, const char *hex) { p.setColor(QPalette::All, role, QColor(QLatin1String(hex))); };
    set(QPalette::Window, "#17181c");
    set(QPalette::WindowText, "#e8e8ec");
    set(QPalette::Base, "#1d1f24");
    set(QPalette::AlternateBase, "#1b1d22");
    set(QPalette::Text, "#e8e8ec");
    set(QPalette::Button, "#24262d");
    set(QPalette::ButtonText, "#e8e8ec");
    set(QPalette::Highlight, "#5b4fc4");
    set(QPalette::HighlightedText, "#ffffff");
    set(QPalette::ToolTipBase, "#24262d");
    set(QPalette::ToolTipText, "#e8e8ec");
    set(QPalette::PlaceholderText, "#8b8e99");
    set(QPalette::Link, "#b7adff");
    set(QPalette::LinkVisited, "#c9c3ff");
    set(QPalette::BrightText, "#ffffff");
    set(QPalette::Light, "#33363e");
    set(QPalette::Midlight, "#2c2e36");
    set(QPalette::Mid, "#202228");
    set(QPalette::Dark, "#121316");
    set(QPalette::Shadow, "#000000");
    for (auto role : {QPalette::Text, QPalette::WindowText, QPalette::ButtonText})
        p.setColor(QPalette::Disabled, role, QColor(QLatin1String("#6e717c")));
    QGuiApplication::setPalette(p);

    // Inter, bundled (SIL Open Font License; fonts/Inter-OFL.txt).
    const int id = QFontDatabase::addApplicationFont(QStringLiteral(":/qt/qml/org/pim/desktop/fonts/InterVariable.ttf"));
    const QStringList families = QFontDatabase::applicationFontFamilies(id);
    if (!families.isEmpty()) {
        QFont f(families.first());
        f.setPointSizeF(10.0);
        f.setHintingPreference(QFont::PreferNoHinting);
        QGuiApplication::setFont(f);
    }
}
