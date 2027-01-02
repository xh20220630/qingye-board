package cn.qingye.cast

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.Typeface

private fun gray(y: Int) = Color.rgb(y, y, y)

// 同一构图分别按 640×360 和实际像素光栅化，供接收端对照。顶部留给独立的原生标签。
internal fun drawDetail(c: Canvas, width: Int, height: Int, p: Paint) {
    val w = width.toFloat()
    val h = height.toFloat()
    p.reset()
    p.isAntiAlias = true
    p.color = gray(234)
    c.drawRect(0f, 0f, w, h, p)
    p.color = gray(30)
    p.typeface = Typeface.DEFAULT_BOLD
    p.textSize = h * .082f
    c.drawText("青野  /  QINGYE    0123456789", .04f*w, .23f*h, p)
    p.typeface = Typeface.DEFAULT
    p.textSize = h * .043f
    c.drawText("线条与笔画   AaBb  Il1  O0   亮部边缘是否出现白圈？", .04f*w, .31f*h, p)
    val cx = w * .806f
    val cy = h * .39f
    val radius = .258f * h
    for (i in 0 until 60) {
        c.drawArc(cx-radius, cy-radius, cx+radius, cy+radius, i*6f, 3f, true, p)
    }
    c.save()
    c.clipRect(.04f*w, .366f*h, .618f*w, .64f*h)
    p.color = gray(201)
    c.drawRect(0f, 0f, w, h, p)
    c.rotate(5f, .23f*w, .5f*h)
    p.color = gray(39)
    c.drawRect(.23f*w, .26f*h, .46f*w, .82f*h, p)
    p.color = Color.rgb(17, 137, 127)
    c.drawRect(.48f*w, .26f*h, .58f*w, .82f*h, p)
    c.restore()
    p.color = gray(32)
    p.textSize = .042f*h
    p.isAntiAlias = false
    for (i in 0..3) {
        val stripe = 1 shl i
        val x = (width * (.04 + i*.235)).toInt()
        val end = x + (width*.21).toInt()
        val top = (height*.698).toInt()
        val bottom = (height*.87).toInt()
        for (col in x until end step 2*stripe) {
            c.drawRect(col.toFloat(), top.toFloat(), minOf(col+stripe,end).toFloat(), bottom.toFloat(), p)
        }
        p.isAntiAlias = true
        c.drawText("$stripe px", x.toFloat(), .948f*h, p)
        p.isAntiAlias = false
    }
    p.isAntiAlias = true
}

internal fun drawColors(c: Canvas, width: Int, height: Int, p: Paint) {
    val w = width.toFloat()
    val h = height.toFloat()
    val top = (height * 45 / 100).toFloat()
    val middle = (height * 60 / 100).toFloat()
    val bottom = (height * 75 / 100).toFloat()
    val colors = intArrayOf(0xbfbfbf, 0xbfbf00, 0x00bfbf, 0x00bf00, 0xbf00bf, 0xbf0000, 0x0000bf, 0)
    p.reset()
    for ((i, rgb) in colors.withIndex()) {
        p.color = Color.BLACK or rgb
        c.drawRect((i*width/8).toFloat(), 0f, ((i+1)*width/8).toFloat(), top, p)
    }
    for (i in 0..15) {
        p.color = gray(i*17)
        c.drawRect((i*width/16).toFloat(), top, ((i+1)*width/16).toFloat(), middle, p)
    }
    p.shader = LinearGradient(0f, 0f, w, 0f, Color.BLACK, Color.WHITE, Shader.TileMode.CLAMP)
    c.drawRect(0f, middle, w, bottom, p)
    p.shader = null
    p.textSize = h*.048f
    p.textAlign = Paint.Align.CENTER
    p.isAntiAlias = true
    val levels = intArrayOf(0, 4, 8, 12, 16, 32, 223, 235, 243, 247, 251, 255)
    for ((i, y) in levels.withIndex()) {
        p.color = gray(y)
        c.drawRect((i*width/12).toFloat(), bottom, ((i+1)*width/12).toFloat(), h, p)
        p.color = if (y < 128) Color.WHITE else Color.BLACK
        c.drawText(y.toString(), (i+.5f)*w/12, .923f*h, p)
    }
    p.textAlign = Paint.Align.LEFT
}
