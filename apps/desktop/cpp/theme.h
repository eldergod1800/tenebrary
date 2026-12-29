// SPDX-License-Identifier: GPL-3.0-or-later
// The Ink look: the app's own light and dark colors and the Inter typeface,
// applied to this app only (the system theme is left alone).
#pragma once

#include <QColor>
#include <QApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusVariant>
#include <QFont>
#include <QFontDatabase>
#include <QGuiApplication>
#include <QIcon>
#include <QObject>
#include <QPalette>
#include <QSettings>
#include <QVariantMap>
#include <QStandardPaths>
#include <QString>
#include <QStyleHints>
#include <QtQml/qqmlregistration.h>

// Light or dark: the user's choice, else what the desktop says.
namespace ink
{
inline QString &schemeDir()
{
    static QString dir;
    return dir;
}
// What Qt itself reported before our palette replaced the system's.
inline bool &qtSaysDark()
{
    static bool dark = true;
    return dark;
}

inline QString savedMode()
{
    const QString m = QSettings().value(QStringLiteral("theme"), QStringLiteral("system")).toString();
    return m == QLatin1String("dark") || m == QLatin1String("light") ? m : QStringLiteral("system");
}

// The freedesktop setting every big desktop publishes (Plasma, GNOME,
// Cinnamon, …): 1 = dark, 2 = light, 0 = no preference.
inline bool desktopIsDark()
{
    auto call = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.portal.Desktop"), QStringLiteral("/org/freedesktop/portal/desktop"),
                                               QStringLiteral("org.freedesktop.portal.Settings"), QStringLiteral("Read"));
    call << QStringLiteral("org.freedesktop.appearance") << QStringLiteral("color-scheme");
    const QDBusMessage r = QDBusConnection::sessionBus().call(call, QDBus::Block, 1500);
    if (r.type() == QDBusMessage::ReplyMessage && !r.arguments().isEmpty()) {
        QVariant v = r.arguments().constFirst();
        while (v.canConvert<QDBusVariant>())
            v = v.value<QDBusVariant>().variant();
        if (v.toUInt() == 1)
            return true;
        if (v.toUInt() == 2)
            return false;
    }
    return qtSaysDark();
}

inline bool wantsDark(const QString &mode)
{
    return mode == QLatin1String("dark") || (mode != QLatin1String("light") && desktopIsDark());
}

inline void applyColors(bool dark)
{
    // Kirigami's desktop style reads its colors through KColorScheme,
    // which honors this per-application scheme file.
    qApp->setProperty("KDE_COLOR_SCHEME_PATH", QString(schemeDir() + (dark ? QStringLiteral("/Ink.colors") : QStringLiteral("/InkLight.colors"))));

    // Pages find icons in all the standard folders. The tray menu's come from
    // Qt's own list, which some platform themes (an AppImage's) leave empty.
    QStringList icons = QIcon::themeSearchPaths();
    for (const QString &dir : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("icons"), QStandardPaths::LocateDirectory))
        if (!icons.contains(dir))
            icons << dir;
    QIcon::setThemeSearchPaths(icons);

    // The app's icon names are Breeze's. Other desktops' themes lack many
    // of them, so use Breeze there; on Plasma keep the user's own theme.
    const bool plasma = qEnvironmentVariable("XDG_CURRENT_DESKTOP").contains(QLatin1String("KDE"));
    if (!plasma || QIcon::themeName().startsWith(QLatin1String("breeze")))
        QIcon::setThemeName(dark ? QStringLiteral("breeze-dark") : QStringLiteral("breeze"));
    QIcon::setFallbackThemeName(dark ? QStringLiteral("breeze-dark") : QStringLiteral("breeze"));

    // Controls drawn by the QStyle use the application palette.
    QPalette p;
    const auto set = [&p, dark](QPalette::ColorRole role, const char *d, const char *l) {
        p.setColor(QPalette::All, role, QColor(QLatin1String(dark ? d : l)));
    };
    set(QPalette::Window, "#17181c", "#f0f0f5");
    set(QPalette::WindowText, "#e8e8ec", "#24262d");
    set(QPalette::Base, "#1d1f24", "#ffffff");
    set(QPalette::AlternateBase, "#1b1d22", "#f4f4f8");
    set(QPalette::Text, "#e8e8ec", "#24262d");
    set(QPalette::Button, "#24262d", "#fbfbfd");
    set(QPalette::ButtonText, "#e8e8ec", "#24262d");
    set(QPalette::Highlight, "#5b4fc4", "#6a58e0");
    set(QPalette::HighlightedText, "#ffffff", "#ffffff");
    set(QPalette::ToolTipBase, "#24262d", "#ffffff");
    set(QPalette::ToolTipText, "#e8e8ec", "#24262d");
    set(QPalette::PlaceholderText, "#8b8e99", "#686b77");
    set(QPalette::Link, "#b7adff", "#5544cc");
    set(QPalette::LinkVisited, "#c9c3ff", "#4b3cbc");
    set(QPalette::BrightText, "#ffffff", "#000000");
    set(QPalette::Light, "#33363e", "#ffffff");
    set(QPalette::Midlight, "#2c2e36", "#f4f4f8");
    set(QPalette::Mid, "#202228", "#c9cad6");
    set(QPalette::Dark, "#121316", "#9a9ca8");
    set(QPalette::Shadow, "#000000", "#5a5c66");
    for (auto role : {QPalette::Text, QPalette::WindowText, QPalette::ButtonText})
        p.setColor(QPalette::Disabled, role, QColor(QLatin1String(dark ? "#6e717c" : "#a0a2ad")));
    QGuiApplication::setPalette(p);
}

