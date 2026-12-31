package com.example.drawtrial

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.webkit.*
import androidx.webkit.*
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import io.flutter.plugin.common.StandardMessageCodec
import io.flutter.plugin.platform.PlatformView
import io.flutter.plugin.platform.PlatformViewFactory
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.nio.ByteBuffer

private const val WORLD = "liquid"
private const val SILENT = "for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'WebTransport']) delete globalThis[name];"

@SuppressLint("RequiresFeature")
private object AppProfiles {
    private const val prefix = "liquid-trial-app-"
    private val format = Regex(prefix + "[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}")
    val cleanup by lazy {
        val store = ProfileStore.getInstance()
        val stale = store.allProfileNames.filter { format.matches(it) }
        val removed = stale.count { store.deleteProfile(it) }
        val remaining = store.allProfileNames.count { format.matches(it) }
        mapOf("found" to stale.size, "removed" to removed, "remaining" to remaining)
    }

    fun fresh(): String {
        check(cleanup["remaining"] == 0)
        return prefix + java.util.UUID.randomUUID().toString()
    }

    fun release(name: String) {
        try {
            ProfileStore.getInstance().deleteProfile(name)
        } catch (_: IllegalStateException) {
            android.util.Log.i("LiquidApp", "Profile cleanup deferred to next launch")
        }
    }
}

@SuppressLint("SetJavaScriptEnabled", "RequiresFeature")
class Page(context: Context, private val id: Int, ask: JSONObject, private val tell: (JSONObject) -> Unit) {
    private val profile = AppProfiles.fresh()
    private fun mark(stage: String) {
        tell(JSONObject().put("id", id).put("stage", stage).put("ms", System.currentTimeMillis()))
    }
    val view = object : WebView(context) {
        private var first = true
        override fun onDraw(canvas: Canvas) {
            super.onDraw(canvas)
            if (first) {
                first = false
                mark("first draw")
            }
        }
    }
    private val scale = context.resources.displayMetrics.density
    private val home = "https://app-$id.invalid/"
    private var loaded = false
    private var reply: JavaScriptReplyProxy? = null
    val apart = WebViewFeature.isFeatureSupported(WebViewFeature.JS_INJECTION_IN_FRAME_AND_WORLD)

    private fun note(text: String) {
        android.util.Log.i("LiquidApp", text)
        tell(JSONObject().put("id", id).put("note", text))
    }

