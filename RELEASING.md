# Flowery Release Procedure

## Internal CI artifacts

1. Update the repository Actions variable `APP_VERSION` when a version increment is justified. Follow `VERSIONING.md`.
2. Add notable changes to `[Unreleased]` in `CHANGELOG.md`.
3. Push or merge to `try` or `main`, or run Build Flowery manually.
4. Confirm version/changelog validation, native tests, Android unit tests, lint, emulator instrumentation, and benchmarks pass.
5. Download the version-named APK artifact from the successful Actions run.
6. Keep the workflow run URL and commit SHA with internal test reports.

Internal artifacts are not public releases. Re-running CI without changing `APP_VERSION` is allowed; run number and commit SHA distinguish builds.

## Release candidate

1. Freeze feature scope and document the candidate in `CHANGELOG.md`.
2. Set `APP_VERSION` to a candidate such as `1.0.0-rc.1`.
3. Run the complete CI suite and inspect artifacts and reports.
4. Complete regression and physical-device validation.
5. Fix issues and use the next candidate (for example, `1.0.0-rc.2`) as appropriate.
6. Do not describe a release candidate as stable.

## Stable release

1. Verify all release-blocking CI checks pass.
2. Verify documentation, known limitations, supported Android versions/devices, and physical-device validation.
3. Move finalized `[Unreleased]` entries to a dated heading such as `## [1.0.0] - YYYY-MM-DD`, then retain a fresh `[Unreleased]` section at the top.
4. Set `APP_VERSION` to the exact stable version.
5. Run CI and verify the APK version name and version code.
6. Create and push an annotated Git tag (for example, `v1.0.0`) only when the maintainer explicitly chooses to publish.
7. Publish a GitHub Release manually if public distribution is desired, using the matching changelog section as release notes.

The CI workflow intentionally uploads artifacts only. It does not create tags or GitHub Releases. A successful CI run is not itself a release.

## Post-release maintenance

- Never replace an already published version; issue a new version instead.
- Use PATCH for compatible fixes, MINOR for compatible features, and MAJOR for incompatible stable-contract changes.
- Add subsequent notable changes to the new `[Unreleased]` section.
