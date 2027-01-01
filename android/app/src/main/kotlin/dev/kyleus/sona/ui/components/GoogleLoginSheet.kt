package dev.kyleus.sona.ui.components

import android.annotation.SuppressLint
import android.net.Uri
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import dev.kyleus.sona.model.AppLanguage
import dev.kyleus.sona.network.YtmAuthHelper
import dev.kyleus.sona.ui.theme.LocalSonaTokens
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Full-screen in-app WebView signing into YouTube Music (`music.youtube.com`) and capturing
 * session cookies (`SAPISID` / `__Secure-3PAPISID`) automatically upon successful login.
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun GoogleLoginDialog(
    lang: AppLanguage,
    onCookiesCaptured: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val tk = LocalSonaTokens.current

    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .background(tk.background)
                .statusBarsPadding(),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = lang.t("Вход в YouTube Music", "Sign in to YouTube Music"),
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = tk.text,
                )
                IconButton(onClick = onDismiss) {
                    Icon(Icons.Rounded.Close, contentDescription = null, tint = tk.text)
                }
            }

            val captured = remember { AtomicBoolean(false) }

            AndroidView(
                modifier = Modifier.fillMaxSize(),
                factory = { ctx ->
                    CookieManager.getInstance().setAcceptCookie(true)
                    WebView(ctx).apply {
                        settings.javaScriptEnabled = true
                        settings.domStorageEnabled = true
                        settings.userAgentString =
                            "Mozilla/5.0 (Linux; Android 15; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Mobile Safari/537.36"
                        webViewClient = object : WebViewClient() {
                            override fun onPageFinished(view: WebView?, url: String?) {
                                super.onPageFinished(view, url)
                                val parsed = runCatching { Uri.parse(url.orEmpty()) }.getOrNull()
                                if (parsed?.scheme.equals("https", ignoreCase = true) &&
                                    parsed?.host.equals("music.youtube.com", ignoreCase = true)
                                ) {
                                    val cookies = CookieManager.getInstance()
                                        .getCookie("https://music.youtube.com")
                                    if (YtmAuthHelper.hasValidSession(cookies) &&
                                        cookies != null &&
                                        captured.compareAndSet(false, true)
                                    ) {
                                        onCookiesCaptured(cookies)
                                    }
                                }
                            }
                        }
                        loadUrl("https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F")
                    }
                },
                onRelease = { wv ->
                    wv.stopLoading()
                    wv.webViewClient = WebViewClient()
                    wv.loadUrl("about:blank")
                    wv.destroy()
                },
            )
        }
    }
}
