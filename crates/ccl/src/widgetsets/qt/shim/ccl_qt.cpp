// ccl_qt.cpp - the Qt 6 Widgets shim of CCL's Qt widgetset.  See ccl_qt.h (the
// contract).  No Q_OBJECT: signals are connected to lambdas, events are taken
// by overriding virtuals, so no moc run is needed.
#include "ccl_qt.h"

#include <QAbstractEventDispatcher>
#include <QAbstractItemView>
#include <QAccessibleWidget>
#include <QApplication>
#include <QBuffer>
#include <QClipboard>
#include <QColorDialog>
#include <QComboBox>
#include <QCheckBox>
#include <QCursor>
#include <QDesktopServices>
#include <QDragEnterEvent>
#include <QDropEvent>
#include <QFileDialog>
#include <QFontDatabase>
#include <QFontMetrics>
#include <QGuiApplication>
#include <QHash>
#include <QImage>
#include <QIcon>
#include <QLineEdit>
#include <QListWidget>
#include <QMainWindow>
#include <QMenu>
#include <QMenuBar>
#include <QMessageBox>
#include <QMimeData>
#include <QMouseEvent>
#include <QPainter>
#include <QPainterPath>
#include <QPaintEvent>
#include <QPixmap>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QRadioButton>
#include <QScreen>
#include <QScrollBar>
#include <QStyle>
#include <QStyleHints>
#include <QSystemTrayIcon>
#include <QTextDocument>
#include <QTextOption>
#include <QTimer>
#include <QStandardPaths>
#include <QUrl>
#include <QWheelEvent>
#include <QWindow>
#include <cstdlib>
#include <cstring>