inline qreal cleanScale(qreal s)
{
    return s >= 0.8 && s <= 1.6 ? s : 1.0;
}
inline qreal savedScale()
{
    return cleanScale(QSettings().value(QStringLiteral("textScale"), 1.0).toDouble());
}
inline void applyFontSize(qreal scale)
{
    QFont f = QGuiApplication::font();
    f.setPointSizeF(10.0 * scale);
    // QApplication's also drops the desktop's separate fonts for tool
    // buttons and menus, which could be any width.
    QApplication::setFont(f);
}
} // namespace ink

/// The QML side of it: `Ink.control`.
class AppTheme : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    Q_PROPERTY(QString mode READ mode NOTIFY changed)
    Q_PROPERTY(bool dark READ dark NOTIFY changed)
    Q_PROPERTY(bool clock24 READ clock24 NOTIFY clockChanged)
    Q_PROPERTY(qreal textScale READ textScale NOTIFY textScaleChanged)
    Q_PROPERTY(QVariantMap widths READ widths NOTIFY widthsChanged)

public:
    explicit AppTheme(QObject *parent = nullptr)
        : QObject(parent)
        , m_mode(ink::savedMode())
        , m_dark(qApp->property("inkDark").toBool())
    {
        QDBusConnection::sessionBus().connect(QString(), QStringLiteral("/org/freedesktop/portal/desktop"), QStringLiteral("org.freedesktop.portal.Settings"),
                                              QStringLiteral("SettingChanged"), this, SLOT(onSetting(QString, QString, QDBusVariant)));
    }
    QString mode() const { return m_mode; }
    bool dark() const { return m_dark; }
    bool clock24() const { return m_clock24; }
    qreal textScale() const { return m_textScale; }
    /// Of the panes, as dragged: sidebar, list, calendar. 0 = the normal width.
    QVariantMap widths() const { return m_widths; }

    /// 17:00 instead of 5:00 PM.
    Q_INVOKABLE void setClock24(bool on, bool save = true)
    {
        m_clock24 = on;
        if (save)
            QSettings().setValue(QStringLiteral("clock24"), on);
        Q_EMIT clockChanged();
    }
    /// Of all text in the app; 1 = normal.
    Q_INVOKABLE void setTextScale(qreal scale, bool save = true)
    {
        m_textScale = ink::cleanScale(scale);
        if (save)
            QSettings().setValue(QStringLiteral("textScale"), m_textScale);
        ink::applyFontSize(m_textScale);
        Q_EMIT textScaleChanged();
    }

    Q_INVOKABLE void setWidth(const QString &pane, int width, bool save = true)
    {
        m_widths[pane] = width;
        if (save)
            QSettings().setValue(QStringLiteral("widths/") + pane, width);
        Q_EMIT widthsChanged();
    }

    /// "system", "dark" or "light"; `save` keeps it for the next start.
    Q_INVOKABLE void setMode(const QString &mode, bool save = true)
    {
        m_mode = mode;
        if (save)
            QSettings().setValue(QStringLiteral("theme"), mode);
        update();
    }

Q_SIGNALS:
    void changed();
    void clockChanged();
    void textScaleChanged();
    void widthsChanged();

private Q_SLOTS:
    void onSetting(const QString &group, const QString &key, const QDBusVariant &)
    {
        if (group == QLatin1String("org.freedesktop.appearance") && key == QLatin1String("color-scheme") && m_mode == QLatin1String("system"))
            update();
    }

private:
    void update()
    {
        const bool dark = ink::wantsDark(m_mode);
        if (dark != m_dark) {
            m_dark = dark;
            ink::applyColors(dark);
        }
        Q_EMIT changed();
    }
    QString m_mode;
    bool m_dark;
    bool m_clock24 = QSettings().value(QStringLiteral("clock24"), false).toBool();
    qreal m_textScale = ink::savedScale();
    static QVariantMap savedWidths()
    {
        QVariantMap all;
        for (const auto &pane : {QStringLiteral("sidebar"), QStringLiteral("list"), QStringLiteral("calendar")})
            all[pane] = qBound(0, QSettings().value(QStringLiteral("widths/") + pane, 0).toInt(), 4000);
        return all;
    }
    QVariantMap m_widths = savedWidths();
};

/// At startup, before any window: colors, app identity, icon and font.
inline void pim_apply_ink(const QString &schemeDir)
{
    ink::schemeDir() = schemeDir;
    // GNOME says "no preference" for its light look. Elsewhere it's anyone's
    // guess, and the app was made dark first.
    const auto scheme = QGuiApplication::styleHints()->colorScheme();
    const bool gnome = qEnvironmentVariable("XDG_CURRENT_DESKTOP").contains(QLatin1String("GNOME"));
    ink::qtSaysDark() = scheme == Qt::ColorScheme::Unknown ? !gnome : scheme == Qt::ColorScheme::Dark;
    const bool dark = ink::wantsDark(ink::savedMode());
    qApp->setProperty("inkDark", dark);
    ink::applyColors(dark);

    QGuiApplication::setWindowIcon(QIcon(QStringLiteral(":/qt/qml/org/pim/desktop/icons/tenebrary.svg")));

    // Inter, bundled (SIL Open Font License; fonts/Inter-OFL.txt).
    const int id = QFontDatabase::addApplicationFont(QStringLiteral(":/qt/qml/org/pim/desktop/fonts/InterVariable.ttf"));
    const QStringList families = QFontDatabase::applicationFontFamilies(id);
    if (!families.isEmpty()) {
        QFont f(families.first());
        f.setPointSizeF(10.0 * ink::savedScale());
        f.setHintingPreference(QFont::PreferNoHinting);
        QApplication::setFont(f); // for tool buttons and menus too
    }
}
