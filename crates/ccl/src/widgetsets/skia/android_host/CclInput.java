package dev.finalforge.ccl;

import android.app.Activity;
import android.content.Context;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.text.TextUtils;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;

import java.util.concurrent.CountDownLatch;
import java.util.concurrent.LinkedBlockingDeque;
import java.util.concurrent.TimeUnit;

/**
 * The text input bridge of CCL's Android host.  A NativeActivity has no InputConnection, so the soft keyboard can
 * only send raw key events: no composition, no autocorrect, no swipe typing, no CJK.  This class owns a tiny,
 * invisible view that does the input connection, with a mirror of the text of the CCL control that has the focus.
 * The input method edits the mirror; after every edit the whole state (text, selection, composing region) goes to
 * the native side, which turns the difference into key presses on the control.  The native side puts the control's
 * own text back with {@link #setState}.
 *
 * Everything is static and thread safe (the native thread calls it); the view work is posted to the UI thread.
 * The native side takes the events with {@link #take}, blocking on its own helper thread.
 */
public final class CclInput {
    private static final char SEP = '\u0001';
    private static CclInput inst;

    private final Activity act;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final LinkedBlockingDeque<String> queue = new LinkedBlockingDeque<String>();
    private final Editable mirror = new SpannableStringBuilder();
    private InputView view;
    private int inputType = EditorInfo.TYPE_CLASS_TEXT;
    private int imeOptions = EditorInfo.IME_ACTION_DONE;
    private boolean shown;

    private CclInput(Activity a) {
        act = a;
    }

