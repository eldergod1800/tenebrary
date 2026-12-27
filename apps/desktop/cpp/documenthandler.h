// SPDX-License-Identifier: GPL-3.0-or-later
//
// Formatting commands for a QML TextArea's QTextDocument. QML alone cannot
// change lists, headings, tables or block formats, so the editor toolbar
// calls into this object. Everything it produces is plain HTML that
// pim-core's html.rs reads back into the shared document model.

#pragma once

#include <QColor>
#include <QObject>
#include <QQuickTextDocument>
#include <QString>
#include <QTextCharFormat>
#include <QTextCursor>
#include <QUrl>
#include <QtQml/qqmlregistration.h>
#include <functional>

class DocumentHandler : public QObject
{
    Q_OBJECT
    QML_ELEMENT

    Q_PROPERTY(QQuickTextDocument *document READ document WRITE setDocument NOTIFY documentChanged)
    Q_PROPERTY(int cursorPosition READ cursorPosition WRITE setCursorPosition NOTIFY cursorPositionChanged)
    Q_PROPERTY(int selectionStart READ selectionStart WRITE setSelectionStart NOTIFY selectionStartChanged)
    Q_PROPERTY(int selectionEnd READ selectionEnd WRITE setSelectionEnd NOTIFY selectionEndChanged)

    Q_PROPERTY(bool bold READ bold NOTIFY formatChanged)
    Q_PROPERTY(bool italic READ italic NOTIFY formatChanged)
    Q_PROPERTY(bool underline READ underline NOTIFY formatChanged)
    Q_PROPERTY(bool strike READ strike NOTIFY formatChanged)
    Q_PROPERTY(bool code READ code NOTIFY formatChanged)
    Q_PROPERTY(int headingLevel READ headingLevel NOTIFY formatChanged)
    Q_PROPERTY(QString listStyle READ listStyle NOTIFY formatChanged)
    Q_PROPERTY(bool quote READ quote NOTIFY formatChanged)
    Q_PROPERTY(bool codeBlock READ codeBlock NOTIFY formatChanged)
    Q_PROPERTY(bool inTable READ inTable NOTIFY formatChanged)
    Q_PROPERTY(QString fontFamily READ fontFamily NOTIFY formatChanged)
    Q_PROPERTY(qreal fontSize READ fontSize NOTIFY formatChanged)
    Q_PROPERTY(QColor textColor READ textColor NOTIFY formatChanged)
    Q_PROPERTY(QString link READ link NOTIFY formatChanged)
    /// Color for links, applied when HTML is loaded (TextEdit ignores the palette for links).
    Q_PROPERTY(QColor linkColor MEMBER m_linkColor)

public:
    explicit DocumentHandler(QObject *parent = nullptr);

    QQuickTextDocument *document() const { return m_document; }
    void setDocument(QQuickTextDocument *document);
    int cursorPosition() const { return m_cursorPosition; }
    void setCursorPosition(int p);
    int selectionStart() const { return m_selectionStart; }
    void setSelectionStart(int p);
    int selectionEnd() const { return m_selectionEnd; }
    void setSelectionEnd(int p);

    bool bold() const;
    bool italic() const;
    bool underline() const;
    bool strike() const;
    bool code() const;
    int headingLevel() const;
    QString listStyle() const;
    bool quote() const;
    bool codeBlock() const;
    bool inTable() const;
    QString fontFamily() const;
    qreal fontSize() const;
    QColor textColor() const;
    QString link() const;

    // ── inline ──
    Q_INVOKABLE void toggleBold();
    Q_INVOKABLE void toggleItalic();
    Q_INVOKABLE void toggleUnderline();
    Q_INVOKABLE void toggleStrike();
    Q_INVOKABLE void toggleCode();
    Q_INVOKABLE void setTextColor(const QColor &color);   // invalid color = remove
    Q_INVOKABLE void setHighlight(const QColor &color);   // invalid color = remove
    Q_INVOKABLE void setFontFamily(const QString &family); // empty = default
    Q_INVOKABLE void setFontSize(qreal points);           // <= 0 = default
    Q_INVOKABLE void clearFormatting();
    Q_INVOKABLE void setLink(const QString &href, const QString &textIfNoSelection);
    Q_INVOKABLE void removeLink();

    // ── blocks ──
    Q_INVOKABLE void setHeading(int level); // 0 = normal text
    Q_INVOKABLE void toggleList(const QString &style); // "bullet" | "numbered" | "check"
    Q_INVOKABLE void indent(int delta);
    Q_INVOKABLE void toggleQuote();
    Q_INVOKABLE void toggleCodeBlock();
    Q_INVOKABLE void insertHorizontalRule();
    Q_INVOKABLE void insertImage(const QUrl &url, int width);
    /// Puts an attached file on a line of its own.
    Q_INVOKABLE void insertFile(const QString &blob, const QString &name);
    /// Call after typing or pasting `count` characters: text added behind a
    /// file's name is not part of the name.
    Q_INVOKABLE void endFileLink(int count);
    Q_INVOKABLE void insertTable(int rows, int columns);
    Q_INVOKABLE void tableInsertRow(bool below);
    Q_INVOKABLE void tableInsertColumn(bool right);
    Q_INVOKABLE void tableRemoveRow();
    Q_INVOKABLE void tableRemoveColumn();

    // ── checklists, links, shortcuts ──
    /// Toggles the checkbox of the check-list item at `position`. Returns false if none.
    Q_INVOKABLE bool toggleCheckAt(int position);
    Q_INVOKABLE bool isCheckItem(int position) const;
    Q_INVOKABLE int blockStart(int position) const;
    Q_INVOKABLE QString linkAt(int position) const;
    /// The whole text of the link at `position` (or ending there).
    Q_INVOKABLE QString linkText(int position) const;
    /// Markdown-style shortcuts at the start of a line, applied after a space:
    /// "# " … "###### ", "- " / "* ", "1. ", "[ ] " / "[] ", "[x] ", "> ", "```".
    /// Returns true if it changed the document.
    Q_INVOKABLE bool autoFormat();
    /// Removes `count` characters before the cursor (e.g. a typed "[[").
    Q_INVOKABLE void deleteBefore(int count);
    /// Inserts a link to another item at the cursor.
    Q_INVOKABLE void insertItemLink(const QString &href, const QString &title);

    Q_INVOKABLE QString html() const;
    Q_INVOKABLE void setHtml(const QString &html);
    Q_INVOKABLE QString plainText() const;

Q_SIGNALS:
    void documentChanged();
    void cursorPositionChanged();
    void selectionStartChanged();
    void selectionEndChanged();
    void formatChanged();

private:
    QTextDocument *textDocument() const;
    QTextCursor textCursor() const;
    QTextCharFormat charFormat() const;
    void mergeFormat(const QTextCharFormat &format);
    /// Runs `fn` on the char format of every fragment in the selection (or the
    /// word under the cursor), so properties can also be removed, not only merged.
    void editFormats(const std::function<void(QTextCharFormat &)> &fn);
    void applyHeadingCharFormat(QTextCursor &cursor, int level);
    void notify() { Q_EMIT formatChanged(); }

    QQuickTextDocument *m_document = nullptr;
    int m_cursorPosition = -1;
    int m_selectionStart = 0;
    int m_selectionEnd = 0;
    QColor m_linkColor;
};
