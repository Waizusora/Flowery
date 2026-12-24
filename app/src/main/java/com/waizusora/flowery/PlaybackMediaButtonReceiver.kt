package com.waizusora.flowery

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.view.KeyEvent
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat

/**
 * Receives media-button broadcasts routed by the platform MediaSession.
 *
 * The service owns all playback decisions; this receiver only forwards the
 * original key event to the active/recoverable playback service.
 */
class PlaybackMediaButtonReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_MEDIA_BUTTON) return
        val keyEvent = IntentCompat.getParcelableExtra(
            intent,
            Intent.EXTRA_KEY_EVENT,
            KeyEvent::class.java
        ) ?: return

        val serviceIntent = Intent(context, PlaybackService::class.java)
            .setAction(Intent.ACTION_MEDIA_BUTTON)
            .putExtra(Intent.EXTRA_KEY_EVENT, keyEvent)
        ContextCompat.startForegroundService(context, serviceIntent)
    }
}
