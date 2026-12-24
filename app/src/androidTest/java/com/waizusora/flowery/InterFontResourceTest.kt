package com.waizusora.flowery

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertTrue
import org.junit.Test

class InterFontResourceTest {
    @Test
    fun bundledInterVariableFontIsPresentAndNonEmpty() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val fontBytes = context.resources.openRawResource(R.font.inter).use { it.readBytes() }
        assertTrue("Inter font resource must not be empty", fontBytes.isNotEmpty())
        assertTrue("Inter variable font should be bundled in full", fontBytes.size > 100_000)
    }
}