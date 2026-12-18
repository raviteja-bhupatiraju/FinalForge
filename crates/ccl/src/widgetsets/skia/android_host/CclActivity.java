package dev.finalforge.ccl;

import android.app.NativeActivity;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.view.DisplayCutout;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * The Java half of CCL's Android host: a NativeActivity that draws edge to edge, tells the native side
 * where the system bars are, colors their icons, and runs the Storage Access Framework pickers.
 * Everything the native side calls is thread safe (it runs on the native thread); the view work is posted
 * to the UI thread.  Without this class CCL still runs in a plain NativeActivity, inside the system bars.
 */
public class CclActivity extends NativeActivity {
    private static final int PICK = 0x5243;
    private final Object lock = new Object();
    private String[] pickResult;
    private boolean pickDone = true;

    @Override
    protected void onCreate(Bundle state) {
        Window w = getWindow();
        if (Build.VERSION.SDK_INT >= 30) {
            w.setDecorFitsSystemWindows(false);
        } else {
            w.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
        w.addFlags(WindowManager.LayoutParams.FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS);
        w.setStatusBarColor(0);
        w.setNavigationBarColor(0);
        if (Build.VERSION.SDK_INT >= 29) {
            w.setNavigationBarContrastEnforced(false);
            w.setStatusBarContrastEnforced(false);
        }
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams lp = w.getAttributes();
            lp.layoutInDisplayCutoutMode = Build.VERSION.SDK_INT >= 30
                ? WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                : WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            w.setAttributes(lp);
        }
        super.onCreate(state);
    }

    /** {left, top, right, bottom, ime} in pixels: the system bars and the display cutout, and the soft keyboard's height; null before the window is attached. */
    public int[] insets() {
        View d = getWindow().getDecorView();
        WindowInsets wi = d.getRootWindowInsets();
        if (wi == null) return null;
        int l = wi.getStableInsetLeft(), t = wi.getStableInsetTop(), r = wi.getStableInsetRight(), b = wi.getStableInsetBottom();
        if (Build.VERSION.SDK_INT >= 28) {
            DisplayCutout dc = wi.getDisplayCutout();
            if (dc != null) {
                l = Math.max(l, dc.getSafeInsetLeft());
                t = Math.max(t, dc.getSafeInsetTop());
                r = Math.max(r, dc.getSafeInsetRight());
                b = Math.max(b, dc.getSafeInsetBottom());
            }
        }
        int ime;
        if (Build.VERSION.SDK_INT >= 30) {
            ime = wi.isVisible(WindowInsets.Type.ime()) ? wi.getInsets(WindowInsets.Type.ime()).bottom : 0;
        } else {
            ime = Math.max(0, wi.getSystemWindowInsetBottom() - wi.getStableInsetBottom());
        }
        return new int[] { l, t, r, b, ime };
    }

