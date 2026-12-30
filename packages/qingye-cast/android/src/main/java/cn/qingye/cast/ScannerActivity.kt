@file:Suppress("DEPRECATION")

package cn.qingye.cast

import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.graphics.ImageFormat
import android.graphics.SurfaceTexture
import android.hardware.Camera
import android.os.Bundle
import android.view.*
import android.widget.*
import com.google.zxing.*
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.*

class ScannerActivity : Activity(), TextureView.SurfaceTextureListener {
    private lateinit var preview: TextureView
    private lateinit var hint: TextView
    private val decoder = Executors.newSingleThreadExecutor()
    private val busy = AtomicBoolean(false)
    private var camera: Camera? = null
    private var ready = false

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        preview = TextureView(this).apply { surfaceTextureListener = this@ScannerActivity }
        hint =
            TextView(this).apply {
                text = "将电脑上的配对二维码放入画面"
                textSize = 17f
                gravity = Gravity.CENTER
                setTextColor(Color.WHITE)
                setBackgroundColor(0xab000000.toInt())
            }
        val back =
            TextView(this).apply {
                text = "返回"
                textSize = 17f
                gravity = Gravity.CENTER_VERTICAL
                setTextColor(Color.WHITE)
                setCompoundDrawablesWithIntrinsicBounds(
                    getDrawable(R.drawable.ic_back)?.apply { setTint(Color.WHITE) },
                    null,
                    null,
                    null,
                )
                setBackgroundColor(0xab000000.toInt())
                setOnClickListener { finish() }
            }
        setContentView(
            FrameLayout(this).apply {
                setBackgroundColor(Color.BLACK)
                addView(preview, FrameLayout.LayoutParams(-1, -1, Gravity.CENTER))
                addView(back, FrameLayout.LayoutParams(-2, -2, Gravity.TOP))
                addView(hint, FrameLayout.LayoutParams(-1, -2, Gravity.BOTTOM))
                setOnApplyWindowInsetsListener { _, insets ->
                    back.setPadding(dp(18), dp(16) + insets.systemWindowInsetTop, dp(18), dp(16))
                    hint.setPadding(dp(12), dp(20), dp(12), dp(20) + insets.systemWindowInsetBottom)
                    insets
                }
            }
        )
    }

    override fun onResume() {
        super.onResume()
        ready = true
        preview.surfaceTexture?.let(::open)
    }

    override fun onPause() {
        ready = false
        release()
        super.onPause()
    }

    override fun onDestroy() {
        decoder.shutdownNow()
        super.onDestroy()
    }

    override fun onSurfaceTextureAvailable(t: SurfaceTexture, w: Int, h: Int) = open(t)

    override fun onSurfaceTextureUpdated(t: SurfaceTexture) {}

    override fun onSurfaceTextureSizeChanged(t: SurfaceTexture, w: Int, h: Int) {}

    override fun onSurfaceTextureDestroyed(t: SurfaceTexture): Boolean {
        release()
        return true
    }

    private fun release() {
        camera?.apply {
            setPreviewCallbackWithBuffer(null)
            release()
        }
        camera = null
    }

    private fun open(surface: SurfaceTexture) {
        if (!ready || camera != null) return
        try {
            val id =
                (0 until Camera.getNumberOfCameras()).first { index ->
                    val info = Camera.CameraInfo()
                    Camera.getCameraInfo(index, info)
                    info.facing == Camera.CameraInfo.CAMERA_FACING_BACK
                }
            val cam = Camera.open(id)
            camera = cam
            val params = cam.parameters
            val sz =
                params.supportedPreviewSizes.minBy { abs(it.width - 1280) + abs(it.height - 720) }
            params.setPreviewSize(sz.width, sz.height)
            params.previewFormat = ImageFormat.NV21
            if (Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE in params.supportedFocusModes)
                params.focusMode = Camera.Parameters.FOCUS_MODE_CONTINUOUS_PICTURE
            cam.parameters = params
            val info = Camera.CameraInfo()
            Camera.getCameraInfo(id, info)
            val angle = (info.orientation - windowManager.defaultDisplay.rotation * 90 + 360) % 360
            cam.setDisplayOrientation(angle)
            val rotated = angle % 180 != 0
            val w = if (rotated) sz.height else sz.width
            val h = if (rotated) sz.width else sz.height
            val scale =
                min(preview.rootView.width.toFloat() / w, preview.rootView.height.toFloat() / h)
            preview.layoutParams =
                FrameLayout.LayoutParams((w * scale).toInt(), (h * scale).toInt(), Gravity.CENTER)
            cam.setPreviewTexture(surface)
            val reader = QRCodeReader()
            cam.setPreviewCallbackWithBuffer { bytes, source ->
                if (camera !== source) return@setPreviewCallbackWithBuffer
                if (!busy.compareAndSet(false, true)) {
                    source.addCallbackBuffer(bytes)
                    return@setPreviewCallbackWithBuffer
                }
                decoder.execute {
                    val text =
                        try {
                            val yuv =
                                PlanarYUVLuminanceSource(
                                    bytes,
                                    sz.width,
                                    sz.height,
                                    0,
                                    0,
                                    sz.width,
                                    sz.height,
                                    false,
                                )
                            reader.decode(BinaryBitmap(HybridBinarizer(yuv))).text
                        } catch (_: Exception) {
                            null
                        } finally {
                            reader.reset()
                        }
                    runOnUiThread {
                        busy.set(false)
                        if (camera === source && !isFinishing) {
                            if (text?.startsWith("QYC1|") == true) {
                                setResult(RESULT_OK, Intent().putExtra("qr", text))
                                finish()
                            } else {
                                if (text != null) hint.text = "请扫描青野设备窗口中的二维码"
                                source.addCallbackBuffer(bytes)
                            }
                        }
                    }
                }
            }
            cam.addCallbackBuffer(ByteArray(sz.width * sz.height * 3 / 2))
            cam.startPreview()
        } catch (_: Exception) {
            release()
            hint.text = "相机不可用，请检查权限后返回重试"
        }
    }
}