namespace {

ccl_event_cb g_cb = nullptr;
ccl_paint_cb g_paint = nullptr;
void *g_user = nullptr;
QApplication *g_app = nullptr;
QObject *g_filter = nullptr;
QMenu *g_active_menu = nullptr;
uint64_t g_clip_seq = 1;
QHash<int, QCursor> g_custom_cursors;
QList<QFont *> g_fonts;
QHash<QString, QFont *> g_font_index;
int g_argc = 1;
char g_arg0[] = "ccl";
char *g_argv[] = {g_arg0, nullptr};

int emitEv(int kind, void *obj, void *window = nullptr, int a = 0, int b = 0, int c = 0, int d = 0, int64_t data = 0, const char *text = nullptr) {
    if (!g_cb) return 0;
    CclEvent e;
    std::memset(&e, 0, sizeof e);
    e.kind = kind; e.obj = obj; e.window = window; e.a = a; e.b = b; e.c = c; e.d = d; e.data = data; e.text = text;
    return g_cb(g_user, &e);
}

QByteArray u8(const char *s) { return QByteArray(s ? s : ""); }
QString qs(const char *s) { return QString::fromUtf8(s ? s : ""); }
char *dupStr(const QString &s) {
    QByteArray b = s.toUtf8();
    char *p = (char *)std::malloc(b.size() + 1);
    std::memcpy(p, b.constData(), b.size());
    p[b.size()] = 0;
    return p;
}
QColor rgbOf(uint32_t c) { return QColor((c >> 16) & 255, (c >> 8) & 255, c & 255); }
uint32_t rgbToU32(const QColor &c) { return ((uint32_t)c.red() << 16) | ((uint32_t)c.green() << 8) | (uint32_t)c.blue(); }

// 0xAARRGGBB, not premultiplied: Qt's Format_ARGB32 is that on every endianness.
QImage imageOf(const uint32_t *px, int w, int h) {
    return QImage((const uchar *)px, w, h, w * 4, QImage::Format_ARGB32);
}

QWidget *W(CclObj o) { return static_cast<QWidget *>(o); }
QPainter *P(CclObj o) { return static_cast<QPainter *>(o); }

// The client surface a widget lives in (null when it is in none).
QWidget *clientOf(QWidget *w) {
    for (; w; w = w->parentWidget())
        if (w->property("cclClient").toBool()) return w;
    return nullptr;
}

void connectDestroyed(QObject *o) {
    QObject::connect(o, &QObject::destroyed, [o]() { emitEv(CCL_EV_DESTROYED, o); });
}

// ---------------------------------------------------------------------------
// Surfaces: widgets CCL paints
// ---------------------------------------------------------------------------

class Surface : public QWidget {
public:
    bool isClient = false;
    explicit Surface(QWidget *parent) : QWidget(parent) {
        setAttribute(Qt::WA_OpaquePaintEvent);
        setAttribute(Qt::WA_InputMethodEnabled, false);
        setMouseTracking(true);
        setFocusPolicy(Qt::NoFocus);
    }
    void makeClient() {
        isClient = true;
        setProperty("cclClient", true);
        setAcceptDrops(true);
        setAttribute(Qt::WA_InputMethodEnabled, true);
    }
protected:
    void paintEvent(QPaintEvent *e) override {
        if (!g_paint) return;
        QPainter p(this);
        QRect r = e->rect();
        g_paint(g_user, this, &p, width(), height(), r.x(), r.y(), r.width(), r.height());
    }
    void mouseEvent(int kind, QMouseEvent *e) {
        if (!isClient) { e->ignore(); return; }
        QPoint pt = e->position().toPoint();
        emitEv(kind, this, window(), (int)e->button(), (int)e->modifiers(), pt.x(), pt.y(), (int64_t)(int)e->buttons());
        e->accept();
    }
    void mousePressEvent(QMouseEvent *e) override { mouseEvent(CCL_EV_MOUSE_DOWN, e); }
    void mouseReleaseEvent(QMouseEvent *e) override { mouseEvent(CCL_EV_MOUSE_UP, e); }
    void mouseMoveEvent(QMouseEvent *e) override { mouseEvent(CCL_EV_MOUSE_MOVE, e); }
    void mouseDoubleClickEvent(QMouseEvent *e) override { mouseEvent(CCL_EV_MOUSE_DBL, e); }
    void wheelEvent(QWheelEvent *e) override {
        if (!isClient) { e->ignore(); return; }
        QPoint pt = e->position().toPoint();
        emitEv(CCL_EV_WHEEL, this, window(), e->angleDelta().y(), (int)e->modifiers(), pt.x(), pt.y(), (int64_t)(int)e->buttons());
        e->accept();
    }
    void leaveEvent(QEvent *) override {
        if (!isClient) return;
        QPoint pt = mapFromGlobal(QCursor::pos());
        emitEv(CCL_EV_LEAVE, this, window(), 0, 0, pt.x(), pt.y());
    }
    void dragEnterEvent(QDragEnterEvent *e) override {
        if (isClient && e->mimeData()->hasUrls()) e->acceptProposedAction();
    }
    void dragMoveEvent(QDragMoveEvent *e) override {
        if (isClient && e->mimeData()->hasUrls()) e->acceptProposedAction();
    }
    void dropEvent(QDropEvent *e) override {
        if (!isClient || !e->mimeData()->hasUrls()) return;
        QStringList files;
        for (const QUrl &u : e->mimeData()->urls())
            if (u.isLocalFile()) files << u.toLocalFile();
        if (files.isEmpty()) return;
        QByteArray t = files.join('\n').toUtf8();
        QPoint pt = e->position().toPoint();
        emitEv(CCL_EV_DROP_FILES, this, window(), 0, 0, pt.x(), pt.y(), 0, t.constData());
        e->acceptProposedAction();
    }
    void inputMethodEvent(QInputMethodEvent *e) override {
        if (!isClient) { QWidget::inputMethodEvent(e); return; }
        if (!e->commitString().isEmpty()) {
            QByteArray t = e->commitString().toUtf8();
            emitEv(CCL_EV_TEXT_INPUT, this, window(), 0, 0, 0, 0, 0, t.constData());
        }
        e->accept();
    }
    QVariant inputMethodQuery(Qt::InputMethodQuery q) const override {
        if (q == Qt::ImEnabled) return isClient;
        return QWidget::inputMethodQuery(q);
    }
};

// The surface keeps painting and handling input. Empty child widgets give Qt
// durable identities and screen coordinates for its native accessibility bridge.
class AccessibleRow : public QWidget {
public:
    int key = -1;
    bool selected = false;
    explicit AccessibleRow(QWidget *parent) : QWidget(parent) {
        setAttribute(Qt::WA_TransparentForMouseEvents);
        setAttribute(Qt::WA_NoSystemBackground);
        setFocusPolicy(Qt::NoFocus);
    }
};

class ListSurface : public Surface {
public:
    using Surface::Surface;
    QList<AccessibleRow *> rows;
};

class RowInterface : public QAccessibleWidget {
public:
    explicit RowInterface(AccessibleRow *row) : QAccessibleWidget(row, QAccessible::ListItem) {}
    QAccessible::State state() const override {
        auto result = QAccessibleWidget::state();
        result.selectable = true;
        result.selected = static_cast<AccessibleRow *>(widget())->selected;
        return result;
    }
    QStringList actionNames() const override {
        return {QAccessibleActionInterface::pressAction()};
    }
    void doAction(const QString &name) override {
        auto *row = static_cast<AccessibleRow *>(widget());
        if (row->isEnabled() && name == QAccessibleActionInterface::pressAction())
            emitEv(CCL_EV_SELECT, row->parentWidget(), nullptr, row->key);
    }
};

QAccessibleInterface *listInterface(const QString &, QObject *object) {
    if (auto *row = dynamic_cast<AccessibleRow *>(object)) return new RowInterface(row);
    if (auto *list = dynamic_cast<ListSurface *>(object))
        return new QAccessibleWidget(list, QAccessible::List);
    return nullptr;
}

class Popup : public QWidget {
public:
    Popup() : QWidget(nullptr, Qt::ToolTip | Qt::FramelessWindowHint | Qt::WindowDoesNotAcceptFocus | Qt::WindowTransparentForInput) {
        setAttribute(Qt::WA_ShowWithoutActivating);
        setAttribute(Qt::WA_TranslucentBackground);
        setAttribute(Qt::WA_TransparentForMouseEvents);
    }
protected:
    void paintEvent(QPaintEvent *e) override {
        if (!g_paint) return;
        QPainter p(this);
        QRect r = e->rect();
        g_paint(g_user, this, &p, width(), height(), r.x(), r.y(), r.width(), r.height());
    }
};

class Window : public QMainWindow {
public:
    Surface *client;
    bool fixedSize = false;
    Window() {
        setProperty("cclWindow", true);
        client = new Surface(this);
        client->makeClient();
        setCentralWidget(client);
        setAttribute(Qt::WA_DeleteOnClose, false);
        setFocusPolicy(Qt::NoFocus);
    }
protected:
    void report() {
        emitEv(CCL_EV_MOVE, this, this, pos().x(), pos().y(), width(), height());
    }
    void moveEvent(QMoveEvent *e) override { QMainWindow::moveEvent(e); report(); }
    void resizeEvent(QResizeEvent *e) override { QMainWindow::resizeEvent(e); report(); }
    void closeEvent(QCloseEvent *e) override {
        emitEv(CCL_EV_CLOSE, this, this);
        e->ignore();
    }
    void changeEvent(QEvent *e) override {
        QMainWindow::changeEvent(e);
        if (e->type() == QEvent::WindowStateChange) {
            int st = 0;
            Qt::WindowStates s = windowState();
            if (s & Qt::WindowFullScreen) st = 3;
            else if (s & Qt::WindowMinimized) st = 1;
            else if (s & Qt::WindowMaximized) st = 2;
            emitEv(CCL_EV_STATE, this, this, st);
        } else if (e->type() == QEvent::ActivationChange && isActiveWindow()) {
            emitEv(CCL_EV_ACTIVATE, this, this);
        }
    }
};

// Native widgets are marked so the application filter treats their mouse.
void markNative(QWidget *w) {
    w->setProperty("cclNative", true);
}

class AppFilter : public QObject {
public:
    bool eventFilter(QObject *o, QEvent *e) override {
        switch (e->type()) {
        case QEvent::KeyPress:
        case QEvent::KeyRelease: {
            if (!o->isWidgetType()) return false;
            QWidget *w = static_cast<QWidget *>(o);
            if (w != QApplication::focusWidget()) return false;
            QWidget *top = w->window();
            if (!top || !top->property("cclWindow").toBool()) return false;
            QKeyEvent *k = static_cast<QKeyEvent *>(e);
            QByteArray t = k->text().toUtf8();
            CclEvent ev;
            std::memset(&ev, 0, sizeof ev);
            ev.kind = e->type() == QEvent::KeyPress ? CCL_EV_KEY_DOWN : CCL_EV_KEY_UP;
            ev.obj = w; ev.window = top; ev.a = k->key(); ev.b = (int)k->modifiers(); ev.c = k->isAutoRepeat();
            ev.text = t.constData();
            return g_cb && g_cb(g_user, &ev) != 0;
        }
        case QEvent::FocusIn:
            if (o->isWidgetType()) emitEv(CCL_EV_FOCUS_IN, o);
            return false;
        case QEvent::MouseButtonPress:
        case QEvent::MouseButtonRelease:
        case QEvent::MouseButtonDblClick:
        case QEvent::MouseMove: {
            if (!o->isWidgetType()) return false;
            QWidget *w = static_cast<QWidget *>(o);
            if (!w->property("cclNative").toBool()) return false;
            QWidget *owner = w;
            while (owner && !owner->property("cclOwner").isValid()) owner = owner->parentWidget();
            QWidget *client = clientOf(w);
            if (!client || !owner) return false;
            if (!emitEv(CCL_EV_QUERY_DESIGN, owner)) return false;
            QMouseEvent *m = static_cast<QMouseEvent *>(e);
            QPoint pt = w->mapTo(client, m->position().toPoint());
            int kind = e->type() == QEvent::MouseButtonPress ? CCL_EV_MOUSE_DOWN : e->type() == QEvent::MouseButtonRelease ? CCL_EV_MOUSE_UP : e->type() == QEvent::MouseButtonDblClick ? CCL_EV_MOUSE_DBL : CCL_EV_MOUSE_MOVE;
            emitEv(kind, client, client->window(), (int)m->button(), (int)m->modifiers(), pt.x(), pt.y(), (int64_t)(int)m->buttons());
            return true;
        }
        case QEvent::ApplicationActivate:
            if (o == qApp) emitEv(CCL_EV_APP_ACTIVE, nullptr, nullptr, 1);
            return false;
        case QEvent::ApplicationDeactivate:
            if (o == qApp) emitEv(CCL_EV_APP_ACTIVE, nullptr, nullptr, 0);
            return false;
        case QEvent::ApplicationPaletteChange:
            if (o == qApp) emitEv(CCL_EV_THEME, nullptr);
            return false;
        default:
            return false;
        }
    }
};

// Marks a native widget (and the child widgets that take its mouse and focus)
// as standing for `owner`.
void adopt(QWidget *owner, QWidget *w) {
    markNative(w);
    w->setProperty("cclOwner", true);
    connectDestroyed(w);
    (void)owner;
}

QFont *fontFor(const QString &family, int px, int flags) {
    QString key = family + QLatin1Char('|') + QString::number(px) + QLatin1Char('|') + QString::number(flags);
    auto it = g_font_index.find(key);
    if (it != g_font_index.end()) return it.value();
    QFont *f = new QFont(QGuiApplication::font());
    if (!family.isEmpty()) f->setFamily(family);
    if (px > 0) f->setPixelSize(px);
    f->setBold(flags & CCL_FONT_BOLD);
    f->setItalic(flags & CCL_FONT_ITALIC);
    f->setUnderline(flags & CCL_FONT_UNDERLINE);
    f->setStrikeOut(flags & CCL_FONT_STRIKEOUT);
    g_font_index.insert(key, f);
    return f;
}

Qt::CursorShape shapeOf(int s) { return (Qt::CursorShape)s; }
QCursor cursorOf(int s) {
    if (s >= 100) return g_custom_cursors.value(s, QCursor());
    return QCursor(shapeOf(s));
}

QIcon iconOf(const uint32_t *px, int w, int h) {
    if (!px || w <= 0 || h <= 0) return QIcon();
    return QIcon(QPixmap::fromImage(imageOf(px, w, h).copy()));
}

Qt::Alignment alignOf(int a) { return a == 1 ? Qt::AlignHCenter : a == 2 ? Qt::AlignRight : Qt::AlignLeft; }
Qt::ScrollBarPolicy policyOf(int p) { return p == 1 ? Qt::ScrollBarAlwaysOn : p == 2 ? Qt::ScrollBarAlwaysOff : Qt::ScrollBarAsNeeded; }

} // namespace