    /** Makes the input view; false when it cannot be made.  Call once, from any thread. */
    public static synchronized boolean init(final Activity a) {
        if (inst != null) return true;
        final CclInput r = new CclInput(a);
        final CountDownLatch done = new CountDownLatch(1);
        r.ui.post(new Runnable() {
            public void run() {
                try {
                    r.view = new InputView(a, r);
                    a.addContentView(r.view, new ViewGroup.LayoutParams(1, 1));
                } catch (RuntimeException e) {
                    r.view = null;
                }
                done.countDown();
            }
        });
        try {
            done.await(3, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            return false;
        }
        if (r.view == null) return false;
        inst = r;
        return true;
    }

    /**
     * Shows the keyboard for a field.  inputType and imeOptions are Android's; text and the selection (UTF-16
     * offsets) are the field's content.
     */
    public static void show(final int inputType, final int imeOptions, final String text, final int selStart, final int selEnd) {
        final CclInput r = inst;
        if (r == null) return;
        r.ui.post(new Runnable() {
            public void run() {
                r.inputType = inputType;
                r.imeOptions = imeOptions;
                r.load(text, selStart, selEnd);
                InputMethodManager imm = (InputMethodManager) r.act.getSystemService(Context.INPUT_METHOD_SERVICE);
                r.view.requestFocus();
                if (r.shown) imm.restartInput(r.view);
                imm.showSoftInput(r.view, 0);
                r.shown = true;
            }
        });
    }

    /** Hides the keyboard. */
    public static void hide() {
        final CclInput r = inst;
        if (r == null) return;
        r.ui.post(new Runnable() {
            public void run() {
                InputMethodManager imm = (InputMethodManager) r.act.getSystemService(Context.INPUT_METHOD_SERVICE);
                imm.hideSoftInputFromWindow(r.view.getWindowToken(), 0);
                imm.restartInput(r.view);
                r.shown = false;
            }
        });
    }

    /** The field's text or selection changed on the native side (not by the input method). */
    public static void setState(final String text, final int selStart, final int selEnd) {
        final CclInput r = inst;
        if (r == null) return;
        r.ui.post(new Runnable() {
            public void run() {
                String now = r.mirror.toString();
                int s = Selection.getSelectionStart(r.mirror), e = Selection.getSelectionEnd(r.mirror);
                if (now.equals(text) && s == selStart && e == selEnd) return;
                r.load(text, selStart, selEnd);
                InputMethodManager imm = (InputMethodManager) r.act.getSystemService(Context.INPUT_METHOD_SERVICE);
                imm.restartInput(r.view);
            }
        });
    }

    /** The next event for the native side, or null after a second without one. */
    public static String take() {
        final CclInput r = inst;
        if (r == null) return null;
        try {
            return r.queue.poll(1000, TimeUnit.MILLISECONDS);
        } catch (InterruptedException e) {
            return null;
        }
    }

    private void load(String text, int s, int e) {
        BaseInputConnection.removeComposingSpans(mirror);
        mirror.replace(0, mirror.length(), text);
        int n = mirror.length();
        Selection.setSelection(mirror, Math.max(0, Math.min(s, n)), Math.max(0, Math.min(e, n)));
    }

    /** Sends the state of the mirror, replacing one that was not taken yet. */
    private void post() {
        int cs = -1, ce = -1;
        Object[] spans = mirror.getSpans(0, mirror.length(), Object.class);
        for (Object o : spans) {
            if ((mirror.getSpanFlags(o) & Editable.SPAN_COMPOSING) != 0) {
                cs = mirror.getSpanStart(o);
                ce = mirror.getSpanEnd(o);
            }
        }
        String m = "T" + SEP + Selection.getSelectionStart(mirror) + SEP + Selection.getSelectionEnd(mirror) + SEP + cs + SEP + ce + SEP + mirror;
        String last = queue.peekLast();
        if (last != null && last.charAt(0) == 'T') queue.pollLast();
        queue.offer(m);
    }

    private void event(String kind, int a, int b) {
        queue.offer(kind + SEP + a + SEP + b);
    }

    private static final class InputView extends View {
        private final CclInput r;

        InputView(Context c, CclInput r) {
            super(c);
            this.r = r;
            setFocusable(true);
            setFocusableInTouchMode(true);
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return true;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo out) {
            out.inputType = r.inputType;
            out.imeOptions = r.imeOptions | EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
            out.initialSelStart = Selection.getSelectionStart(r.mirror);
            out.initialSelEnd = Selection.getSelectionEnd(r.mirror);
            if (out.initialSelStart >= 0) out.initialCapsMode = TextUtils.getCapsMode(r.mirror, out.initialSelStart, r.inputType);
            return new Conn(this, r);
        }
    }

    private static final class Conn extends BaseInputConnection {
        private final CclInput r;
        private int batch;

        Conn(View v, CclInput r) {
            super(v, true);
            this.r = r;
        }

        @Override
        public Editable getEditable() {
            return r.mirror;
        }

        @Override
        public boolean beginBatchEdit() {
            batch++;
            return true;
        }

        @Override
        public boolean endBatchEdit() {
            if (batch > 0) batch--;
            if (batch == 0) r.post();
            return batch > 0;
        }

        private boolean done(boolean ok) {
            if (batch == 0) r.post();
            return ok;
        }

        @Override
        public boolean commitText(CharSequence t, int cursor) {
            return done(super.commitText(t, cursor));
        }

        @Override
        public boolean setComposingText(CharSequence t, int cursor) {
            return done(super.setComposingText(t, cursor));
        }

        @Override
        public boolean setComposingRegion(int s, int e) {
            return done(super.setComposingRegion(s, e));
        }

        @Override
        public boolean finishComposingText() {
            return done(super.finishComposingText());
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            return done(super.deleteSurroundingText(before, after));
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            return done(super.deleteSurroundingTextInCodePoints(before, after));
        }

        @Override
        public boolean setSelection(int s, int e) {
            return done(super.setSelection(s, e));
        }

        @Override
        public boolean performEditorAction(int action) {
            r.event("A", action, 0);
            return true;
        }

        @Override
        public boolean performContextMenuAction(int id) {
            // select all, cut, copy, paste: the native side has them on its key shortcuts.
            if (id == android.R.id.selectAll) r.event("K", 29 /* A */, 2);
            else if (id == android.R.id.cut) r.event("K", 52 /* X */, 2);
            else if (id == android.R.id.copy) r.event("K", 31 /* C */, 2);
            else if (id == android.R.id.paste) r.event("K", 50 /* V */, 2);
            else return false;
            return true;
        }

        @Override
        public boolean sendKeyEvent(KeyEvent ev) {
            if (ev.getAction() != KeyEvent.ACTION_DOWN) return true;
            int code = ev.getKeyCode();
            Editable m = r.mirror;
            int s = Selection.getSelectionStart(m), e = Selection.getSelectionEnd(m);
            if (code == KeyEvent.KEYCODE_DEL || code == KeyEvent.KEYCODE_FORWARD_DEL) {
                if (s != e) {
                    m.delete(Math.min(s, e), Math.max(s, e));
                } else if (code == KeyEvent.KEYCODE_DEL && s > 0) {
                    int from = s - 1;
                    if (from > 0 && Character.isLowSurrogate(m.charAt(from)) && Character.isHighSurrogate(m.charAt(from - 1))) from--;
                    m.delete(from, s);
                } else if (code == KeyEvent.KEYCODE_FORWARD_DEL && s < m.length()) {
                    int to = s + 1;
                    if (to < m.length() && Character.isHighSurrogate(m.charAt(s)) && Character.isLowSurrogate(m.charAt(to))) to++;
                    m.delete(s, to);
                }
                return done(true);
            }
            int meta = (ev.isShiftPressed() ? 1 : 0) | (ev.isCtrlPressed() ? 2 : 0) | (ev.isAltPressed() ? 4 : 0);
            int uc = ev.getUnicodeChar();
            if (code != KeyEvent.KEYCODE_ENTER && uc >= 32 && !ev.isCtrlPressed()) {
                // A character key (the hardware keyboard on the IME path, or a key the keyboard sends as an event).
                m.replace(Math.min(s, e), Math.max(s, e), new String(Character.toChars(uc)));
                return done(true);
            }
            r.event("K", code, meta);
            return true;
        }
    }
}
