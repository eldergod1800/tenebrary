// SPDX-License-Identifier: GPL-3.0-or-later
#include "documenthandler.h"

#include <QRegularExpression>
#include <QTextBlock>
#include <QTextDocument>
#include <QTextDocumentFragment>
#include <QTextImageFormat>
#include <QTextList>
#include <QTextTable>
#include <algorithm>
#include <vector>

namespace {
constexpr qreal kQuoteMargin = 40.0;
const QString kMono = QStringLiteral("monospace");

bool isMono(const QTextCharFormat &f)
{
    if (f.fontFixedPitch())
        return true;
    const auto fams = f.fontFamilies().toStringList();
    return !fams.isEmpty() && fams.first().compare(kMono, Qt::CaseInsensitive) == 0;
}

void setMono(QTextCharFormat &f, bool on)
{
    if (on) {
        f.setFontFamilies(QStringList{kMono});
        f.setFontFixedPitch(true);
    } else {
        f.clearProperty(QTextFormat::FontFamilies);
        f.clearProperty(QTextFormat::FontFixedPitch);
    }
}
} // namespace

DocumentHandler::DocumentHandler(QObject *parent)
    : QObject(parent)
{
}

void DocumentHandler::setDocument(QQuickTextDocument *document)
{
    if (document == m_document)
        return;
    m_document = document;
    Q_EMIT documentChanged();
}

void DocumentHandler::setCursorPosition(int p)
{
    if (p == m_cursorPosition)
        return;
    m_cursorPosition = p;
    Q_EMIT cursorPositionChanged();
    notify();
}

void DocumentHandler::setSelectionStart(int p)
{
    if (p == m_selectionStart)
        return;
    m_selectionStart = p;
    Q_EMIT selectionStartChanged();
}

void DocumentHandler::setSelectionEnd(int p)
{
    if (p == m_selectionEnd)
        return;
    m_selectionEnd = p;
    Q_EMIT selectionEndChanged();
}

QTextDocument *DocumentHandler::textDocument() const
{
    return m_document ? m_document->textDocument() : nullptr;
}

QTextCursor DocumentHandler::textCursor() const
{
    QTextDocument *doc = textDocument();
    if (!doc)
        return {};
    const int last = std::max(0, doc->characterCount() - 1);
    QTextCursor c(doc);
    if (m_selectionStart != m_selectionEnd) {
        c.setPosition(std::clamp(m_selectionStart, 0, last));
        c.setPosition(std::clamp(m_selectionEnd, 0, last), QTextCursor::KeepAnchor);
    } else {
        c.setPosition(std::clamp(m_cursorPosition, 0, last));
    }
    return c;
}

QTextCharFormat DocumentHandler::charFormat() const
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return {};
    if (!c.hasSelection() && c.positionInBlock() == 0 && !c.atBlockEnd()) {
        // at the start of a line, show the format of the first character
        c.movePosition(QTextCursor::NextCharacter, QTextCursor::KeepAnchor);
    }
    return c.charFormat();
}

// ── state ──

bool DocumentHandler::bold() const { return charFormat().fontWeight() >= QFont::DemiBold && headingLevel() == 0; }
bool DocumentHandler::italic() const { return charFormat().fontItalic(); }
bool DocumentHandler::underline() const { return charFormat().fontUnderline() && !charFormat().isAnchor(); }
bool DocumentHandler::strike() const { return charFormat().fontStrikeOut(); }
bool DocumentHandler::code() const { return isMono(charFormat()) && !codeBlock(); }
int DocumentHandler::headingLevel() const
{
    QTextCursor c = textCursor();
    return c.isNull() ? 0 : c.blockFormat().headingLevel();
}
QString DocumentHandler::listStyle() const
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return {};
    if (c.blockFormat().marker() != QTextBlockFormat::MarkerType::NoMarker)
        return QStringLiteral("check");
    if (QTextList *list = c.currentList()) {
        const auto s = list->format().style();
        const bool numbered = s == QTextListFormat::ListDecimal || s == QTextListFormat::ListLowerAlpha
            || s == QTextListFormat::ListUpperAlpha || s == QTextListFormat::ListLowerRoman
            || s == QTextListFormat::ListUpperRoman;
        return numbered ? QStringLiteral("numbered") : QStringLiteral("bullet");
    }
    return {};
}
bool DocumentHandler::quote() const
{
    QTextCursor c = textCursor();
    return !c.isNull() && c.blockFormat().leftMargin() >= 30 && c.blockFormat().rightMargin() >= 30;
}
bool DocumentHandler::codeBlock() const
{
    QTextCursor c = textCursor();
    return !c.isNull() && c.blockFormat().nonBreakableLines();
}
bool DocumentHandler::inTable() const
{
    QTextCursor c = textCursor();
    return !c.isNull() && c.currentTable() != nullptr;
}
QString DocumentHandler::fontFamily() const
{
    const auto f = charFormat();
    if (isMono(f))
        return {};
    const auto fams = f.fontFamilies().toStringList();
    return fams.isEmpty() ? QString() : fams.first();
}
qreal DocumentHandler::fontSize() const { return charFormat().fontPointSize(); }
QColor DocumentHandler::textColor() const
{
    const auto f = charFormat();
    return f.hasProperty(QTextFormat::ForegroundBrush) && !f.isAnchor() ? f.foreground().color() : QColor();
}
QString DocumentHandler::link() const { return charFormat().anchorHref(); }

