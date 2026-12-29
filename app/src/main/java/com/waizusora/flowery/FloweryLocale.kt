package com.waizusora.flowery

import android.content.Context
import android.content.res.Configuration
import java.util.Locale

internal object FloweryLocale {
    fun wrap(base: Context, languageTag: String): Context {
        if (languageTag == "system" || languageTag.isBlank()) return base
        val locale = Locale.forLanguageTag(languageTag)
        val configuration = Configuration(base.resources.configuration)
        configuration.setLocale(locale)
        configuration.setLayoutDirection(locale)
        return base.createConfigurationContext(configuration)
    }
}
