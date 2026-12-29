package net.icewing.preview;

import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.StateListDrawable;
import android.text.Editable;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.HapticFeedbackConstants;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.Space;
import android.widget.Toast;

import java.util.Locale;
import java.util.function.Consumer;

/** In-game English keyboard. Only this overlay changes size, never the WebView. */
final class GameKeyboard extends FrameLayout {
    private static final int PANEL = 0xff0c1625, KEY = 0xff18314b, TOOL = 0xff112439;
    private static final int WHITE = 0xfff0f7ff, BLUE = 0xff74d8ff, AMBER = 0xffffbc45;
    private static final String[][] PAGES = {
        {"qwertyuiop", "asdfghjkl", "zxcvbnm"},
        {"1234567890", "@#%&-+()/=", "!?\"':;_"},
        {"[]{}<>\\|~\u0060", "_^$*€£¥§°•", "+-=÷×:/"}
    };

    private final EditText field;
    private final LinearLayout panel, rows;
    private final Button switchIme;
    private boolean system, shift, caps;
    private int page;
    private long lastShift;

    GameKeyboard(Context context, String value, Consumer<String> finish) {
        super(context);
        setBackgroundColor(0x9c020710);
        setClickable(true);
        setImportantForAutofill(IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        setImportantForContentCapture(IMPORTANT_FOR_CONTENT_CAPTURE_NO_EXCLUDE_DESCENDANTS);
        panel = new LinearLayout(context) {
            @Override protected void onMeasure(int width, int height) {
                int w = Math.min(MeasureSpec.getSize(width), dp(720));
                int h = Math.min(MeasureSpec.getSize(height), dp(system ? 144 : 356));
                super.onMeasure(MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY),
                        MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY));
            }
        };
        panel.setOrientation(LinearLayout.VERTICAL);
        panel.setPadding(dp(4), dp(7), dp(4), dp(6));
        panel.setBackground(tile(PANEL, 12, 0xff35536f));
        addView(panel, new LayoutParams(-1, -1, Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL));

        field = new EditText(context);
        field.setShowSoftInputOnFocus(false);
        field.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE
                | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        field.setImeOptions(EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                | EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN);
        field.setPadding(dp(12), dp(5), dp(12), dp(5));
        field.setTextSize(17);
        field.setTextColor(WHITE);
        field.setHighlightColor(0x8841aada);
        field.setBackground(tile(0xff07101f, 7, 0xff589dca));
        field.setContentDescription("Edit game text");
        field.setText(value);
        panel.addView(field, vertical(1.45f));

        LinearLayout tools = new LinearLayout(context);
        panel.addView(tools, vertical(1));
        key(tools, "Cancel", 1, TOOL, () -> finish.accept(null));
        key(tools, "Paste", 1, TOOL, this::paste);
        switchIme = key(tools, "System", 1, TOOL, this::toggleIme);
        key(tools, "Apply", 1, AMBER, () -> finish.accept(field.getText().toString()));