// ── inline formatting ──

void DocumentHandler::mergeFormat(const QTextCharFormat &format)
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return;
    if (!c.hasSelection())
        c.select(QTextCursor::WordUnderCursor);
    c.mergeCharFormat(format);
    notify();
}

void DocumentHandler::editFormats(const std::function<void(QTextCharFormat &)> &fn)
{
    QTextDocument *doc = textDocument();
    QTextCursor c = textCursor();
    if (!doc || c.isNull())
        return;
    if (!c.hasSelection())
        c.select(QTextCursor::WordUnderCursor);
    if (!c.hasSelection())
        return;
    const int start = c.selectionStart();
    const int end = c.selectionEnd();

    struct Range {
        int from, to;
        QTextCharFormat fmt;
    };
    std::vector<Range> ranges;
    for (QTextBlock b = doc->findBlock(start); b.isValid() && b.position() < end; b = b.next()) {
        for (auto it = b.begin(); !it.atEnd(); ++it) {
            const QTextFragment fr = it.fragment();
            const int fs = std::max(fr.position(), start);
            const int fe = std::min(fr.position() + fr.length(), end);
            if (fs >= fe)
                continue;
            QTextCharFormat f = fr.charFormat();
            fn(f);
            ranges.push_back({fs, fe, f});
        }
    }
    QTextCursor w(doc);
    w.beginEditBlock();
    for (const auto &r : ranges) {
        w.setPosition(r.from);
        w.setPosition(r.to, QTextCursor::KeepAnchor);
        w.setCharFormat(r.fmt);
    }
    w.endEditBlock();
    notify();
}

void DocumentHandler::toggleBold()
{
    const bool on = !bold();
    editFormats([on](QTextCharFormat &f) { f.setFontWeight(on ? QFont::Bold : QFont::Normal); });
}
void DocumentHandler::toggleItalic()
{
    QTextCharFormat f;
    f.setFontItalic(!italic());
    mergeFormat(f);
}
void DocumentHandler::toggleUnderline()
{
    QTextCharFormat f;
    f.setFontUnderline(!underline());
    mergeFormat(f);
}
void DocumentHandler::toggleStrike()
{
    QTextCharFormat f;
    f.setFontStrikeOut(!strike());
    mergeFormat(f);
}
void DocumentHandler::toggleCode()
{
    const bool on = !code();
    editFormats([on](QTextCharFormat &f) { setMono(f, on); });
}
void DocumentHandler::setTextColor(const QColor &color)
{
    editFormats([color](QTextCharFormat &f) {
        if (color.isValid())
            f.setForeground(color);
        else
            f.clearForeground();
    });
}
void DocumentHandler::setHighlight(const QColor &color)
{
    editFormats([color](QTextCharFormat &f) {
        if (color.isValid())
            f.setBackground(color);
        else
            f.clearBackground();
    });
}
void DocumentHandler::setFontFamily(const QString &family)
{
    editFormats([family](QTextCharFormat &f) {
        if (family.isEmpty())
            f.clearProperty(QTextFormat::FontFamilies);
        else
            f.setFontFamilies(QStringList{family});
        f.clearProperty(QTextFormat::FontFixedPitch);
    });
}
void DocumentHandler::setFontSize(qreal points)
{
    editFormats([points](QTextCharFormat &f) {
        if (points > 0)
            f.setFontPointSize(points);
        else
            f.clearProperty(QTextFormat::FontPointSize);
    });
}
void DocumentHandler::clearFormatting()
{
    editFormats([](QTextCharFormat &f) {
        if (f.isImageFormat())
            return;
        const bool anchor = f.isAnchor();
        const QString href = f.anchorHref();
        f = QTextCharFormat();
        if (anchor) {
            f.setAnchor(true);
            f.setAnchorHref(href);
        }
    });
}