    init {
        mark("view ready")
        val rules = true
        WebViewCompat.setProfile(view, profile)
        mark("profile ready")
        view.setBackgroundColor(Color.TRANSPARENT)
        view.isVerticalScrollBarEnabled = false
        view.overScrollMode = View.OVER_SCROLL_NEVER
        view.settings.apply {
            javaScriptEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            domStorageEnabled = false
            blockNetworkLoads = rules
            loadsImagesAutomatically = true
            setSupportMultipleWindows(false)
            setGeolocationEnabled(false)
            setSupportZoom(false)
            textZoom = 100
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            cacheMode = WebSettings.LOAD_NO_CACHE
        }
        val html = ask.getString("html")
        view.webViewClient = object : WebViewClient() {
            override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
                val to = request.url.toString()
                if (to == home) return WebResourceResponse("text/html", "utf-8", 200, "OK", if (rules) mapOf("X-DNS-Prefetch-Control" to "off") else mapOf(), ByteArrayInputStream(html.toByteArray()))
                view.post { note((if (rules) "blocked " else "let through ") + to.take(200)) }
                return if (rules) WebResourceResponse("text/plain", "utf-8", 403, "Forbidden", mapOf(), ByteArrayInputStream(ByteArray(0))) else null
            }
            override fun onPageCommitVisible(view: WebView, url: String) = mark("visible commit")
            override fun onPageFinished(view: WebView, url: String) {
                mark("navigation finished")
                if (!loaded) note("Document finished before App initialization")
            }
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                note("refused ${request.url.toString().take(200)}")
                return true
            }
            override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
                tell(JSONObject().put("id", id).put("ended", if (detail.didCrash()) "crash" else "killed"))
                return true
            }
        }
        view.webChromeClient = object : WebChromeClient() {
            override fun onPermissionRequest(request: PermissionRequest) = request.deny()
            override fun onConsoleMessage(message: ConsoleMessage): Boolean { note("console: ${message.message().take(200)}"); return true }
        }
        view.setDownloadListener { url, _, _, _, _ -> note("refused a download $url") }
        val origins = setOf(home.dropLast(1))
        val listener = WebViewCompat.WebMessageListener { _, message, _, _, proxy ->
            reply = proxy
            if (!loaded) { mark("bridge ready"); loaded = true; if (!apart) note("no world of its own") }
            tell(JSONObject().put("id", id).put("said", message.data))
        }
        if (rules) WebViewCompat.addDocumentStartJavaScript(view, SILENT, origins)
        val script = "(() => {${ask.getString("script")}\n})();"
        if (apart) {
            val world = WebViewCompat.getExecutionWorld(view, WORLD)
            if (rules) WebViewCompat.addJavaScriptOnEvent(view, SILENT, WebViewCompat.INJECTION_EVENT_DOCUMENT_START, origins, world)
            WebViewCompat.addWebMessageListener(view, "liquid", origins, world, listener)
            WebViewCompat.addJavaScriptOnEvent(view, script, WebViewCompat.INJECTION_EVENT_DOCUMENT_END, origins, world)
        } else {
            WebViewCompat.addWebMessageListener(view, "liquid", origins, listener)
            WebViewCompat.addDocumentStartJavaScript(view, "addEventListener('DOMContentLoaded', () => { $script })", origins)
        }
        size(ask.getDouble("w"), ask.getDouble("h"))
        mark("navigate")
        view.loadUrl(home)
        mark("request returned")
    }

    private fun size(wide: Double, high: Double) {
        if (view.isAttachedToWindow) return
        val (w, h) = Pair((wide * scale).toInt(), (high * scale).toInt())
        view.measure(View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY))
        view.layout(0, 0, w, h)
    }

    fun act(ask: JSONObject): Any? {
        when (ask.getString("op")) {
            "tab" -> {
                val now = android.os.SystemClock.uptimeMillis()
                val action = if (ask.getBoolean("down")) KeyEvent.ACTION_DOWN else KeyEvent.ACTION_UP
                val modifiers = if (ask.getBoolean("shift")) KeyEvent.META_SHIFT_ON else 0
                if (view.isShown && (view.hasFocus() || view.requestFocus())) {
                    view.dispatchKeyEvent(KeyEvent(now, now, action, KeyEvent.KEYCODE_TAB, 0, modifiers))
                }
            }
            "tell" -> reply?.postMessage(ask.getString("text"))

            "size" -> size(ask.getDouble("w"), ask.getDouble("h"))
            "focus" -> if (ask.getBoolean("on")) view.requestFocus() else view.clearFocus()
            "stand" -> note("attached ${view.isAttachedToWindow} shown ${view.isShown} hardware ${view.isHardwareAccelerated} ${view.width}x${view.height} content ${view.contentHeight} in ${view.parent?.javaClass?.simpleName}")
            "kill" -> view.webViewRenderProcess?.terminate()
            "picture" -> {
                if (view.width < 1 || view.height < 1) return null
                val less = minOf(1.0, 4_000_000.0 / (view.width.toDouble() * view.height))
                val made = Bitmap.createBitmap((view.width * less).toInt().coerceAtLeast(1), (view.height * less).toInt().coerceAtLeast(1), Bitmap.Config.ARGB_8888)
                view.draw(Canvas(made).apply { scale(less.toFloat(), less.toFloat()) })
                val bytes = ByteBuffer.allocate(made.byteCount)
                made.copyPixelsToBuffer(bytes)
                return mapOf("width" to made.width, "height" to made.height, "bytes" to bytes.array())
            }
        }
        return null
    }

    fun close() {
        (view.parent as? ViewGroup)?.removeView(view)
        view.destroy()
        AppProfiles.release(profile)
    }
}

class MainActivity : FlutterActivity() {
    private val pages = HashMap<Int, Page>()
    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_TAB) {
            val page = pages.values.singleOrNull { it.view.isShown && it.view.hasFocus() }
            if (page != null) {
                page.view.dispatchKeyEvent(event)
                return true
            }
        }
        return super.dispatchKeyEvent(event)
    }

    override fun onDestroy() {
        pages.values.forEach { it.close() }
        pages.clear()
        super.onDestroy()
    }


    override fun configureFlutterEngine(engine: FlutterEngine) {
        super.configureFlutterEngine(engine)
        val channel = MethodChannel(engine.dartExecutor.binaryMessenger, "trial/page")
        channel.setMethodCallHandler { call, answer ->
            val ask = JSONObject(call.arguments as String)
            val id = ask.optInt("id")
            when (ask.getString("op")) {
                "profiles" -> answer.success(AppProfiles.cleanup)
                "open" -> {
                    fun mark(stage: String) = channel.invokeMethod("heard", JSONObject().put("id", id).put("stage", stage).put("ms", System.currentTimeMillis()).toString())
                    mark("start provider")
                    WebView.setWebContentsDebuggingEnabled(false)
                    mark("request view")
                    pages[id] = Page(this, id, ask) { channel.invokeMethod("heard", it.toString()) }
                    answer.success(null)
                }
                "close" -> { pages.remove(id)?.close(); answer.success(null) }
                else -> answer.success(pages[id]?.act(ask))
            }
        }
        engine.platformViewsController.registry.registerViewFactory("page", object : PlatformViewFactory(StandardMessageCodec.INSTANCE) {
            override fun create(context: Context, viewId: Int, args: Any?): PlatformView {
                val shown: View = pages[(args as Number).toInt()]?.view ?: View(context)
                (shown.parent as? ViewGroup)?.removeView(shown)
                return object : PlatformView {
                    override fun getView() = shown
                    override fun dispose() {}
                }
            }
        })
    }
}