        rows = new LinearLayout(context);
        rows.setOrientation(LinearLayout.VERTICAL);
        panel.addView(rows, vertical(4));
        layoutKeys();
    }

    void focusText() {
        field.requestFocus();
        field.selectAll();
        getWindowInsetsController().hide(WindowInsets.Type.ime());
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private LinearLayout.LayoutParams vertical(float weight) {
        return new LinearLayout.LayoutParams(-1, 0, weight);
    }

    private GradientDrawable tile(int color, int radius, int stroke) {
        GradientDrawable shape = new GradientDrawable();
        shape.setColor(color);
        shape.setCornerRadius(dp(radius));
        shape.setStroke(dp(1), stroke);
        return shape;
    }

    private Button key(LinearLayout row, String label, float width, int color, Runnable action) {
        Button key = new Button(getContext());
        key.setText(label);
        key.setAllCaps(false);
        key.setGravity(Gravity.CENTER);
        key.setSingleLine();
        key.setHorizontallyScrolling(false);
        key.setMinHeight(0);
        key.setMinWidth(0);
        key.setPadding(0, 0, 0, 0);
        key.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        key.setAutoSizeTextTypeUniformWithConfiguration(10, label.length() == 1 ? 21 : 15,
                1, TypedValue.COMPLEX_UNIT_SP);
        key.setStateListAnimator(null);
        key.setTextColor(color == AMBER ? PANEL : color == TOOL ? BLUE : WHITE);
        int edge = color == AMBER ? AMBER : 0xff274765;
        StateListDrawable background = new StateListDrawable();
        background.addState(new int[]{android.R.attr.state_pressed},
                tile(color == AMBER ? 0xffffdc94 : 0xff28617e, 6, BLUE));
        background.addState(new int[0], tile(color, 6, edge));
        key.setBackground(background);
        key.setOnClickListener(v -> {
            v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP);
            action.run();
        });
        LinearLayout.LayoutParams slot = new LinearLayout.LayoutParams(0, -1, width);
        slot.setMargins(dp(2), dp(3), dp(2), dp(2));
        row.addView(key, slot);
        return key;
    }

    private LinearLayout row() {
        LinearLayout row = new LinearLayout(getContext());
        rows.addView(row, vertical(1));
        return row;
    }

    private void letters(LinearLayout row, String text) {
        if (shift || caps) text = text.toUpperCase(Locale.ROOT);
        for (int i = 0; i < text.length(); i++) {
            String letter = text.substring(i, i + 1);
            key(row, letter, 1, KEY, () -> insert(letter));
        }
    }

    private void layoutKeys() {
        rows.removeAllViews();
        String[] keys = PAGES[page];
        letters(row(), keys[0]);
        LinearLayout middle = row();
        if (page == 0) middle.addView(new Space(getContext()), new LinearLayout.LayoutParams(0, 1, .5f));
        letters(middle, keys[1]);
        if (page == 0) middle.addView(new Space(getContext()), new LinearLayout.LayoutParams(0, 1, .5f));
        LinearLayout bottom = row();
        String mode = page == 0 ? (caps ? "Caps" : "Shift") : page == 1 ? "#+=" : "123";
        key(bottom, mode, 1.5f, shift || caps ? AMBER : TOOL, this::changeMode);
        letters(bottom, keys[2]);
        Button delete = key(bottom, "⌫", 1.5f, TOOL, this::erase);
        delete.setContentDescription("Backspace");
        delete.setOnLongClickListener(v -> {
            v.post(new Runnable() {
                @Override public void run() {
                    if (!v.isPressed() || !v.isShown() || !v.hasWindowFocus()) return;
                    erase();
                    v.postDelayed(this, 65);
                }
            });
            return true;
        });
        LinearLayout last = row();
        key(last, page == 0 ? "123" : "ABC", 1.6f, TOOL, () -> {
            page = page == 0 ? 1 : 0;
            shift = caps = false;
            layoutKeys();
        });
        key(last, ",", 1, KEY, () -> insert(","));
        key(last, "Space", 4.5f, KEY, () -> insert(" "));
        key(last, ".", 1, KEY, () -> insert("."));
        key(last, "Enter", 1.9f, TOOL, () -> insert("\n"));
    }

    private void changeMode() {
        long now = android.os.SystemClock.uptimeMillis();
        if (page != 0) page = 3 - page;
        else if (shift && now - lastShift <= ViewConfiguration.getDoubleTapTimeout()) {
            shift = false;
            caps = true;
        } else {
            shift = !shift && !caps;
            caps = false;
        }
        lastShift = now;
        layoutKeys();
    }

    private void insert(String value) {
        Editable text = field.getText();
        int a = field.getSelectionStart(), b = field.getSelectionEnd();
        if (a < 0 || b < 0) a = b = text.length();
        text.replace(Math.min(a, b), Math.max(a, b), value);
        field.setSelection(Math.min(a, b) + value.length());
        if (shift) {
            shift = false;
            layoutKeys();
        }
    }

    private void erase() {
        // Use the platform text editor to handle selections and Unicode deletion.
        field.onKeyDown(KeyEvent.KEYCODE_DEL, new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_DEL));
        field.onKeyUp(KeyEvent.KEYCODE_DEL, new KeyEvent(KeyEvent.ACTION_UP, KeyEvent.KEYCODE_DEL));
    }

    private void paste() {
        ClipboardManager manager = getContext().getSystemService(ClipboardManager.class);
        ClipData data = manager.getPrimaryClip();
        CharSequence value = data == null || data.getItemCount() == 0 ? null : data.getItemAt(0).getText();
        if (value == null || value.length() == 0) {
            Toast.makeText(getContext(), "No text to paste.", Toast.LENGTH_SHORT).show();
        } else {
            insert(value.toString());
        }
    }

    private void toggleIme() {
        system = !system;
        field.setShowSoftInputOnFocus(system);
        field.requestFocus();
        switchIme.setText(system ? "ICE-Wing" : "System");
        rows.setVisibility(system ? View.GONE : View.VISIBLE);
        if (system) getWindowInsetsController().show(WindowInsets.Type.ime());
        else getWindowInsetsController().hide(WindowInsets.Type.ime());
    }
}