static QTextCharFormat linkFormat(const QString &href)
{
    QTextCharFormat f;
    f.setAnchor(true);
    f.setAnchorHref(href);
    f.setFontUnderline(true);
    f.setForeground(QColor(QStringLiteral("#2980b9")));
    return f;
}

static QTextCharFormat linkFormat(const QString &href, const QColor &color)
{
    QTextCharFormat f = linkFormat(href);
    if (color.isValid())
        f.setForeground(color);
    return f;
}

void DocumentHandler::setLink(const QString &href, const QString &textIfNoSelection)
{
    QTextCursor c = textCursor();
    if (c.isNull() || href.isEmpty())
        return;
    if (c.hasSelection()) {
        c.mergeCharFormat(linkFormat(href, m_linkColor));
    } else {
        c.insertText(textIfNoSelection.isEmpty() ? href : textIfNoSelection, linkFormat(href, m_linkColor));
        c.insertText(QStringLiteral(" "), QTextCharFormat());
    }
    notify();
}

void DocumentHandler::removeLink()
{
    editFormats([](QTextCharFormat &f) {
        if (!f.isAnchor())
            return;
        f.setAnchor(false);
        f.clearProperty(QTextFormat::AnchorHref);
        f.clearProperty(QTextFormat::TextUnderlineStyle);
        f.clearProperty(QTextFormat::FontUnderline);
        f.clearForeground();
    });
}

void DocumentHandler::insertItemLink(const QString &href, const QString &title)
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return;
    c.beginEditBlock();
    c.insertText(title.isEmpty() ? QStringLiteral("(untitled)") : title, linkFormat(href, m_linkColor));
    c.insertText(QStringLiteral(" "), QTextCharFormat());
    c.endEditBlock();
    notify();
}

// ── blocks ──

void DocumentHandler::applyHeadingCharFormat(QTextCursor &cursor, int level)
{
    QTextCursor c = cursor;
    c.select(QTextCursor::BlockUnderCursor);
    // BlockUnderCursor includes the previous paragraph separator; skip it.
    if (c.selectionStart() < cursor.block().position())
        c.setPosition(cursor.block().position(), QTextCursor::MoveAnchor),
            c.setPosition(cursor.block().position() + cursor.block().length() - 1, QTextCursor::KeepAnchor);
    QTextCharFormat f;
    if (level > 0) {
        f.setFontWeight(QFont::Bold);
        f.setProperty(QTextFormat::FontSizeAdjustment, std::max(-2, 4 - level));
    } else {
        f.setFontWeight(QFont::Normal);
        f.setProperty(QTextFormat::FontSizeAdjustment, 0);
    }
    c.mergeCharFormat(f);
}

void DocumentHandler::setHeading(int level)
{
    QTextDocument *doc = textDocument();
    QTextCursor c = textCursor();
    if (!doc || c.isNull())
        return;
    level = std::clamp(level, 0, 6);
    c.beginEditBlock();
    const int start = c.selectionStart(), end = c.selectionEnd();
    for (QTextBlock b = doc->findBlock(start); b.isValid() && b.position() <= end; b = b.next()) {
        QTextCursor bc(b);
        QTextBlockFormat bf = b.blockFormat();
        bf.setHeadingLevel(level);
        bc.setBlockFormat(bf);
        applyHeadingCharFormat(bc, level);
        if (b.position() + b.length() > end)
            break;
    }
    c.endEditBlock();
    notify();
}

