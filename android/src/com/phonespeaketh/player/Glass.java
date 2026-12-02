package com.phonespeaketh.player;

import android.animation.ValueAnimator;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorFilter;
import android.graphics.LinearGradient;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.RadialGradient;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.GradientDrawable;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Dark glass look (same palette and sizes as the desktop app's style.rs). */
final class Glass {
    static final int TEXT = 0xFFF2F2F2, INACTIVE = 0xFFCFCFCF, DIM = 0xFF9A9A9A, FAINT = 0xFF5C5C5C;
    static final int ACCENT = 0xFFE5322D, OK = 0xFF3CCF6E, WARN = 0xFFF0A640;

    enum Icon { SERVER, MONITOR, PHONE, LINK, CLOCK, BUFFER, WAVE, WARNING, BOOST, COMPRESS, USER, INFO, INFINITY, POWER, SPEAKER }

    private Glass() {}

    static float dp(Context c, float v) {
        return TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, c.getResources().getDisplayMetrics());
    }

    static int white(float a) {
        return Color.argb(Math.round(a * 255), 255, 255, 255);
    }

    static int lerp(int a, int b, float t) {
        int ar = Color.alpha(a), rr = Color.red(a), gr = Color.green(a), br = Color.blue(a);
        return Color.argb(Math.round(ar + (Color.alpha(b) - ar) * t), Math.round(rr + (Color.red(b) - rr) * t),
                Math.round(gr + (Color.green(b) - gr) * t), Math.round(br + (Color.blue(b) - br) * t));
    }

    /** Diagonal grey gradient with a soft white glow in the top-left corner. */
    static final class Background extends Drawable {
        private final Paint base = new Paint(), glow = new Paint();

        @Override
        protected void onBoundsChange(Rect b) {
            float w = b.width(), h = b.height();
            double a = Math.toRadians(165);
            float dx = (float) Math.sin(a), dy = (float) -Math.cos(a);
            float len = Math.abs(w * dx) + Math.abs(h * dy);
            float cx = w / 2, cy = h / 2;
            base.setShader(new LinearGradient(cx - dx * len / 2, cy - dy * len / 2, cx + dx * len / 2, cy + dy * len / 2,
                    new int[]{0xFF3B3B3B, 0xFF202020, 0xFF141414}, new float[]{0f, 0.4f, 1f}, Shader.TileMode.CLAMP));
            float rx = 1.2f * w;
            RadialGradient rg = new RadialGradient(0.15f * w, 0, rx, new int[]{white(0.14f), 0x00FFFFFF},
                    new float[]{0f, 0.6f}, Shader.TileMode.CLAMP);
            Matrix m = new Matrix();
            m.setScale(1f, (0.6f * h) / rx, 0.15f * w, 0);
            rg.setLocalMatrix(m);
            glow.setShader(rg);
        }

        @Override
        public void draw(Canvas c) {
            c.drawRect(getBounds(), base);
            c.drawRect(getBounds(), glow);
        }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter cf) {}
        @Override public int getOpacity() { return PixelFormat.OPAQUE; }
    }

    static Paint stroke(Context c, int color) {
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setStyle(Paint.Style.STROKE);
        p.setStrokeWidth(dp(c, 1.5f));
        p.setStrokeCap(Paint.Cap.ROUND);
        p.setStrokeJoin(Paint.Join.ROUND);
        p.setColor(color);
        return p;
    }

    /** 18dp line icons, drawn in a -9..9 unit box around (cx, cy). */
    static void icon(Canvas c, Context ctx, Icon i, float cx, float cy, int color) {
        Paint p = stroke(ctx, color);
        Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
        fill.setColor(color);
        float u = dp(ctx, 1);
        Path path = new Path();
        switch (i) {
            case SERVER:
                c.drawCircle(cx, cy, 1.8f * u, fill);
                arc(c, cx, cy, 4.5f * u, -45, 90, p);
                arc(c, cx, cy, 4.5f * u, 135, 90, p);
                arc(c, cx, cy, 7.5f * u, -45, 90, p);
                arc(c, cx, cy, 7.5f * u, 135, 90, p);
                break;
            case MONITOR:
                c.drawRoundRect(new RectF(cx - 8 * u, cy - 6 * u, cx + 8 * u, cy + 4 * u), 1.5f * u, 1.5f * u, p);
                c.drawLine(cx, cy + 4 * u, cx, cy + 7 * u, p);
                c.drawLine(cx - 4 * u, cy + 7 * u, cx + 4 * u, cy + 7 * u, p);
                break;
            case PHONE:
                c.drawRoundRect(new RectF(cx - 4.5f * u, cy - 8 * u, cx + 4.5f * u, cy + 8 * u), 2 * u, 2 * u, p);
                c.drawLine(cx - u, cy + 5.5f * u, cx + u, cy + 5.5f * u, p);
                break;
            case LINK:
                c.drawRoundRect(new RectF(cx - 7 * u, cy - 2.5f * u, cx + u, cy + 2.5f * u), 2.5f * u, 2.5f * u, p);
                c.drawRoundRect(new RectF(cx - u, cy - 2.5f * u, cx + 7 * u, cy + 2.5f * u), 2.5f * u, 2.5f * u, p);
                break;
            case CLOCK:
                c.drawCircle(cx, cy, 7 * u, p);
                path.moveTo(cx, cy - 4 * u);
                path.lineTo(cx, cy);
                path.lineTo(cx + 3 * u, cy + 2 * u);
                c.drawPath(path, p);
                break;
            case BUFFER:
                for (int k = 0; k < 4; k++) {
                    float x = cx + (-6 + k * 4) * u;
                    c.drawLine(x, cy + 6 * u, x, cy + (6 - 3 * (k + 1)) * u, p);
                }
                break;
            case WAVE:
                arc(c, cx, cy, 4.5f * u, -45, 90, p);
                arc(c, cx, cy, 4.5f * u, 135, 90, p);
                c.drawCircle(cx, cy, 1.8f * u, fill);
                break;
            case WARNING:
                path.moveTo(cx, cy - 7 * u);
                path.lineTo(cx + 7.5f * u, cy + 6.5f * u);
                path.lineTo(cx - 7.5f * u, cy + 6.5f * u);
                path.close();
                c.drawPath(path, p);
                c.drawLine(cx, cy - 2.5f * u, cx, cy + 1.5f * u, p);
                c.drawCircle(cx, cy + 4 * u, 0.9f * u, fill);
                break;
            case BOOST:
                path.moveTo(cx - 7 * u, cy + 6 * u);
                path.lineTo(cx + 7 * u, cy + 6 * u);
                path.lineTo(cx + 7 * u, cy - 6 * u);
                path.close();
                c.drawPath(path, p);
                break;
            case COMPRESS:
                path.moveTo(cx - 6 * u, cy - 7 * u);
                path.lineTo(cx, cy - 2 * u);
                path.lineTo(cx + 6 * u, cy - 7 * u);
                path.moveTo(cx - 6 * u, cy + 7 * u);
                path.lineTo(cx, cy + 2 * u);
                path.lineTo(cx + 6 * u, cy + 7 * u);
                c.drawPath(path, p);
                break;
            case USER:
                c.drawCircle(cx, cy - 3 * u, 3.5f * u, p);
                arc(c, cx, cy + 8 * u, 7 * u, 200, 140, p);
                break;
            case INFO:
                c.drawCircle(cx, cy, 7 * u, p);
                c.drawLine(cx, cy - 0.5f * u, cx, cy + 4 * u, p);
                c.drawCircle(cx, cy - 3.5f * u, u, fill);
                break;
            case INFINITY:
                c.drawCircle(cx - 3.5f * u, cy, 3.5f * u, p);
                c.drawCircle(cx + 3.5f * u, cy, 3.5f * u, p);
                break;
            case POWER:
                arc(c, cx, cy, 6.5f * u, -54, 288, p);
                c.drawLine(cx, cy - 8 * u, cx, cy - 1.5f * u, p);
                break;
            case SPEAKER:
            default:
                path.moveTo(cx - 7 * u, cy - 2.5f * u);
                path.lineTo(cx - 4 * u, cy - 2.5f * u);
                path.lineTo(cx, cy - 6 * u);
                path.lineTo(cx, cy + 6 * u);
                path.lineTo(cx - 4 * u, cy + 2.5f * u);
                path.lineTo(cx - 7 * u, cy + 2.5f * u);
                path.close();
                c.drawPath(path, p);
                arc(c, cx + 0.5f * u, cy, 3.5f * u, -54, 108, p);
                arc(c, cx + 0.5f * u, cy, 6.5f * u, -54, 108, p);
                break;
        }
    }

    private static void arc(Canvas c, float cx, float cy, float r, float start, float sweep, Paint p) {
        c.drawArc(new RectF(cx - r, cy - r, cx + r, cy + r), start, sweep, false, p);
    }

    static void dot(Canvas c, float cx, float cy, float r, int color) {
        Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
        p.setColor(color);
        p.setAlpha(26);
        c.drawCircle(cx, cy, r * 2, p);
        p.setAlpha(46);
        c.drawCircle(cx, cy, r * 1.5f, p);
        p.setAlpha(255);
        c.drawCircle(cx, cy, r, p);
    }

    // -----------------------------------------------------------------------------------------

    static TextView label(Context c, String text) {
        TextView t = new TextView(c);
        t.setText(text.toUpperCase());
        t.setTextSize(11);
        t.setLetterSpacing(0.08f);
        t.setTextColor(DIM);
        t.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        int pad = (int) dp(c, 18);
        t.setPadding(pad, (int) dp(c, 16), pad, (int) dp(c, 6));
        return t;
    }

    /** A 1px line fading out at both ends, inset 18dp. */
    static View divider(Context c) {
        View v = new View(c) {
            final Paint p = new Paint();

            @Override
            protected void onDraw(Canvas cv) {
                float inset = dp(c, 18);
                float w = getWidth() - 2 * inset;
                if (w <= 0) return;
                int line = white(0.22f);
                p.setShader(new LinearGradient(inset, 0, inset + w, 0, new int[]{0, line, line, 0},
                        new float[]{0, 0.15f, 0.85f, 1}, Shader.TileMode.CLAMP));
                float y = getHeight() / 2f;
                cv.drawRect(inset, y, inset + w, y + Math.max(1, dp(c, 0.7f)), p);
            }
        };
        v.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, (int) dp(c, 13)));
        return v;
    }

    static TextView chip(Context c, String text, boolean active) {
        TextView t = new TextView(c);
        t.setText(text);
        t.setTextSize(13);
        t.setTypeface(Typeface.create("sans-serif", Typeface.BOLD));
        t.setTextColor(active ? TEXT : INACTIVE);
        t.setGravity(Gravity.CENTER);
        int ph = (int) dp(c, 10);
        t.setPadding(ph, 0, ph, 0);
        t.setMinHeight((int) dp(c, 26));
        t.setMinimumHeight((int) dp(c, 26));
        GradientDrawable g = new GradientDrawable();
        g.setCornerRadius(dp(c, 6));
        g.setColor(active ? ACCENT : white(0.05f));
        g.setStroke((int) Math.max(1, dp(c, 1)), active ? ACCENT : white(0.2f));
        t.setBackground(g);
        t.setFocusable(true);
        t.setClickable(true);
        return t;
    }

    // -----------------------------------------------------------------------------------------

    /** A 44dp row: icon, label, and something on the right (text, dot, toggle or chevron). */
    static final class Row extends View {
        enum Right { NONE, TEXT, DOT, DOT_TEXT, TOGGLE, CHEVRON }

        Icon icon;
        String label;
        String rightText;
        int dotColor = OK;
        int labelColor = INACTIVE;
        boolean active;
        Right right = Right.NONE;
        private boolean on;
        private float knob; // 0..1 toggle position
        private ValueAnimator anim;
        private boolean pressed;
        private final Paint text = new Paint(Paint.ANTI_ALIAS_FLAG);

        Row(Context c, Icon icon, String label) {
            super(c);
            this.icon = icon;
            this.label = label;
            setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, (int) dp(c, 44)));
            setFocusable(false);
        }

        Row tip(String t) {
            setTooltipText(t);
            setContentDescription(label + ". " + t);
            return this;
        }

        Row onClick(View.OnClickListener l) {
            setOnClickListener(l);
            setFocusable(true);
            return this;
        }

        Row text(String t) {
            right = Right.TEXT;
            rightText = t;
            invalidate();
            return this;
        }

        Row dot(int color, String t) {
            right = t == null ? Right.DOT : Right.DOT_TEXT;
            dotColor = color;
            rightText = t;
            invalidate();
            return this;
        }

        Row chevron() {
            right = Right.CHEVRON;
            return this;
        }

        Row color(int c) {
            labelColor = c;
            return this;
        }

        Row active(boolean a) {
            active = a;
            return this;
        }

        /** Toggle on the right. Only changes made by the person animate. */
        Row toggle(boolean value) {
            right = Right.TOGGLE;
            on = value;
            knob = value ? 1 : 0;
            return this;
        }

        void setOn(boolean value) {
            if (value == on) return;
            on = value;
            if (anim != null) anim.cancel();
            anim = ValueAnimator.ofFloat(knob, value ? 1 : 0).setDuration(140);
            anim.addUpdateListener(a -> {
                knob = (float) a.getAnimatedValue();
                invalidate();
            });
            anim.start();
        }

        boolean isOn() {
            return on;
        }

        @Override
        public boolean onTouchEvent(MotionEvent e) {
            if (!isClickable()) return false;
            if (e.getAction() == MotionEvent.ACTION_DOWN) {
                pressed = true;
                invalidate();
            } else if (e.getAction() == MotionEvent.ACTION_UP || e.getAction() == MotionEvent.ACTION_CANCEL) {
                pressed = false;
                invalidate();
            }
            return super.onTouchEvent(e);
        }

        @Override
        protected void onDraw(Canvas c) {
            Context ctx = getContext();
            float w = getWidth(), h = getHeight(), cy = h / 2, pad = dp(ctx, 18);
            if (pressed || isFocused()) {
                Paint bg = new Paint();
                bg.setColor(white(isFocused() && !pressed ? 0.06f : 0.04f));
                c.drawRect(0, 0, w, h, bg);
            }
            if (active) {
                Paint bar = new Paint(Paint.ANTI_ALIAS_FLAG);
                bar.setColor(ACCENT);
                c.drawRoundRect(new RectF(-dp(ctx, 3), dp(ctx, 12), dp(ctx, 3), h - dp(ctx, 12)), dp(ctx, 2), dp(ctx, 2), bar);
            }
            int fg = active || pressed ? TEXT : labelColor;
            float x = pad;
            if (icon != null) {
                Glass.icon(c, ctx, icon, x + dp(ctx, 9), cy, fg);
                x += dp(ctx, 18 + 14);
            }
            float rightEdge = w - pad;
            text.setTypeface(Typeface.DEFAULT);
            text.setTextSize(dp(ctx, 12.5f));
            text.setColor(DIM);
            switch (right) {
                case TEXT:
                    rightEdge = drawRight(c, rightText, rightEdge, cy);
                    break;
                case DOT:
                    Glass.dot(c, rightEdge - dp(ctx, 4), cy, dp(ctx, 3), dotColor);
                    rightEdge -= dp(ctx, 16);
                    break;
                case DOT_TEXT:
                    Glass.dot(c, rightEdge - dp(ctx, 4), cy, dp(ctx, 3), dotColor);
                    rightEdge = drawRight(c, rightText, rightEdge - dp(ctx, 16), cy);
                    break;
                case TOGGLE: {
                    float tw = dp(ctx, 26), th = dp(ctx, 14);
                    Paint tp = new Paint(Paint.ANTI_ALIAS_FLAG);
                    tp.setColor(lerp(white(0.15f), ACCENT, knob));
                    RectF tr = new RectF(rightEdge - tw, cy - th / 2, rightEdge, cy + th / 2);
                    c.drawRoundRect(tr, th / 2, th / 2, tp);
                    tp.setColor(lerp(INACTIVE, Color.WHITE, knob));
                    float kx = tr.left + th / 2 + (tw - th) * knob;
                    c.drawCircle(kx, cy, dp(ctx, 5), tp);
                    rightEdge -= tw + dp(ctx, 10);
                    break;
                }
                case CHEVRON: {
                    Paint p = stroke(ctx, DIM);
                    Path path = new Path();
                    float u = dp(ctx, 1);
                    path.moveTo(rightEdge - 7 * u, cy - 4.5f * u);
                    path.lineTo(rightEdge - 2.5f * u, cy);
                    path.lineTo(rightEdge - 7 * u, cy + 4.5f * u);
                    c.drawPath(path, p);
                    rightEdge -= dp(ctx, 16);
                    break;
                }
                default:
                    break;
            }
            text.setTextSize(dp(ctx, 14));
            text.setTypeface(active ? Typeface.create("sans-serif", Typeface.BOLD) : Typeface.DEFAULT);
            text.setColor(fg);
            float max = rightEdge - x;
            String l = TextUtils.ellipsize(label, new android.text.TextPaint(text), Math.max(0, max), TextUtils.TruncateAt.END).toString();
            Paint.FontMetrics fm = text.getFontMetrics();
            c.drawText(l, x, cy - (fm.ascent + fm.descent) / 2, text);
        }

        private float drawRight(Canvas c, String t, float right, float cy) {
            if (t == null) return right;
            float tw = text.measureText(t);
            Paint.FontMetrics fm = text.getFontMetrics();
            c.drawText(t, right - tw, cy - (fm.ascent + fm.descent) / 2, text);
            return right - tw - dp(getContext(), 10);
        }
    }

    // -----------------------------------------------------------------------------------------

    interface OnValue {
        void changed(int value);
    }

    /** Row with a thin slider: red fill, white knob, value on the right. */
    static final class Slider extends View {
        final Icon icon;
        final String label, unit;
        final int min, max, step;
        int value;
        OnValue listener;
        private boolean dragging;
        private final Paint text = new Paint(Paint.ANTI_ALIAS_FLAG);

        Slider(Context c, Icon icon, String label, int min, int max, int step, int value, String unit) {
            super(c);
            this.icon = icon;
            this.label = label;
            this.min = min;
            this.max = max;
            this.step = step;
            this.value = value;
            this.unit = unit;
            setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, (int) dp(c, 48)));
            setFocusable(true);
        }

        private RectF track() {
            float pad = dp(getContext(), 18);
            float right = getWidth() - pad - dp(getContext(), 64);
            float w = Math.max(dp(getContext(), 90), Math.min(dp(getContext(), 200), getWidth() * 0.38f));
            return new RectF(right - w, 0, right, getHeight());
        }

        @Override
        public boolean onTouchEvent(MotionEvent e) {
            RectF t = track();
            if (e.getAction() == MotionEvent.ACTION_DOWN) {
                if (e.getX() < t.left - dp(getContext(), 16)) return false;
                dragging = true;
                getParent().requestDisallowInterceptTouchEvent(true);
            }
            if (!dragging) return false;
            float f = Math.max(0, Math.min(1, (e.getX() - t.left) / t.width()));
            int v = Math.round((min + f * (max - min)) / (float) step) * step;
            v = Math.max(min, Math.min(max, v));
            if (v != value) {
                value = v;
                if (listener != null) listener.changed(v);
                invalidate();
            }
            if (e.getAction() == MotionEvent.ACTION_UP || e.getAction() == MotionEvent.ACTION_CANCEL) {
                dragging = false;
                invalidate();
            }
            return true;
        }

        void set(int v) {
            value = v;
            invalidate();
        }

        @Override
        protected void onDraw(Canvas c) {
            Context ctx = getContext();
            float cy = getHeight() / 2f, pad = dp(ctx, 18);
            Glass.icon(c, ctx, icon, pad + dp(ctx, 9), cy, INACTIVE);
            text.setTextSize(dp(ctx, 14));
            text.setColor(INACTIVE);
            Paint.FontMetrics fm = text.getFontMetrics();
            c.drawText(label, pad + dp(ctx, 32), cy - (fm.ascent + fm.descent) / 2, text);
            String v = (unit.equals("dB") ? "+" : "") + value + " " + unit;
            text.setTextSize(dp(ctx, 12.5f));
            text.setColor(DIM);
            fm = text.getFontMetrics();
            c.drawText(v, getWidth() - pad - text.measureText(v), cy - (fm.ascent + fm.descent) / 2, text);
            RectF t = track();
            float f = (value - min) / (float) (max - min);
            float kx = t.left + f * t.width();
            Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
            p.setStrokeWidth(dp(ctx, 2));
            p.setStrokeCap(Paint.Cap.ROUND);
            p.setColor(white(0.15f));
            c.drawLine(t.left, cy, t.right, cy, p);
            p.setColor(ACCENT);
            c.drawLine(t.left, cy, kx, cy, p);
            p.setColor(Color.WHITE);
            c.drawCircle(kx, cy, dp(ctx, dragging ? 7 : 6), p);
        }
    }

    /** 30dp round icon button (power). */
    static final class RoundButton extends View {
        final Icon icon;
        boolean active;

        RoundButton(Context c, Icon icon) {
            super(c);
            this.icon = icon;
            int s = (int) dp(c, 40);
            setLayoutParams(new LinearLayout.LayoutParams(s, s));
            setFocusable(true);
            setClickable(true);
        }

        @Override
        protected void onDraw(Canvas c) {
            Context ctx = getContext();
            float cx = getWidth() / 2f, cy = getHeight() / 2f;
            Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);
            if (active) {
                p.setColor(white(0.05f));
                c.drawCircle(cx, cy, dp(ctx, 19), p);
            }
            p.setStyle(Paint.Style.STROKE);
            p.setStrokeWidth(Math.max(1, dp(ctx, 1)));
            p.setColor(active ? white(0.55f) : white(0.18f));
            c.drawCircle(cx, cy, dp(ctx, 15), p);
            Glass.icon(c, ctx, icon, cx, cy, active ? Color.WHITE : DIM);
        }
    }
}
