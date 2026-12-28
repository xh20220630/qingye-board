package cn.qingye.cast

import android.app.Activity
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.view.Gravity
import android.view.View
import android.widget.*

internal fun Activity.dp(n: Int) = (n * resources.displayMetrics.density).toInt()

abstract class CastActivity : Activity() {
    protected val dark by lazy {
        (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
            Configuration.UI_MODE_NIGHT_YES
    }
    protected val ink
        get() = if (dark) 0xfff4f6f5.toInt() else 0xff192625.toInt()

    protected val muted
        get() = if (dark) 0xffb1bdbe.toInt() else 0xff556264.toInt()

    protected val green
        get() = if (dark) 0xff6de2ba.toInt() else 0xff087253.toInt()

    protected val warning
        get() = if (dark) 0xffffca8e.toInt() else 0xff97520f.toInt()

    protected val paper
        get() = if (dark) 0xff222628.toInt() else Color.WHITE

    protected val soft
        get() = if (dark) 0xff303638.toInt() else 0xffe8eeed.toInt()

    protected fun text(value: String, sp: Int, color: Int = ink, bold: Boolean = false) =
        TextView(this).apply {
            text = value
            textSize = sp.toFloat()
            setTextColor(color)
            setLineSpacing(dp(4).toFloat(), 1f)
            if (bold) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        }

    protected fun LinearLayout.row(v: View, gap: Int = 12) {
        addView(v, LinearLayout.LayoutParams(-1, -2).apply { topMargin = dp(gap) })
    }

    protected fun rounded(color: Int, radius: Int = 16) =
        GradientDrawable().apply {
            cornerRadius = dp(radius).toFloat()
            setColor(color)
        }

    protected fun group() =
        LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = rounded(paper, 20)
            setPadding(dp(18), dp(16), dp(18), dp(18))
        }

    protected fun line() = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }

    protected fun LinearLayout.expand(v: View) = addView(v, LinearLayout.LayoutParams(0, -2, 1f))

    protected fun symbol(icon: Int, color: Int) =
        getDrawable(icon)?.mutate()?.apply { setTint(color) }

    protected fun iconButton(label: String, icon: Int, fn: () -> Unit) =
        ImageButton(this).apply {
            contentDescription = label
            setImageDrawable(symbol(icon, ink))
            minimumWidth = dp(48)
            minimumHeight = dp(48)
            background = RippleDrawable(ColorStateList.valueOf(0x33888888), null, rounded(ink, 24))
            setOnClickListener { fn() }
        }

    protected fun action(title: String, icon: Int, primary: Boolean = false, fn: () -> Unit): View {
        val color = if (!primary) ink else if (dark) 0xff142120.toInt() else Color.WHITE
        return line().apply {
            gravity = Gravity.CENTER
            minimumHeight = dp(if (primary) 54 else 48)
            isFocusable = true
            contentDescription = title
            setPadding(dp(12), dp(8), dp(12), dp(8))
            background =
                RippleDrawable(
                    ColorStateList.valueOf(0x40888888),
                    rounded(if (primary) ink else soft, 14),
                    null,
                )
            addView(
                text(title, 16, color, true).apply {
                    gravity = Gravity.CENTER
                    compoundDrawablePadding = dp(9)
                    setCompoundDrawablesWithIntrinsicBounds(symbol(icon, color), null, null, null)
                }
            )
            setOnClickListener { fn() }
        }
    }

    protected fun option(title: String, value: String, icon: Int, fn: () -> Unit) =
        line().apply {
            isFocusable = true
            minimumHeight = dp(62)
            setPadding(dp(16), dp(10), dp(12), dp(10))
            background = RippleDrawable(ColorStateList.valueOf(0x24888888), rounded(paper), null)
            addView(
                text(title, 15, ink, true).apply {
                    gravity = Gravity.CENTER_VERTICAL
                    compoundDrawablePadding = dp(10)
                    setCompoundDrawablesWithIntrinsicBounds(symbol(icon, ink), null, null, null)
                }
            )
            expand(
                text(value, 14, muted).apply {
                    gravity = Gravity.END or Gravity.CENTER_VERTICAL
                    setPadding(dp(8), 0, 0, 0)
                    compoundDrawablePadding = dp(6)
                    setCompoundDrawablesWithIntrinsicBounds(
                        null,
                        null,
                        symbol(R.drawable.ic_next, muted),
                        null,
                    )
                }
            )
            setOnClickListener { fn() }
        }
}
