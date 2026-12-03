# Mobile development

Status: **Android v1 implemented and unit-tested; real-device verification pending**  
Date: 2026-12-02

## What is in this slice

Portside can now detect a mobile project and operate an Android device/emulator
through thin `adb` adapters. It does **not** bundle an Android SDK, emulator,
Node/Metro sidecar, Appium or Playwright.

Tools:

- `mobile_info` — kind (Android / Flutter / React Native), SDK, adb, emulator,
  Gradle module, package, activity, newest APK and connected devices.
- `mobile_devices` — device serials, states, models and transport ids.
- `mobile_emulator` — list AVDs, start one detached, or stop by serial.
- `mobile_wait` — wait for boot (`sys.boot_completed`).
- `mobile_build` — `gradlew :module:assembleVariant`.
- `mobile_test` — Gradle unit tests, `flutter test` or `npm test`.
- `mobile_analyze` — `flutter analyze` or `:app:lintDebug`.
- `mobile_install` — `adb install -r` the newest workspace APK or a given one.
- `mobile_launch` — explicit activity or launcher intent.
- `mobile_stop` / `mobile_clear` — force-stop and `pm clear` (destructive).
- `mobile_logs` — logcat or crash buffer, optionally filtered.
- `mobile_shell` — one constrained `adb shell` command.
- `mobile_snapshot` — `uiautomator dump` saved under the app data folder.
- `mobile_click` / `mobile_type` / `mobile_press` — input tap/text/keyevent.
- `mobile_screenshot` — screencap pulled to `%LOCALAPPDATA%\llm-client\mobile`.

The **Mobile** panel (`Ctrl+Alt+M`) shows the detected project, device picker,
Build / Install / Launch / Logs / Screenshot buttons, a live screenshot, and a
“send screenshot to review” action that seeds
`task(agent="review", images=[...])`.

Quality report adds a `mobile` check: project kind, package, device count and
APK size. Mobile accessibility is reported as `unknown` until a snapshot or
screenshot review runs.

## Trust and safety

- Build, test, analyze, install, clear and shell are progress writes; they
  count toward the post-write gate/check and appear as tool cards.
- Emulator start is detached; stop requires the serial.
- Screenshots are written under `%LOCALAPPDATA%\llm-client\mobile`; the reviewer
  may read that folder only.
- `pm clear` is destructive and requires a deliberate call or approval.
- Release signing and store upload are intentionally not included.

## Limits

- **No local iOS build or simulator on Windows.** A remote Mac or CI runner is
  the only honest path; that belongs behind `mobile_remote` later.
- React Native is detection + `npm test` only; Metro/EAS are not driven.
- The UI tree is raw uiautomator XML. A compact node tree with stable refs is
  the next step.
- APK discovery walks the workspace; it does not parse every Gradle variant or
  flavor.
- Device automation needs a real device/emulator and platform-tools on PATH.
- A JDK is auto-detected from `JAVA_HOME`, `C:\Program Files\Microsoft\jdk-*`,
  `C:\Program Files\Java`, or Android Studio's JBR; the selected home is passed
  to Gradle. A system JDK 17 is still recommended for command-line builds.
- The emulator start command assumes a normal Windows SDK install; a custom
  SDK needs `PORTSIDE_EMULATOR` or `ANDROID_HOME`.

## Verification

`cargo test`: **191 tests: 186 passed, 5 ignored, 0 failed**. Release:
**13,208,576 bytes (12.60 MiB of 30 MB)**, 0 warnings.

A deterministic fake `adb` (under `%TEMP%\opencode`) simulated one emulator and
a Gradle wrapper. Through the release UI, the full loop passed:

| Step | Evidence |
| --- | --- |
| detect | Mobile panel: `Android · 1 device(s)`, package `com.example.app`, activity `.MainActivity`, module `app` |
| build | `mobile_build` done |
| install | `mobile_install` done |
| launch | `mobile_launch` done |
| UI dump | `mobile_snapshot` done |
| tap | `mobile_click` done |
| screenshot | `mobile_screenshot` done; 1×1 PNG displayed in the panel |
| review | `task(agent="review")` done with `VERDICT: PASS` |

This verifies the adapter and UI contract. A physical device/emulator pass is
still required for real rendering, logcat and performance.