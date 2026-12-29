# Translating Flowery

Thank you for your interest in translating Flowery. This guide defines the contribution workflow and quality requirements for community translations.

## Translation files

Flowery uses Android string resources:

- `app/src/main/res/values/strings.xml` — English source strings and fallback language.
- `app/src/main/res/values-<language-tag>/strings.xml` — translated strings.

Use Android resource directory qualifiers. For example, Indonesian uses the legacy Android qualifier `values-in` (the language picker and locale preference still use the modern language tag `id`), Japanese uses `values-ja`, and Brazilian Portuguese uses `values-pt-rBR`.

Do not add a language directory until the corresponding translation has been reviewed and accepted. Maintainers add accepted language tags and native display names to `app/src/main/res/values/languages.xml`; translation-only pull requests should not modify this registry.

## Who can contribute

You do not need Android or Kotlin programming experience to translate Flowery. Contributors should:

1. Be fluent in the target language and able to understand the English source.
2. Translate the meaning and context, not just individual words.
3. Follow the terminology in [TRANSLATION_GLOSSARY.md](TRANSLATION_GLOSSARY.md).
4. Preserve resource names, formatting placeholders, markup, and special characters.
5. Submit changes as a pull request for maintainer review.

Machine translation may be used as a starting aid, but every proposed string must be reviewed by a fluent human contributor.

## Scope and boundaries

- Translation pull requests should modify only the relevant language resource file and, when necessary, translation notes.
- Do not modify Kotlin, Java, Rust, Gradle, native code, playback behavior, USB handling, or audio-processing code as part of a translation-only pull request.
- Do not translate product names, protocol names, codec names, file extensions, API identifiers, or technical terms marked as English in the glossary.
- Audio Settings and Info Audio are intentionally kept in English, apart from the explicitly approved exceptions listed in the glossary.
- The Open Source and License section is intentionally kept in English, apart from its explicitly approved Indonesian phrases.
- Do not translate user-provided metadata, file names, artist names, album titles, lyrics, or device-reported values.

## Resource editing rules

1. Keep every existing `name` attribute unchanged. Resource names are identifiers used by the application.
2. Translate only the element text. Do not rename, remove, or duplicate resource entries.
3. Preserve every formatting placeholder exactly, including `%1$s`, `%1$d`, and escaped percent signs.
4. Preserve XML markup and Android formatting tags such as `<b>`, `<i>`, and `<xliff:g>`.
5. Preserve line breaks and punctuation when they carry meaning. Natural grammar in the target language takes priority where the glossary allows it.
6. Escape XML characters correctly: use `&amp;` for ampersands and `&apos;` or `&#39;` for apostrophes when required by XML syntax.
7. Do not translate strings marked with `translatable="false"`.
8. Do not add language-specific wording to the English source file.

## Pull request workflow

1. Check the existing translation files and glossary before starting.
2. Fork the repository and create a focused branch, for example `translation/id`.
3. Edit only the target language resource file.
4. Run `python3 scripts/check_localizations.py`, then run the Android build validation.
5. Open a pull request against the repository's contribution target branch. State the language, coverage, and any strings that need maintainer context.
6. Respond to review feedback and update the same pull request.

Do not open a pull request for an incomplete machine-generated translation. If a string is unclear, leave it for discussion rather than guessing.

## Review and acceptance

A maintainer reviews:

- Accuracy and naturalness in the target language.
- Consistency with the glossary and existing UI terminology.
- Completeness and absence of untranslated user-facing strings within the submitted scope.
- Resource identifiers, placeholders, XML validity, and Android build compatibility.
- Compliance with the scope boundaries above.

A translation is not considered supported until it has been reviewed, merged, and included in a release. Maintainers may request changes, defer a language, or reject a translation that does not meet these requirements.

## Adding a new language

Before starting a new language, open an issue or discussion to coordinate the BCP-47 language tag, reviewer, and intended coverage with maintainers. This avoids duplicate work and ensures there is someone able to review the language. After review and acceptance, maintainers add the language tag and native display name to `app/src/main/res/values/languages.xml`. The language picker reads this resource registry, so a new language does not require Kotlin changes.

Community contributors do not receive direct write access by default. All contributions go through pull requests.
