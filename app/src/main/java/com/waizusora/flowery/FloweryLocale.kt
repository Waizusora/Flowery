package com.waizusora.flowery

import android.content.Context
import android.content.res.Configuration
import android.util.Log
import java.util.Locale

internal object FloweryLocale {
    fun wrap(base: Context, languageTag: String): Context {
        if (languageTag == "system" || languageTag.isBlank()) {
            Log.i("FloweryLocale", "LOCALE_WRAP requested=system applied=${base.resources.configuration.locales[0]}")
            return base
        }
        val locale = Locale.forLanguageTag(languageTag)
        val configuration = Configuration(base.resources.configuration)
        configuration.setLocale(locale)
        configuration.setLayoutDirection(locale)
        val wrapped = base.createConfigurationContext(configuration)
        Log.i("FloweryLocale", "LOCALE_WRAP requested=$languageTag applied=${wrapped.resources.configuration.locales[0]}")
        return wrapped
    }
}