void DocumentHandler::toggleList(const QString &style)
{
    QTextDocument *doc = textDocument();
    QTextCursor c = textCursor();
    if (!doc || c.isNull())
        return;
    const bool removing = listStyle() == style;
    c.beginEditBlock();
    if (removing) {
        const int start = c.selectionStart(), end = c.selectionEnd();
        for (QTextBlock b = doc->findBlock(start); b.isValid() && b.position() <= end; b = b.next()) {
            if (QTextList *l = b.textList())
                l->remove(b);
            QTextCursor bc(b);
            QTextBlockFormat bf = b.blockFormat();
            bf.setMarker(QTextBlockFormat::MarkerType::NoMarker);
            bf.setIndent(0);
            bc.setBlockFormat(bf);
            if (b.position() + b.length() > end)
                break;
        }
    } else {
        QTextListFormat lf;
        lf.setIndent(c.currentList() ? c.currentList()->format().indent() : 1);
        lf.setStyle(style == QLatin1String("numbered") ? QTextListFormat::ListDecimal : QTextListFormat::ListDisc);
        if (c.currentList())
            c.currentList()->setFormat(lf);
        else
            c.createList(lf);
        const int start = c.selectionStart(), end = c.selectionEnd();
        for (QTextBlock b = doc->findBlock(start); b.isValid() && b.position() <= end; b = b.next()) {
            QTextCursor bc(b);
            QTextBlockFormat bf = b.blockFormat();
            bf.setMarker(style == QLatin1String("check") ? QTextBlockFormat::MarkerType::Unchecked
                                                         : QTextBlockFormat::MarkerType::NoMarker);
            bc.setBlockFormat(bf);
            if (b.position() + b.length() > end)
                break;
        }
    }
    c.endEditBlock();
    notify();
}

void DocumentHandler::indent(int delta)
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return;
    QTextList *list = c.currentList();
    if (!list)
        return;
    QTextListFormat lf = list->format();
    lf.setIndent(std::clamp(lf.indent() + delta, 1, 8));
    if (lf.indent() == list->format().indent())
        return;
    c.beginEditBlock();
    c.createList(lf);
    c.endEditBlock();
    notify();
}

void DocumentHandler::toggleQuote()
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return;
    const bool on = !quote();
    QTextBlockFormat bf;
    bf.setLeftMargin(on ? kQuoteMargin : 0);
    bf.setRightMargin(on ? kQuoteMargin : 0);
    c.mergeBlockFormat(bf);
    notify();
}

void DocumentHandler::toggleCodeBlock()
{
    QTextDocument *doc = textDocument();
    QTextCursor c = textCursor();
    if (!doc || c.isNull())
        return;
    const bool on = !codeBlock();
    c.beginEditBlock();
    QTextBlockFormat bf;
    bf.setNonBreakableLines(on);
    c.mergeBlockFormat(bf);
    // monospace for the whole block(s)
    QTextCursor whole(doc);
    whole.setPosition(doc->findBlock(c.selectionStart()).position());
    const QTextBlock last = doc->findBlock(c.selectionEnd());
    whole.setPosition(last.position() + last.length() - 1, QTextCursor::KeepAnchor);
    c.endEditBlock();
    const int s = m_selectionStart, e = m_selectionEnd, p = m_cursorPosition;
    m_selectionStart = whole.selectionStart();
    m_selectionEnd = whole.selectionEnd();
    editFormats([on](QTextCharFormat &f) { setMono(f, on); });
    m_selectionStart = s;
    m_selectionEnd = e;
    m_cursorPosition = p;
    notify();
}

void DocumentHandler::insertHorizontalRule()
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return;
    c.beginEditBlock();
    c.movePosition(QTextCursor::EndOfBlock);
    QTextBlockFormat hr;
    hr.setProperty(QTextFormat::BlockTrailingHorizontalRulerWidth, QTextLength(QTextLength::PercentageLength, 100));
    c.insertBlock(hr, QTextCharFormat());
    c.insertBlock(QTextBlockFormat(), QTextCharFormat());
    c.endEditBlock();
    notify();
}

void DocumentHandler::insertImage(const QUrl &url, int width)
{
    QTextCursor c = textCursor();
    if (c.isNull() || url.isEmpty())
        return;
    c.beginEditBlock();
    c.setPosition(c.selectionEnd()); // added after selected text, not in its place
    if (!c.block().text().isEmpty()) {
        c.movePosition(QTextCursor::EndOfBlock);
        c.insertBlock(QTextBlockFormat(), QTextCharFormat());
    }
    QTextImageFormat img;
    img.setName(url.toString());
    if (width > 0)
        img.setWidth(width);
    c.insertImage(img);
    c.insertBlock(QTextBlockFormat(), QTextCharFormat());
    c.endEditBlock();
    notify();
}

// Same as FILE_SCHEME and FILE_MARK in pim-core.
static const QString fileScheme = QStringLiteral("pim-blob:");