    /** Dark icons on the status bar and on the navigation bar (for light content behind them). */
    public void setBarIcons(final boolean darkStatus, final boolean darkNav) {
        runOnUiThread(new Runnable() {
            public void run() {
                Window w = getWindow();
                if (Build.VERSION.SDK_INT >= 30) {
                    WindowInsetsController c = w.getInsetsController();
                    if (c != null) {
                        c.setSystemBarsAppearance(darkStatus ? WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS : 0, WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS);
                        c.setSystemBarsAppearance(darkNav ? WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS : 0, WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS);
                    }
                } else {
                    View d = w.getDecorView();
                    int f = d.getSystemUiVisibility();
                    f = darkStatus ? (f | View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR) : (f & ~View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);
                    if (Build.VERSION.SDK_INT >= 26) {
                        f = darkNav ? (f | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR) : (f & ~View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
                    }
                    d.setSystemUiVisibility(f);
                }
            }
        });
    }

    /** The color behind the first frame (and under a surface that is being recreated). */
    public void setBackdrop(final int argb) {
        runOnUiThread(new Runnable() {
            public void run() {
                getWindow().getDecorView().setBackgroundColor(argb);
            }
        });
    }

    /**
     * Starts the system picker.  mode: 0 open a document, 1 create a document, 2 open a folder.
     * Poll {@link #pickState()}.
     */
    public void startPick(final int mode, final String mime, final String name, final boolean multiple) {
        synchronized (lock) {
            pickDone = false;
            pickResult = null;
        }
        runOnUiThread(new Runnable() {
            public void run() {
                Intent i;
                if (mode == 2) {
                    i = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
                } else if (mode == 1) {
                    i = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                    i.addCategory(Intent.CATEGORY_OPENABLE);
                    i.setType(mime == null || mime.isEmpty() ? "*/*" : mime);
                    if (name != null && !name.isEmpty()) i.putExtra(Intent.EXTRA_TITLE, name);
                } else {
                    i = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                    i.addCategory(Intent.CATEGORY_OPENABLE);
                    i.setType(mime == null || mime.isEmpty() ? "*/*" : mime);
                    if (multiple) i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                }
                try {
                    startActivityForResult(i, PICK);
                } catch (Exception e) {
                    finishPick(null);
                }
            }
        });
    }

    private void finishPick(String[] uris) {
        synchronized (lock) {
            pickResult = uris;
            pickDone = true;
        }
    }

    /** null while the picker is open; an empty array when it was canceled; else the chosen URIs. */
    public String[] pickState() {
        synchronized (lock) {
            if (!pickDone) return null;
            return pickResult == null ? new String[0] : pickResult;
        }
    }

    @Override
    protected void onActivityResult(int code, int result, Intent data) {
        if (code != PICK) {
            super.onActivityResult(code, result, data);
            return;
        }
        if (result != RESULT_OK || data == null) {
            finishPick(null);
            return;
        }
        if (data.getClipData() != null && data.getClipData().getItemCount() > 0) {
            int n = data.getClipData().getItemCount();
            String[] u = new String[n];
            for (int k = 0; k < n; k++) u[k] = data.getClipData().getItemAt(k).getUri().toString();
            finishPick(u);
        } else if (data.getData() != null) {
            Uri uri = data.getData();
            try {
                getContentResolver().takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
            } catch (Exception e) {
                // Not every provider offers it.
            }
            finishPick(new String[] { uri.toString() });
        } else {
            finishPick(null);
        }
    }

    /** The display name of a content URI. */
    public String displayName(String uri) {
        Cursor c = null;
        try {
            c = getContentResolver().query(Uri.parse(uri), new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null);
            if (c != null && c.moveToFirst()) return c.getString(0);
        } catch (Exception e) {
            // fall through
        } finally {
            if (c != null) c.close();
        }
        String p = Uri.parse(uri).getLastPathSegment();
        return p == null ? "file" : p;
    }

    /** Copies the content behind a URI into a file; whether it worked. */
    public boolean copyFromUri(String uri, String path) {
        try (InputStream in = getContentResolver().openInputStream(Uri.parse(uri)); OutputStream out = new FileOutputStream(path)) {
            if (in == null) return false;
            byte[] buf = new byte[65536];
            int n;
            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
            return true;
        } catch (Exception e) {
            return false;
        }
    }

    /** Writes a file into the content behind a URI (truncating it); whether it worked. */
    public boolean copyToUri(String path, String uri) {
        try (InputStream in = new FileInputStream(path); OutputStream out = getContentResolver().openOutputStream(Uri.parse(uri), "wt")) {
            if (out == null) return false;
            byte[] buf = new byte[65536];
            int n;
            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
            return true;
        } catch (Exception e) {
            return false;
        }
    }

    /** Opens a web page or other link in the system's viewer. */
    public void openUrl(final String url) {
        runOnUiThread(new Runnable() {
            public void run() {
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
                } catch (Exception e) {
                    // nothing handles it
                }
            }
        });
    }

    /** Shares text through the system's share sheet. */
    public void shareText(final String text) {
        runOnUiThread(new Runnable() {
            public void run() {
                Intent i = new Intent(Intent.ACTION_SEND);
                i.setType("text/plain");
                i.putExtra(Intent.EXTRA_TEXT, text);
                try {
                    startActivity(Intent.createChooser(i, null));
                } catch (Exception e) {
                    // none
                }
            }
        });
    }
}