// ===========================================================================
// Life cycle
// ===========================================================================

extern "C" {

CCL_API int ccl_qt_abi_version(void) { return CCL_QT_ABI; }

CCL_API void ccl_qt_version(char *buf, int len) {
    std::snprintf(buf, len, "%s", qVersion());
}

CCL_API int ccl_qt_init(const char *app_name, char *err, int errlen) {
    if (g_app) return 0;
    QCoreApplication::setAttribute(Qt::AA_ShareOpenGLContexts, false);
    g_app = new QApplication(g_argc, g_argv);
    if (!qApp || QGuiApplication::platformName().isEmpty()) {
        std::snprintf(err, errlen, "Qt could not start a platform plugin");
        return 1;
    }
    QApplication::setQuitOnLastWindowClosed(false);
    if (app_name && *app_name) QCoreApplication::setApplicationName(qs(app_name));
    g_filter = new AppFilter();
    qApp->installEventFilter(g_filter);
    QObject::connect(QGuiApplication::clipboard(), &QClipboard::dataChanged, []() { g_clip_seq++; emitEv(CCL_EV_CLIPBOARD, nullptr); });
    QObject::connect(QGuiApplication::styleHints(), &QStyleHints::colorSchemeChanged, []() { emitEv(CCL_EV_THEME, nullptr); });
    QObject::connect(qApp, &QGuiApplication::commitDataRequest, [](QSessionManager &) { emitEv(CCL_EV_END_SESSION, nullptr); });
    return 0;
}

CCL_API void ccl_qt_set_callbacks(ccl_event_cb ev, ccl_paint_cb paint, void *user) {
    g_cb = ev; g_paint = paint; g_user = user;
}

CCL_API void ccl_qt_process(void) {
    QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
    QCoreApplication::processEvents(QEventLoop::AllEvents);
}

CCL_API void ccl_qt_wait(int timeout_ms) {
    QTimer t;
    t.setSingleShot(true);
    if (timeout_ms >= 0) t.start(timeout_ms < 1 ? 1 : timeout_ms);
    QCoreApplication::processEvents(QEventLoop::WaitForMoreEvents);
    t.stop();
    QCoreApplication::processEvents(QEventLoop::AllEvents);
}

CCL_API int ccl_qt_has_pending(void) {
    // Qt 6 has no QAbstractEventDispatcher::hasPendingEvents(): report "none known"; the caller then waits in
    // processEvents(WaitForMoreEvents), which returns as soon as an event or a wake-up arrives.
    return 0;
}

CCL_API void ccl_qt_wake(void) {
    if (QAbstractEventDispatcher *d = QAbstractEventDispatcher::instance(qApp ? qApp->thread() : nullptr)) d->wakeUp();
}

CCL_API void ccl_qt_shutdown(void) {
    if (!g_app) return;
    // A clipboard owner keeps the data until the manager takes it; give it time.
    QCoreApplication::processEvents(QEventLoop::AllEvents, 50);
}

CCL_API void ccl_free(void *p) { std::free(p); }

CCL_API void ccl_qt_platform(char *buf, int len) {
    std::snprintf(buf, len, "%s", QGuiApplication::platformName().toUtf8().constData());
}

// ===========================================================================
// Fonts and text
// ===========================================================================

CCL_API CclObj ccl_font_get(const char *family, int px, int flags) { return fontFor(qs(family), px, flags); }

CCL_API void ccl_font_extent(CclObj font, const char *text, int *w, int *h) {
    QFontMetrics fm(*static_cast<QFont *>(font));
    *w = text && *text ? fm.horizontalAdvance(qs(text)) : 0;
    *h = fm.height();
}

CCL_API void ccl_font_metrics(CclObj font, int *height, int *ascent, int *avg) {
    QFontMetrics fm(*static_cast<QFont *>(font));
    *height = fm.height();
    *ascent = fm.ascent();
    *avg = fm.horizontalAdvance(QLatin1Char('x'));
}

CCL_API int ccl_default_font(char *buf, int len) {
    QFont f = QGuiApplication::font();
    std::snprintf(buf, len, "%s", f.family().toUtf8().constData());
    int px = f.pixelSize();
    if (px <= 0) px = qRound(f.pointSizeF() * 96.0 / 72.0);
    return px;
}

CCL_API char *ccl_font_families(void) { return dupStr(QFontDatabase::families().join('\n')); }

CCL_API uint8_t *ccl_text_mask(CclObj font, const char *text, int angle, int *w, int *h, int *ox, int *oy) {
    QFont f = *static_cast<QFont *>(font);
    QFontMetrics fm(f);
    QString s = qs(text);
    int tw = fm.horizontalAdvance(s), th = fm.height();
    double a = angle / 10.0 * M_PI / 180.0;
    double sn = std::sin(a), cs = std::cos(a);
    auto rot = [&](double x, double y) { return QPointF(x * cs + y * sn, -x * sn + y * cs); };
    QPointF c[4] = {rot(0, 0), rot(tw, 0), rot(0, th), rot(tw, th)};
    double minx = 1e9, miny = 1e9, maxx = -1e9, maxy = -1e9;
    for (auto &p : c) { minx = qMin(minx, p.x()); miny = qMin(miny, p.y()); maxx = qMax(maxx, p.x()); maxy = qMax(maxy, p.y()); }
    int x0 = (int)std::floor(minx) - 1, y0 = (int)std::floor(miny) - 1;
    int iw = (int)std::ceil(maxx) + 1 - x0, ih = (int)std::ceil(maxy) + 1 - y0;
    if (iw <= 0 || ih <= 0 || (int64_t)iw * ih > (1 << 26)) return nullptr;
    QImage img(iw, ih, QImage::Format_ARGB32_Premultiplied);
    img.fill(Qt::transparent);
    {
        QPainter p(&img);
        p.setPen(Qt::white);
        p.setFont(f);
        p.translate(-x0, -y0);
        p.rotate(-angle / 10.0);
        p.drawText(QPointF(0, fm.ascent()), s);
    }
    uint8_t *out = (uint8_t *)std::malloc((size_t)iw * ih);
    for (int y = 0; y < ih; y++) {
        const QRgb *row = (const QRgb *)img.constScanLine(y);
        for (int x = 0; x < iw; x++) out[y * iw + x] = qAlpha(row[x]);
    }
    *w = iw; *h = ih; *ox = -x0; *oy = -y0;
    return out;
}

CCL_API uint32_t *ccl_decode_image(const uint8_t *bytes, int len, int *w, int *h) {
    QImage img;
    if (!img.loadFromData(bytes, len)) return nullptr;
    img = img.convertToFormat(QImage::Format_ARGB32);
    *w = img.width(); *h = img.height();
    uint32_t *out = (uint32_t *)std::malloc((size_t)img.width() * img.height() * 4);
    for (int y = 0; y < img.height(); y++) std::memcpy(out + (size_t)y * img.width(), img.constScanLine(y), (size_t)img.width() * 4);
    return out;
}

// ===========================================================================
// Painting
// ===========================================================================

CCL_API void ccl_p_fill_rect(CclObj p, int x, int y, int w, int h, uint32_t rgb) {
    P(p)->fillRect(x, y, w, h, rgbOf(rgb));
}

CCL_API void ccl_p_frame_rect(CclObj p, int x, int y, int w, int h, uint32_t rgb) {
    QPainter *q = P(p);
    QColor c = rgbOf(rgb);
    q->fillRect(x, y, w, 1, c);
    q->fillRect(x, y + h - 1, w, 1, c);
    if (h > 2) {
        q->fillRect(x, y + 1, 1, h - 2, c);
        q->fillRect(x + w - 1, y + 1, 1, h - 2, c);
    }
}

CCL_API void ccl_p_line(CclObj p, int x0, int y0, int x1, int y1, uint32_t rgb, int dash) {
    QPainter *q = P(p);
    QPen pen(rgbOf(rgb), 1);
    pen.setCapStyle(Qt::FlatCap);
    pen.setCosmetic(true);
    if (dash == 1) pen.setDashPattern({4, 2});
    else if (dash == 2) pen.setDashPattern({1, 1});
    q->save();
    q->setRenderHint(QPainter::Antialiasing, false);
    q->setPen(pen);
    double ax = x0 + 0.5, ay = y0 + 0.5, bx = x1 + 0.5, by = y1 + 0.5;
    double len = std::sqrt((bx - ax) * (bx - ax) + (by - ay) * (by - ay));
    if (len == 0) { q->fillRect(x0, y0, 1, 1, rgbOf(rgb)); }
    else { // GDI leaves out the last pixel
        q->drawLine(QPointF(ax, ay), QPointF(bx - (bx - ax) / len * 0.5, by - (by - ay) / len * 0.5));
    }
    q->restore();
}

CCL_API void ccl_p_dots(CclObj p, int x, int y, int w, int h, int sx, int sy, int ox, int oy, uint32_t rgb) {
    if (sx <= 0 || sy <= 0) return;
    QPainter *q = P(p);
    QColor c = rgbOf(rgb);
    auto first = [](int from, int step) { return from <= step ? step : (from + step - 1) / step * step; };
    for (int yy = first(y, sy); yy < y + h; yy += sy)
        for (int xx = first(x, sx); xx < x + w; xx += sx) q->fillRect(xx + ox, yy + oy, 1, 1, c);
}

CCL_API void ccl_p_text(CclObj p, int x, int y, const char *text, CclObj font, uint32_t rgb, int angle) {
    QPainter *q = P(p);
    QFont *f = static_cast<QFont *>(font);
    QFontMetrics fm(*f);
    q->save();
    q->setFont(*f);
    q->setPen(rgbOf(rgb));
    q->translate(x, y);
    if (angle) q->rotate(-angle / 10.0);
    q->drawText(QPointF(0, fm.ascent()), qs(text));
    q->restore();
}

CCL_API void ccl_p_clip_rect(CclObj p, int x, int y, int w, int h) {
    P(p)->setClipRect(QRect(x, y, w, h), Qt::ReplaceClip);
}

CCL_API void ccl_p_clip_none(CclObj p) { P(p)->setClipping(false); }

CCL_API void ccl_p_clip_rects(CclObj p, const int *r, int n) {
    QRegion rg;
    for (int i = 0; i < n; i++) rg += QRect(r[i * 4], r[i * 4 + 1], r[i * 4 + 2], r[i * 4 + 3]);
    P(p)->setClipRegion(rg, Qt::ReplaceClip);
}

CCL_API void ccl_p_fill_path(CclObj p, const double *pts, const int *counts, int nc, uint32_t rgb, int evenodd, int aa) {
    QPainterPath path;
    path.setFillRule(evenodd ? Qt::OddEvenFill : Qt::WindingFill);
    for (int i = 0; i < nc; i++) {
        if (counts[i] > 2) {
            path.moveTo(pts[0], pts[1]);
            for (int j = 1; j < counts[i]; j++) path.lineTo(pts[j * 2], pts[j * 2 + 1]);
            path.closeSubpath();
        }
        pts += counts[i] * 2;
    }
    QPainter *q = P(p);
    q->save();
    q->setRenderHint(QPainter::Antialiasing, aa != 0);
    q->setPen(Qt::NoPen);
    q->setBrush(rgbOf(rgb));
    q->drawPath(path);
    q->restore();
}

CCL_API void ccl_p_image(CclObj p, int dx, int dy, int dw, int dh, const uint32_t *px, int w, int h, int sx, int sy, int sw, int sh, int opacity, int filter) {
    QPainter *q = P(p);
    QImage img = imageOf(px, w, h);
    q->save();
    q->setRenderHint(QPainter::SmoothPixmapTransform, filter != 0);
    q->setOpacity(q->opacity() * opacity / 255.0);
    q->drawImage(QRect(dx, dy, dw, dh), img, QRect(sx, sy, sw, sh));
    q->restore();
}

CCL_API double ccl_p_pixel_ratio(CclObj p) {
    QPaintDevice *d = P(p)->device();
    return d ? d->devicePixelRatio() : 1.0;
}

// ===========================================================================
// Widgets
// ===========================================================================

CCL_API CclObj ccl_window_new(void) {
    Window *w = new Window();
    connectDestroyed(w);
    connectDestroyed(w->client);
    w->setProperty("cclOwner", true);
    return w;
}

CCL_API CclObj ccl_window_client(CclObj win) { return static_cast<Window *>(win)->client; }

CCL_API CclObj ccl_surface_new(CclObj parent, int flags) {
    Surface *s;
    if (flags & CCL_F_ACCESSIBLE_LIST) {
        static const bool installed = [] { QAccessible::installFactory(listInterface); return true; }();
        (void)installed;
        s = new ListSurface(W(parent));
    } else {
        s = new Surface(W(parent));
    }
    if (flags & CCL_F_MOUSE_TRANSPARENT) s->setAttribute(Qt::WA_TransparentForMouseEvents);
    connectDestroyed(s);
    return s;
}

CCL_API CclObj ccl_popup_new(void) {
    Popup *p = new Popup();
    connectDestroyed(p);
    return p;
}

CCL_API CclObj ccl_native_new(int kind, CclObj parent, int flags) {
    QWidget *par = W(parent);
    QWidget *w = nullptr;
    switch (kind) {
    case CCL_K_BUTTON: {
        auto *b = new QPushButton(par);
        b->setAutoDefault(false);
        QObject::connect(b, &QAbstractButton::clicked, [b](bool) { emitEv(CCL_EV_CLICK, b, nullptr, 0); });
        w = b;
        break;
    }
    case CCL_K_CHECK: {
        auto *b = new QCheckBox(par);
        QObject::connect(b, &QAbstractButton::clicked, [b](bool) { emitEv(CCL_EV_CLICK, b, nullptr, (int)b->checkState() == Qt::Checked ? 1 : (int)b->checkState() == Qt::PartiallyChecked ? 2 : 0); });
        w = b;
        break;
    }
    case CCL_K_RADIO: {
        auto *b = new QRadioButton(par);
        b->setAutoExclusive(false); // CCL keeps the groups
        QObject::connect(b, &QAbstractButton::clicked, [b](bool) {
            if (!b->isChecked()) { QSignalBlocker sb(b); b->setChecked(true); }
            emitEv(CCL_EV_CLICK, b, nullptr, 1);
        });
        w = b;
        break;
    }
    case CCL_K_EDIT: {
        auto *e = new QLineEdit(par);
        QObject::connect(e, &QLineEdit::textChanged, [e](const QString &t) { QByteArray b = t.toUtf8(); emitEv(CCL_EV_TEXT, e, nullptr, 0, 0, 0, 0, 0, b.constData()); });
        QObject::connect(e, &QLineEdit::selectionChanged, [e]() { emitEv(CCL_EV_SELECTION, e); });
        QObject::connect(e, &QLineEdit::cursorPositionChanged, [e](int, int) { emitEv(CCL_EV_SELECTION, e); });
        w = e;
        break;
    }
    case CCL_K_MEMO: {
        auto *e = new QPlainTextEdit(par);
        e->setTabChangesFocus(false);
        QObject::connect(e, &QPlainTextEdit::textChanged, [e]() { QByteArray b = e->toPlainText().toUtf8(); emitEv(CCL_EV_TEXT, e, nullptr, 0, 0, 0, 0, 0, b.constData()); });
        QObject::connect(e, &QPlainTextEdit::selectionChanged, [e]() { emitEv(CCL_EV_SELECTION, e); });
        QObject::connect(e, &QPlainTextEdit::cursorPositionChanged, [e]() { emitEv(CCL_EV_SELECTION, e); });
        markNative(e->viewport());
        w = e;
        break;
    }
    case CCL_K_LIST: {
        auto *l = new QListWidget(par);
        l->setSelectionMode(QAbstractItemView::SingleSelection);
        QObject::connect(l, &QListWidget::currentRowChanged, [l](int r) { emitEv(CCL_EV_SELECT, l, nullptr, r); });
        QObject::connect(l, &QListWidget::itemSelectionChanged, [l]() { emitEv(CCL_EV_SELECT_MULTI, l); });
        QObject::connect(l, &QListWidget::itemDoubleClicked, [l](QListWidgetItem *) { emitEv(CCL_EV_LIST_DBL, l); });
        markNative(l->viewport());
        w = l;
        break;
    }
    case CCL_K_COMBO: {
        auto *c = new QComboBox(par);
        c->setEditable(flags & CCL_F_EDITABLE);
        c->setInsertPolicy(QComboBox::NoInsert);
        QObject::connect(c, &QComboBox::currentIndexChanged, [c](int i) { emitEv(CCL_EV_SELECT, c, nullptr, i); });
        QObject::connect(c, &QComboBox::editTextChanged, [c](const QString &t) {
            int i = c->currentIndex();
            if (i >= 0 && c->itemText(i) == t) return;
            QByteArray b = t.toUtf8();
            emitEv(CCL_EV_TEXT, c, nullptr, 0, 0, 0, 0, 0, b.constData());
        });
        if (c->lineEdit()) { markNative(c->lineEdit()); }
        w = c;
        break;
    }
    case CCL_K_PROGRESS: {
        auto *p = new QProgressBar(par);
        if (flags & CCL_F_VERTICAL) { p->setOrientation(Qt::Vertical); p->setInvertedAppearance(false); }
        p->setTextVisible(false);
        w = p;
        break;
    }
    default:
        return nullptr;
    }
    adopt(w, w);
    return w;
}

CCL_API void ccl_widget_destroy(CclObj w) {
    // Closing the event loop's pending work first: deferred deletion is safer
    // when called from inside an event.
    QWidget *q = W(w);
    q->hide();
    q->setParent(nullptr);
    q->deleteLater();
}

CCL_API void ccl_widget_set_geometry(CclObj w, int x, int y, int cw, int ch) { W(w)->setGeometry(x, y, cw, ch); }

CCL_API void ccl_widget_set_visible(CclObj w, int v) {
    QWidget *q = W(w);
    if (v && !q->isWindow() && !q->parentWidget()) return;
    q->setVisible(v != 0);
}

CCL_API void ccl_widget_set_enabled(CclObj w, int e) { W(w)->setEnabled(e != 0); }
CCL_API void ccl_widget_update(CclObj w) { W(w)->update(); }
CCL_API void ccl_widget_raise(CclObj w) { W(w)->raise(); }

CCL_API void ccl_widget_set_font(CclObj w, CclObj font) {
    QWidget *q = W(w);
    if (!font) q->setFont(QFont());
    else q->setFont(*static_cast<QFont *>(font));
}

CCL_API void ccl_widget_set_focus(CclObj w) { W(w)->setFocus(Qt::OtherFocusReason); }

CCL_API void ccl_widget_set_text(CclObj w, const char *text) {
    QWidget *q = W(w);
    QString t = qs(text);
    if (q->isWindow()) { q->setWindowTitle(t); return; }
    if (auto *b = qobject_cast<QAbstractButton *>(q)) b->setText(t);
    else if (auto *e = qobject_cast<QLineEdit *>(q)) { if (e->text() != t) e->setText(t); }
}

CCL_API void ccl_widget_set_cursor(CclObj w, int shape) {
    if (shape < 0) W(w)->unsetCursor();
    else W(w)->setCursor(cursorOf(shape));
}

CCL_API void ccl_widget_set_rtl(CclObj w, int rtl) { W(w)->setLayoutDirection(rtl ? Qt::RightToLeft : Qt::LeftToRight); }

CCL_API int ccl_accessibility_active(void) { return QAccessible::isActive(); }

CCL_API void ccl_accessible_list_rows(CclObj w, const CclAccessibleListRow *rows, int count) {
    auto *list = dynamic_cast<ListSurface *>(W(w));
    if (!list) return;
    while (list->rows.size() > count) delete list->rows.takeLast();
    for (int i = 0; i < count; ++i) {
        bool added = i == list->rows.size();
        if (added) list->rows.append(new AccessibleRow(list));
        auto *row = list->rows[i];
        const auto &item = rows[i];
        row->key = item.key;
        row->setGeometry(item.x, item.y, item.width, item.height);
        if (row->accessibleName() != qs(item.name)) row->setAccessibleName(qs(item.name));
        if (row->accessibleDescription() != qs(item.description))
            row->setAccessibleDescription(qs(item.description));
        bool changed = row->selected != bool(item.selected);
        row->selected = item.selected;
        if (added) row->show();
        if (changed) {
            QAccessibleEvent event(row, row->selected ? QAccessible::SelectionAdd : QAccessible::SelectionRemove);
            QAccessible::updateAccessibility(&event);
        }
    }
}

CCL_API void ccl_widget_set_accessible(CclObj w, const char *name, const char *desc) {
    W(w)->setAccessibleName(qs(name));
    W(w)->setAccessibleDescription(qs(desc));
}

CCL_API void ccl_widget_set_tooltip(CclObj w, const char *text) { W(w)->setToolTip(qs(text)); }
CCL_API uint64_t ccl_widget_win_id(CclObj w) { return (uint64_t)W(w)->winId(); }

CCL_API void ccl_widget_to_global(CclObj w, int x, int y, int *gx, int *gy) {
    QPoint p = W(w)->mapToGlobal(QPoint(x, y));
    *gx = p.x(); *gy = p.y();
}

CCL_API void ccl_widget_size(CclObj w, int *cw, int *ch) { *cw = W(w)->width(); *ch = W(w)->height(); }

CCL_API CclObj ccl_combo_line_edit(CclObj c) {
    auto *cb = qobject_cast<QComboBox *>(W(c));
    return cb ? cb->lineEdit() : nullptr;
}

// ---- windows ---------------------------------------------------------------

CCL_API void ccl_window_set_flags(CclObj win, int resizable, int decorated, int on_top, int tool) {
    Window *w = static_cast<Window *>(win);
    bool vis = w->isVisible();
    Qt::WindowFlags f = Qt::Window;
    if (!decorated) f |= Qt::FramelessWindowHint;
    else f |= Qt::WindowTitleHint | Qt::WindowSystemMenuHint | Qt::WindowCloseButtonHint | Qt::WindowMinMaxButtonsHint;
    if (tool) f |= Qt::Tool;
    if (on_top) f |= Qt::WindowStaysOnTopHint;
    if (f != w->windowFlags()) {
        w->setWindowFlags(f);
        if (vis) w->show();
    }
    if (!resizable) {
        w->fixedSize = true;
        w->setFixedSize(w->size());
    } else if (w->fixedSize) {
        w->fixedSize = false;
        w->setMinimumSize(0, 0);
        w->setMaximumSize(QWIDGETSIZE_MAX, QWIDGETSIZE_MAX);
    }
}

CCL_API void ccl_window_set_icon(CclObj win, const uint32_t *px, int w, int h) { W(win)->setWindowIcon(iconOf(px, w, h)); }

CCL_API void ccl_window_show(CclObj win, int state) {
    QWidget *w = W(win);
    switch (state) {
    case 1: w->showMinimized(); break;
    case 2: w->showMaximized(); break;
    case 3: w->showFullScreen(); break;
    default: w->showNormal(); w->show(); break;
    }
}

CCL_API void ccl_window_hide(CclObj win) { W(win)->hide(); }

CCL_API int ccl_window_state(CclObj win) {
    Qt::WindowStates s = W(win)->windowState();
    return (s & Qt::WindowFullScreen) ? 3 : (s & Qt::WindowMinimized) ? 1 : (s & Qt::WindowMaximized) ? 2 : 0;
}

CCL_API void ccl_window_set_modal(CclObj win, CclObj owner, int modal) {
    QWidget *w = W(win);
    Qt::WindowModality want = modal ? Qt::ApplicationModal : Qt::NonModal;
    bool changed = w->windowModality() != want;
    if (modal && owner && w->windowHandle() && W(owner)->windowHandle()) w->windowHandle()->setTransientParent(W(owner)->windowHandle());
    if (!changed) return;
    bool vis = w->isVisible();
    w->setWindowModality(want);
    // Qt applies the modality when the window is shown.
    if (vis) { w->hide(); w->show(); }
}

CCL_API void ccl_window_get_frame(CclObj win, int *x, int *y, int *cw, int *ch) {
    QWidget *w = W(win);
    *x = w->pos().x(); *y = w->pos().y(); *cw = w->width(); *ch = w->height();
}

CCL_API void ccl_window_set_frame(CclObj win, int move, int x, int y, int cw, int ch) {
    Window *w = static_cast<Window *>(win);
    if (move) w->move(x, y);
    if (w->fixedSize) w->setFixedSize(cw, ch);
    else w->resize(cw, ch);
}

CCL_API void ccl_window_client_origin(CclObj win, int *gx, int *gy) {
    QPoint p = static_cast<Window *>(win)->client->mapToGlobal(QPoint(0, 0));
    *gx = p.x(); *gy = p.y();
}

CCL_API int ccl_window_menubar_height(CclObj win) {
    QMenuBar *b = static_cast<Window *>(win)->menuBar();
    if (!b || b->isNativeMenuBar() || b->actions().isEmpty()) return 0;
    return b->sizeHint().height();
}

CCL_API void ccl_window_to_front(CclObj win) {
    QWidget *w = W(win);
    w->raise();
    w->activateWindow();
}

CCL_API void ccl_window_set_dark_title(CclObj, int) { /* the color scheme (ccl_set_color_scheme) decides */ }

// ---- menus -----------------------------------------------------------------

CCL_API void ccl_menubar_clear(CclObj win) {
    Window *w = static_cast<Window *>(win);
    QMenuBar *b = w->menuBar();
    for (QMenu *m : b->findChildren<QMenu *>(QString(), Qt::FindDirectChildrenOnly)) m->deleteLater();
    b->clear();
}

CCL_API CclObj ccl_menubar_add_menu(CclObj win, const char *text, int enabled) {
    QMenu *m = static_cast<Window *>(win)->menuBar()->addMenu(qs(text));
    m->setEnabled(enabled != 0);
    return m;
}

CCL_API CclObj ccl_menu_new(void) { return new QMenu(); }

CCL_API CclObj ccl_menu_add_submenu(CclObj menu, const char *text, int enabled) {
    QMenu *m = static_cast<QMenu *>(menu)->addMenu(qs(text));
    m->setEnabled(enabled != 0);
    return m;
}

CCL_API CclObj ccl_menu_add_action(CclObj menu, const char *text, const char *shortcut, int64_t id, int flags, const uint32_t *icon, int iw, int ih) {
    QMenu *m = static_cast<QMenu *>(menu);
    QString t = qs(text);
    QString sc = qs(shortcut);
    if (!sc.isEmpty()) t += QLatin1Char('\t') + sc;
    QAction *a = m->addAction(t);
    a->setEnabled(flags & CCL_M_ENABLED);
    if (flags & (CCL_M_CHECKABLE | CCL_M_RADIO)) {
        a->setCheckable(true);
        a->setChecked(flags & CCL_M_CHECKED);
    }
    if (icon) a->setIcon(iconOf(icon, iw, ih));
    a->setData((qlonglong)id);
    QObject::connect(a, &QAction::triggered, [a, id](bool) { emitEv(CCL_EV_MENU, a, nullptr, 0, 0, 0, 0, id); });
    return a;
}

CCL_API void ccl_menu_add_separator(CclObj menu) { static_cast<QMenu *>(menu)->addSeparator(); }
CCL_API void ccl_menu_set_font(CclObj menu, CclObj font) {
    if (font) static_cast<QMenu *>(menu)->setFont(*static_cast<QFont *>(font));
}

CCL_API int ccl_menu_exec(CclObj menu, int gx, int gy, int64_t *id) {
    QMenu *m = static_cast<QMenu *>(menu);
    g_active_menu = m;
    QAction *a = m->exec(QPoint(gx, gy));
    g_active_menu = nullptr;
    if (!a) return 0;
    *id = a->data().toLongLong();
    return 1;
}

CCL_API void ccl_menu_close_active(void) {
    if (g_active_menu) g_active_menu->close();
}

CCL_API void ccl_menu_destroy(CclObj menu) { delete static_cast<QMenu *>(menu); }

// ---- native widget state ---------------------------------------------------

CCL_API void ccl_check_set(CclObj w, int state) {
    auto *c = qobject_cast<QCheckBox *>(W(w));
    if (!c) return;
    if (state == 2) c->setTristate(true);
    c->setCheckState(state == 2 ? Qt::PartiallyChecked : state == 1 ? Qt::Checked : Qt::Unchecked);
}

CCL_API void ccl_radio_set(CclObj w, int checked) {
    if (auto *r = qobject_cast<QRadioButton *>(W(w))) r->setChecked(checked != 0);
}

CCL_API void ccl_edit_set(CclObj w, const char *text, int ro, int maxlen, uint32_t password, const char *ph, int align) {
    auto *e = qobject_cast<QLineEdit *>(W(w));
    if (!e) return;
    QString t = qs(text);
    if (e->text() != t) e->setText(t);
    e->setReadOnly(ro != 0);
    e->setMaxLength(maxlen > 0 ? maxlen : 32767);
    e->setEchoMode(password ? QLineEdit::Password : QLineEdit::Normal);
    e->setPlaceholderText(qs(ph));
    e->setAlignment(alignOf(align) | Qt::AlignVCenter);
}

CCL_API void ccl_memo_set(CclObj w, const char *text, int ro, int wrap, int hbar, int vbar, int align) {
    auto *e = qobject_cast<QPlainTextEdit *>(W(w));
    if (!e) return;
    QString t = qs(text);
    if (e->toPlainText() != t) e->setPlainText(t);
    e->setReadOnly(ro != 0);
    e->setLineWrapMode(wrap ? QPlainTextEdit::WidgetWidth : QPlainTextEdit::NoWrap);
    e->setHorizontalScrollBarPolicy(wrap ? Qt::ScrollBarAlwaysOff : policyOf(hbar));
    e->setVerticalScrollBarPolicy(policyOf(vbar));
    QTextOption o = e->document()->defaultTextOption();
    if (o.alignment() != alignOf(align)) { o.setAlignment(alignOf(align)); e->document()->setDefaultTextOption(o); }
}

CCL_API void ccl_edit_get_selection(CclObj w, int *start, int *end) {
    QWidget *q = W(w);
    if (auto *e = qobject_cast<QLineEdit *>(q)) {
        if (e->hasSelectedText()) { *start = e->selectionStart(); *end = *start + e->selectedText().length(); }
        else *start = *end = e->cursorPosition();
    } else if (auto *m = qobject_cast<QPlainTextEdit *>(q)) {
        QTextCursor c = m->textCursor();
        *start = c.selectionStart(); *end = c.selectionEnd();
    } else *start = *end = 0;
}

CCL_API void ccl_edit_select(CclObj w, int anchor, int caret) {
    QWidget *q = W(w);
    if (auto *e = qobject_cast<QLineEdit *>(q)) {
        e->setSelection(anchor, caret - anchor);
    } else if (auto *m = qobject_cast<QPlainTextEdit *>(q)) {
        QTextCursor c = m->textCursor();
        c.setPosition(anchor);
        c.setPosition(caret, QTextCursor::KeepAnchor);
        m->setTextCursor(c);
    }
}

CCL_API int ccl_edit_command(CclObj w, int cmd) {
    QWidget *q = W(w);
    auto *e = qobject_cast<QLineEdit *>(q);
    auto *m = qobject_cast<QPlainTextEdit *>(q);
    if (!e && !m) return 0;
    switch (cmd) {
    case 0: e ? e->cut() : m->cut(); break;
    case 1: e ? e->copy() : m->copy(); break;
    case 2: e ? e->paste() : m->paste(); break;
    case 3: if (e) e->del(); else m->textCursor().removeSelectedText(); break;
    case 4: e ? e->selectAll() : m->selectAll(); break;
    case 5: e ? e->undo() : m->undo(); break;
    case 6: e ? e->redo() : m->redo(); break;
    default: return 0;
    }
    return 1;
}

CCL_API void ccl_list_clear(CclObj w) { static_cast<QListWidget *>(W(w))->clear(); }
CCL_API void ccl_list_append(CclObj w, const char *t) { static_cast<QListWidget *>(W(w))->addItem(qs(t)); }
CCL_API void ccl_list_set_multi(CclObj w, int multi) {
    static_cast<QListWidget *>(W(w))->setSelectionMode(multi ? QAbstractItemView::ExtendedSelection : QAbstractItemView::SingleSelection);
}
CCL_API void ccl_list_set_current(CclObj w, int i) {
    auto *l = static_cast<QListWidget *>(W(w));
    if (i < 0) { l->clearSelection(); l->setCurrentRow(-1); }
    else l->setCurrentRow(i);
}
CCL_API void ccl_list_set_selected(CclObj w, int i, int on) {
    auto *l = static_cast<QListWidget *>(W(w));
    if (QListWidgetItem *it = l->item(i)) it->setSelected(on != 0);
}
CCL_API int ccl_list_is_selected(CclObj w, int i) {
    auto *l = static_cast<QListWidget *>(W(w));
    QListWidgetItem *it = l->item(i);
    return it && it->isSelected();
}
CCL_API int ccl_list_selected(CclObj w, int *out, int cap) {
    auto *l = static_cast<QListWidget *>(W(w));
    int n = 0;
    for (int i = 0; i < l->count(); i++)
        if (l->item(i)->isSelected()) { if (n < cap) out[n] = i; n++; }
    return n;
}

CCL_API void ccl_combo_clear(CclObj w) { static_cast<QComboBox *>(W(w))->clear(); }
CCL_API void ccl_combo_append(CclObj w, const char *t) { static_cast<QComboBox *>(W(w))->addItem(qs(t)); }
CCL_API void ccl_combo_set_current(CclObj w, int i) { static_cast<QComboBox *>(W(w))->setCurrentIndex(i); }
CCL_API int ccl_combo_current(CclObj w) { return static_cast<QComboBox *>(W(w))->currentIndex(); }
CCL_API void ccl_combo_set_edit(CclObj w, const char *text, int ro, int maxlen, const char *ph) {
    auto *c = static_cast<QComboBox *>(W(w));
    QLineEdit *e = c->lineEdit();
    if (!e) return;
    QString t = qs(text);
    if (e->text() != t) e->setText(t);
    e->setReadOnly(ro != 0);
    e->setMaxLength(maxlen > 0 ? maxlen : 32767);
    e->setPlaceholderText(qs(ph));
}
CCL_API void ccl_combo_select_text(CclObj w, int start, int len) {
    if (QLineEdit *e = static_cast<QComboBox *>(W(w))->lineEdit()) e->setSelection(start, len);
}

CCL_API void ccl_progress_set(CclObj w, int mn, int mx, int pos, int marquee) {
    auto *p = static_cast<QProgressBar *>(W(w));
    if (marquee) { p->setRange(0, 0); return; }
    p->setRange(mn, mx > mn ? mx : mn + 1);
    p->setValue(pos);
}

// ===========================================================================
// Dialogs
// ===========================================================================

CCL_API int ccl_msgbox(CclObj parent, const char *title, const char *text, int icon, const char *const *labels, int n, int def, int esc) {
    QMessageBox box(W(parent));
    box.setWindowTitle(qs(title));
    box.setText(qs(text));
    box.setIcon(icon == 0 ? QMessageBox::Information : icon == 1 ? QMessageBox::Warning : icon == 2 ? QMessageBox::Critical : icon == 3 ? QMessageBox::Question : QMessageBox::NoIcon);
    QList<QPushButton *> btns;
    for (int i = 0; i < n; i++) {
        QPushButton *b = box.addButton(qs(labels[i]), i == esc ? QMessageBox::RejectRole : QMessageBox::AcceptRole);
        btns << b;
    }
    if (def >= 0 && def < n) box.setDefaultButton(btns[def]);
    if (esc >= 0 && esc < n) box.setEscapeButton(btns[esc]);
    box.exec();
    QAbstractButton *c = box.clickedButton();
    for (int i = 0; i < n; i++) if (c == btns[i]) return i;
    return esc;
}

CCL_API char *ccl_file_dialog(CclObj parent, int mode, int multi, const char *title, const char *dir, const char *file, const char *filters, int *fi, int overwrite, int must_exist) {
    QFileDialog d(W(parent), qs(title), qs(dir), qs(filters));
    d.setAcceptMode(mode ? QFileDialog::AcceptSave : QFileDialog::AcceptOpen);
    d.setFileMode(mode ? QFileDialog::AnyFile : multi ? QFileDialog::ExistingFiles : must_exist ? QFileDialog::ExistingFile : QFileDialog::AnyFile);
    if (!overwrite) d.setOption(QFileDialog::DontConfirmOverwrite);
    QStringList fl = qs(filters).split(QStringLiteral(";;"), Qt::SkipEmptyParts);
    if (fi && *fi >= 0 && *fi < fl.size()) d.selectNameFilter(fl[*fi]);
    if (file && *file) d.selectFile(qs(file));
    if (!d.exec()) return nullptr;
    if (fi) *fi = fl.indexOf(d.selectedNameFilter());
    return dupStr(d.selectedFiles().join('\n'));
}

CCL_API char *ccl_dir_dialog(CclObj parent, const char *title, const char *initial, const char *places) {
    QFileDialog dlg(W(parent), qs(title), qs(initial));
    dlg.setFileMode(QFileDialog::Directory);
    dlg.setOption(QFileDialog::ShowDirsOnly, true);
    // The sidebar: home, desktop, documents, then the application's places and recent folders (one per line).
    QList<QUrl> urls;
    for (QStandardPaths::StandardLocation l : {QStandardPaths::HomeLocation, QStandardPaths::DesktopLocation, QStandardPaths::DocumentsLocation})
        urls << QUrl::fromLocalFile(QStandardPaths::writableLocation(l));
    for (const QString &p : qs(places).split('\n', Qt::SkipEmptyParts))
        urls << QUrl::fromLocalFile(p);
    for (const QUrl &u : dlg.sidebarUrls())
        if (!urls.contains(u)) urls << u;
    dlg.setSidebarUrls(urls);
    if (dlg.exec() != QDialog::Accepted || dlg.selectedFiles().isEmpty()) return nullptr;
    return dupStr(dlg.selectedFiles().first());
}

CCL_API int ccl_color_dialog(CclObj parent, uint32_t initial, uint32_t *out) {
    QColor c = QColorDialog::getColor(rgbOf(initial), W(parent));
    if (!c.isValid()) return 0;
    *out = rgbToU32(c);
    return 1;
}

// ===========================================================================
// Clipboard
// ===========================================================================

CCL_API char *ccl_clip_text(void) {
    const QMimeData *m = QGuiApplication::clipboard()->mimeData();
    if (!m || !m->hasText()) return nullptr;
    return dupStr(m->text());
}

CCL_API void ccl_clip_set_text(const char *text) { QGuiApplication::clipboard()->setText(qs(text)); }

CCL_API char *ccl_clip_formats(void) {
    const QMimeData *m = QGuiApplication::clipboard()->mimeData();
    return dupStr(m ? m->formats().join('\n') : QString());
}

CCL_API uint8_t *ccl_clip_get(const char *mime, int *len) {
    const QMimeData *m = QGuiApplication::clipboard()->mimeData();
    if (!m || !m->hasFormat(qs(mime))) return nullptr;
    QByteArray b = m->data(qs(mime));
    *len = b.size();
    uint8_t *p = (uint8_t *)std::malloc(b.size() + 1);
    std::memcpy(p, b.constData(), b.size());
    return p;
}

CCL_API void ccl_clip_set(const char *const *mimes, const uint8_t *const *data, const int *lens, int n) {
    auto *m = new QMimeData();
    for (int i = 0; i < n; i++) m->setData(qs(mimes[i]), QByteArray((const char *)data[i], lens[i]));
    QGuiApplication::clipboard()->setMimeData(m);
}

CCL_API uint64_t ccl_clip_sequence(void) { return g_clip_seq; }

// ===========================================================================
// Tray
// ===========================================================================

CCL_API int ccl_tray_available(void) { return QSystemTrayIcon::isSystemTrayAvailable(); }

CCL_API CclObj ccl_tray_new(void) {
    auto *t = new QSystemTrayIcon();
    QObject::connect(t, &QSystemTrayIcon::activated, [t](QSystemTrayIcon::ActivationReason r) {
        QPoint p = QCursor::pos();
        if (r == QSystemTrayIcon::Trigger) emitEv(CCL_EV_TRAY, t, nullptr, 0);
        else if (r == QSystemTrayIcon::DoubleClick) emitEv(CCL_EV_TRAY, t, nullptr, 1);
        else if (r == QSystemTrayIcon::Context) emitEv(CCL_EV_TRAY, t, nullptr, 2, 0, p.x(), p.y());
    });
    QObject::connect(t, &QSystemTrayIcon::messageClicked, [t]() { emitEv(CCL_EV_TRAY, t, nullptr, 3); });
    return t;
}

CCL_API void ccl_tray_set(CclObj t, const uint32_t *icon, int w, int h, const char *tip, int visible) {
    auto *q = static_cast<QSystemTrayIcon *>(t);
    QIcon i = iconOf(icon, w, h);
    if (i.isNull()) i = QApplication::windowIcon();
    if (i.isNull()) i = QApplication::style()->standardIcon(QStyle::SP_ComputerIcon);
    q->setIcon(i);
    q->setToolTip(qs(tip));
    q->setVisible(visible != 0);
}

CCL_API void ccl_tray_message(CclObj t, const char *title, const char *text, int icon, int ms) {
    static_cast<QSystemTrayIcon *>(t)->showMessage(qs(title), qs(text), icon == 1 ? QSystemTrayIcon::Information : icon == 2 ? QSystemTrayIcon::Warning : icon == 3 ? QSystemTrayIcon::Critical : QSystemTrayIcon::NoIcon, ms);
}

CCL_API void ccl_tray_destroy(CclObj t) {
    auto *q = static_cast<QSystemTrayIcon *>(t);
    q->hide();
    delete q;
}

// ===========================================================================
// Screens, theme, system
// ===========================================================================

CCL_API int ccl_screen_count(void) { return QGuiApplication::screens().size(); }

CCL_API int ccl_screen_info(int i, int *o) {
    QList<QScreen *> l = QGuiApplication::screens();
    if (i < 0 || i >= l.size()) return 0;
    QScreen *s = l[i];
    QRect g = s->geometry(), a = s->availableGeometry();
    o[0] = g.x(); o[1] = g.y(); o[2] = g.width(); o[3] = g.height();
    o[4] = a.x(); o[5] = a.y(); o[6] = a.width(); o[7] = a.height();
    o[8] = s == QGuiApplication::primaryScreen();
    o[9] = qRound(s->devicePixelRatio() * 100);
    o[10] = qRound(s->logicalDotsPerInch());
    o[11] = qRound(s->refreshRate());
    return 1;
}

CCL_API int ccl_dark_mode(void) {
    Qt::ColorScheme s = QGuiApplication::styleHints()->colorScheme();
    if (s == Qt::ColorScheme::Dark) return 1;
    if (s == Qt::ColorScheme::Light) return 0;
    // Unknown scheme: judge by the palette.
    QColor w = QGuiApplication::palette().color(QPalette::Window), t = QGuiApplication::palette().color(QPalette::WindowText);
    return t.lightness() > w.lightness() ? 1 : 0;
}

CCL_API int64_t ccl_accent_color(void) {
    QColor c = QGuiApplication::palette().color(QPalette::Accent);  // QStyleHints has no accentColor()
    if (!c.isValid()) c = QGuiApplication::palette().color(QPalette::Highlight);
    return c.isValid() ? (int64_t)rgbToU32(c) : -1;
}

CCL_API uint32_t ccl_palette_color(int group, int role) {
    return rgbToU32(QGuiApplication::palette().color((QPalette::ColorGroup)group, (QPalette::ColorRole)role));
}

CCL_API void ccl_set_palette(const int *roles, const uint32_t *rgb, int n) {
    if (n <= 0) { QGuiApplication::setPalette(QPalette()); return; }
    QPalette p = QGuiApplication::palette();
    for (int i = 0; i < n; i++) {
        // Roles with 0x1000 set are for disabled widgets only.
        if (roles[i] & 0x1000) p.setColor(QPalette::Disabled, (QPalette::ColorRole)(roles[i] & 0xfff), rgbOf(rgb[i]));
        else p.setColor((QPalette::ColorRole)roles[i], rgbOf(rgb[i]));
    }
    QGuiApplication::setPalette(p);
}

CCL_API void ccl_set_color_scheme(int scheme) {
    QGuiApplication::styleHints()->setColorScheme(scheme == 1 ? Qt::ColorScheme::Light : scheme == 2 ? Qt::ColorScheme::Dark : Qt::ColorScheme::Unknown);
}

CCL_API int ccl_metric(int which) {
    switch (which) {
    case 0: return QApplication::style()->pixelMetric(QStyle::PM_ScrollBarExtent);
    case 1: return QApplication::doubleClickInterval();
    case 2: return 4;
    case 3: return QApplication::startDragDistance();
    case 4: return QApplication::wheelScrollLines();
    case 5: return QApplication::cursorFlashTime() / 2;
    case 6: { QMenuBar b; return b.sizeHint().height(); }
    case 7: return QApplication::style()->pixelMetric(QStyle::PM_LargeIconSize);
    case 8: return QApplication::style()->pixelMetric(QStyle::PM_SmallIconSize);
    case 9: return QApplication::style()->pixelMetric(QStyle::PM_DefaultFrameWidth);
    }
    return -1;
}

CCL_API void ccl_cursor_pos(int *x, int *y) { QPoint p = QCursor::pos(); *x = p.x(); *y = p.y(); }
CCL_API void ccl_set_cursor_pos(int x, int y) { QCursor::setPos(x, y); }
CCL_API int ccl_keyboard_modifiers(void) { return (int)QGuiApplication::queryKeyboardModifiers(); }
CCL_API int ccl_mouse_buttons(void) { return (int)QGuiApplication::mouseButtons(); }

CCL_API void ccl_override_cursor(int shape) {
    while (QGuiApplication::overrideCursor()) QGuiApplication::restoreOverrideCursor();
    if (shape >= 0) QGuiApplication::setOverrideCursor(cursorOf(shape));
}

CCL_API void ccl_cursor_custom(int shape, const uint32_t *px, int w, int h, int hx, int hy) {
    if (!px) { g_custom_cursors.remove(shape); return; }
    g_custom_cursors.insert(shape, QCursor(QPixmap::fromImage(imageOf(px, w, h).copy()), hx, hy));
}

CCL_API void ccl_app_set_icon(const uint32_t *px, int w, int h) { QGuiApplication::setWindowIcon(iconOf(px, w, h)); }
CCL_API void ccl_app_set_name(const char *name) { QGuiApplication::setApplicationDisplayName(qs(name)); }
CCL_API void ccl_open_url(const char *url) { QDesktopServices::openUrl(QUrl::fromUserInput(qs(url))); }

} // extern "C"