void DocumentHandler::insertFile(const QString &blob, const QString &name)
{
    QTextCursor c = textCursor();
    if (c.isNull() || blob.isEmpty())
        return;
    c.beginEditBlock();
    c.setPosition(c.selectionEnd()); // added after selected text, not in its place
    if (!c.block().text().isEmpty()) {
        c.movePosition(QTextCursor::EndOfBlock);
        c.insertBlock(QTextBlockFormat(), QTextCharFormat());
    }
    c.insertText(QStringLiteral("📎 ") + name, linkFormat(fileScheme + blob, m_linkColor));
    c.insertBlock(QTextBlockFormat(), QTextCharFormat());
    c.endEditBlock();
    notify();
}

void DocumentHandler::endFileLink(int count)
{
    QTextDocument *doc = textDocument();
    const int end = m_cursorPosition, start = end - count;
    if (!doc || count <= 0 || start < 0)
        return;
    const QString href = linkAt(end - 1);
    // in the middle of the name: that's renaming it
    if (!href.startsWith(fileScheme) || (doc->characterAt(end) != QChar::ParagraphSeparator && linkAt(end) == href))
        return;
    // pasted or put back as a whole, not typed behind a name
    if (start == 0 || (doc->characterAt(start - 1) != QChar::ParagraphSeparator && linkAt(start - 1) != href))
        return;
    if (doc->characterAt(start - 1) == QChar::ParagraphSeparator && doc->findBlock(start).text().startsWith(QStringLiteral("📎")))
        return;
    QTextCursor c(doc);
    c.setPosition(start);
    c.setPosition(end, QTextCursor::KeepAnchor);
    c.joinPreviousEditBlock();
    c.setCharFormat(QTextCharFormat());
    c.endEditBlock();
}

void DocumentHandler::insertTable(int rows, int columns)
{
    QTextCursor c = textCursor();
    if (c.isNull())
        return;
    QTextTableFormat tf;
    tf.setBorder(1);
    tf.setBorderStyle(QTextFrameFormat::BorderStyle_Solid);
    tf.setCellPadding(4);
    tf.setCellSpacing(0);
    tf.setBorderCollapse(true);
    c.beginEditBlock();
    c.setPosition(c.selectionEnd()); // added after selected text, not in its place
    if (!c.block().text().isEmpty()) {
        c.movePosition(QTextCursor::EndOfBlock);
        c.insertBlock(QTextBlockFormat(), QTextCharFormat());
    }
    c.insertTable(std::max(1, rows), std::max(1, columns), tf);
    c.endEditBlock();
    notify();
}

void DocumentHandler::tableInsertRow(bool below)
{
    QTextCursor c = textCursor();
    if (QTextTable *t = c.isNull() ? nullptr : c.currentTable())
        t->insertRows(t->cellAt(c).row() + (below ? 1 : 0), 1);
}
void DocumentHandler::tableInsertColumn(bool right)
{
    QTextCursor c = textCursor();
    if (QTextTable *t = c.isNull() ? nullptr : c.currentTable())
        t->insertColumns(t->cellAt(c).column() + (right ? 1 : 0), 1);
}
void DocumentHandler::tableRemoveRow()
{
    QTextCursor c = textCursor();
    if (QTextTable *t = c.isNull() ? nullptr : c.currentTable()) {
        if (t->rows() > 1)
            t->removeRows(t->cellAt(c).row(), 1);
    }
}
void DocumentHandler::tableRemoveColumn()
{
    QTextCursor c = textCursor();
    if (QTextTable *t = c.isNull() ? nullptr : c.currentTable()) {
        if (t->columns() > 1)
            t->removeColumns(t->cellAt(c).column(), 1);
    }
}

// ── checklists, links, shortcuts ──

bool DocumentHandler::isCheckItem(int position) const
{
    QTextDocument *doc = textDocument();
    if (!doc)
        return false;
    return doc->findBlock(position).blockFormat().marker() != QTextBlockFormat::MarkerType::NoMarker;
}

bool DocumentHandler::toggleCheckAt(int position)
{
    QTextDocument *doc = textDocument();
    if (!doc)
        return false;
    QTextBlock b = doc->findBlock(position);
    QTextBlockFormat bf = b.blockFormat();
    if (bf.marker() == QTextBlockFormat::MarkerType::NoMarker)
        return false;
    bf.setMarker(bf.marker() == QTextBlockFormat::MarkerType::Checked ? QTextBlockFormat::MarkerType::Unchecked
                                                                      : QTextBlockFormat::MarkerType::Checked);
    QTextCursor(b).setBlockFormat(bf);
    notify();
    return true;
}

