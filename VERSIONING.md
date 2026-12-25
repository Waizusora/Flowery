# Flowery Versioning Policy

Flowery follows [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html), using MAJOR.MINOR.PATCH.

- **MAJOR**: incompatible changes to a stable public contract; reset MINOR and PATCH to zero.
- **MINOR**: new backward-compatible functionality or a substantial feature milestone; reset PATCH to zero.
- **PATCH**: backward-compatible bug fixes and maintenance.
- During initial development (0.y.z), compatibility is not guaranteed. Flowery uses MINOR for feature milestones and PATCH for fixes.

Examples: `0.1.0 → 0.1.1 → 0.1.9 → 0.2.0 → 0.2.1 → 1.0.0`. Intermediate patch numbers do not need to be published.

## Pre-release versions

Accepted project pre-release forms are `-alpha.1` through `-alpha.9`, `-beta.1` through `-beta.9`, and `-rc.1` through `-rc.9`. For example: `0.3.0-beta.1` and `1.0.0-rc.1`. Build metadata may be appended and does not affect precedence.

## Android versionCode

Android `versionCode` is derived from the version. MAJOR is limited to 0–20; MINOR and PATCH are limited to 0–999. Each patch reserves 100 ordered slots: alpha, beta, rc, then stable. The build fails if the resulting value exceeds Android's positive 32-bit limit. The initial `0.1.0` value is not a published release, so changing its generated versionCode does not replace an existing public installation.

## Manual version selection

Set the repository Actions variable `APP_VERSION` at **Settings → Secrets and variables → Actions → Variables**. The default is `0.1.0` when the variable is unset. CI validates the value and passes it to Gradle. Change it deliberately when a version increment is justified; do not increment it for every CI run. Run number and commit SHA distinguish separate artifacts built with the same application version.

## Changelog requirements

Record notable changes in `CHANGELOG.md` under `[Unreleased]`. Do not mechanically copy commit messages. When a version is released, move its entries into a dated section using `YYYY-MM-DD`, then retain a fresh `[Unreleased]` section. Follow [Keep a Changelog 2.0.0](https://keepachangelog.com/en/2.0.0/).

## CI and distribution

GitHub Actions validates `APP_VERSION` and the changelog, runs tests, and uploads version-named artifacts. CI does not create Git tags or GitHub Releases. A stable release is a deliberate maintainer action documented in `RELEASING.md`.