int DocumentHandler::blockStart(int position) const
{
    QTextDocument *doc = textDocument();
    return doc ? doc->findBlock(position).position() : 0;
}

QString DocumentHandler::linkAt(int position) const
{
    QTextDocument *doc = textDocument();
    if (!doc || position < 0 || position >= doc->characterCount() - 1)
        return {};
    QTextCursor c(doc);
    c.setPosition(position);
    c.movePosition(QTextCursor::NextCharacter, QTextCursor::KeepAnchor);
    return c.charFormat().anchorHref();
}

QString DocumentHandler::linkText(int position) const
{
    QTextDocument *doc = textDocument();
    if (!doc)
        return {};
    int at = position;
    QString href = linkAt(at);
    if (href.isEmpty() && at > 0)
        href = linkAt(--at);
    if (href.isEmpty())
        return {};
    const QTextBlock b = doc->findBlock(at);
    int from = at, to = at + 1;
    while (from > b.position() && linkAt(from - 1) == href)
        --from;
    while (to < b.position() + b.length() - 1 && linkAt(to) == href)
        ++to;
    return b.text().mid(from - b.position(), to - from);
}

void DocumentHandler::deleteBefore(int count)
{
    QTextCursor c = textCursor();
    if (c.isNull() || count <= 0)
        return;
    c.clearSelection();
    c.movePosition(QTextCursor::PreviousCharacter, QTextCursor::KeepAnchor, count);
    c.removeSelectedText();
}

bool DocumentHandler::autoFormat()
{
    QTextCursor c = textCursor();
    if (c.isNull() || c.hasSelection() || codeBlock() || c.currentTable())
        return false;
    const QString before = c.block().text().left(c.positionInBlock());

    static const QRegularExpression heading(QStringLiteral("^(#{1,6}) $"));
    const auto strip = [&](int n) {
        QTextCursor d = c;
        d.movePosition(QTextCursor::StartOfBlock);
        d.movePosition(QTextCursor::NextCharacter, QTextCursor::KeepAnchor, n);
        d.removeSelectedText();
        m_cursorPosition = d.position();
        m_selectionStart = m_selectionEnd = m_cursorPosition;
    };

    if (const auto m = heading.match(before); m.hasMatch()) {
        strip(before.size());
        setHeading(int(m.captured(1).size()));
        return true;
    }
    if (before == QLatin1String("- ") || before == QLatin1String("* ")) {
        strip(2);
        if (listStyle() != QLatin1String("bullet"))
            toggleList(QStringLiteral("bullet"));
        return true;
    }
    if (before == QLatin1String("1. ") || before == QLatin1String("1) ")) {
        strip(3);
        if (listStyle() != QLatin1String("numbered"))
            toggleList(QStringLiteral("numbered"));
        return true;
    }
    if (before == QLatin1String("[] ") || before == QLatin1String("[ ] ") || before == QLatin1String("[x] ")) {
        const bool checked = before.startsWith(QLatin1String("[x"));
        strip(before.size());
        if (listStyle() != QLatin1String("check"))
            toggleList(QStringLiteral("check"));
        if (checked)
            toggleCheckAt(m_cursorPosition);
        return true;
    }
    if (before == QLatin1String("> ")) {
        strip(2);
        if (!quote())
            toggleQuote();
        return true;
    }
    if (before == QLatin1String("``` ") || before == QLatin1String("```")) {
        strip(before.size());
        if (!codeBlock())
            toggleCodeBlock();
        return true;
    }
    if (before == QLatin1String("--- ")) {
        strip(4);
        insertHorizontalRule();
        return true;
    }
    return false;
}

QString DocumentHandler::html() const
{
    QTextDocument *doc = textDocument();
    return doc ? doc->toHtml() : QString();
}

void DocumentHandler::setHtml(const QString &html)
{
    if (QTextDocument *doc = textDocument()) {
        if (m_linkColor.isValid())
            doc->setDefaultStyleSheet(QStringLiteral("a { color: %1; }").arg(m_linkColor.name()));
        doc->setHtml(html.trimmed()); // a line end after a last code block would become a space in it
        doc->setModified(false);
        notify();
    }
}

QString DocumentHandler::plainText() const
{
    QTextDocument *doc = textDocument();
    return doc ? doc->toPlainText() : QString();
}
