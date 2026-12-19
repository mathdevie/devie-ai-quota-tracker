# Changelog

All notable changes to Devie AI Quota Tracker are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Antigravity can read its quota from the Antigravity CLI (`agy`). When the
  CLI is signed in on this Mac, adding an Antigravity account offers its
  account, with no second browser sign-in. The app asks the CLI for the
  numbers and never reads or renews the CLI's login.
- An account that needs a new sign-in says when its saved quotas were last
  read.
- Screen readers announce each quota as a named meter with its value and
  reset time, such as "Weekly, 72% left, resets in 3d 17h".

### Changed

- Account email addresses are masked in the quota list, the menu bar
  popover, their menus and dialogs, and notifications, such as
  `w•••@e•••.com`. A name you typed is shown as typed. The provider page in
  Settings still shows the whole address.
- Sorting by reset time or by quota left lists current readings first.
  Accounts with a stale reading, an error, or a sign-in to renew follow, and
  a quota whose reset time has passed no longer counts.
- Quota bars, percentages, and reset times line up from one account to the
  next, in the quota list and in the menu bar popover.

### Fixed

- Codex countdowns no longer disappear when Codex sends a placeholder reset
  date next to a relative one, or the relative one alone.
- Antigravity no longer shows a countdown to a placeholder reset date. The
  quota itself is kept.
- A quota whose reset time has passed no longer shows its saved percentage
  beside "now", in the app, the menu bar, or the popover. It shows an empty
  bar until the next reading.

## [0.15.0] - 2026-11-08

### Changed

- The interface is now built with Vite+ instead of a Next.js static export,
  and compiled with the React Compiler. The app looks and behaves the same.
- Provider requests now verify certificates with the macOS trust store, so
  certificates you trust in Keychain, such as a company proxy's, also work.
- Updated Tauri to 2.12 and the other app dependencies.
- Anonymous telemetry, when on, records a failed sign-in: the provider, the
  step that failed, and a coarse reason. Never the message or the account.

### Fixed

- Claude sign-in works while another app, such as Claude Code, holds the
  sign-in port: the browser opens Claude's code page, and you paste the code.
  The sign-in dialog also offers that page when the redirect does not arrive.
- A pasted Claude code is accepted as `code#state`, as a bare code, or as the
  whole address of the redirect page.
- A failed Claude account lookup during sign-in now stops the sign-in instead
  of adding a second, nameless account.
- A sign-in code that expired or was already used says so, instead of asking
  to renew a login. Other rejected sign-ins show the provider's reason.
- The sign-in page in the browser no longer says "Signed in" before the app
  finishes, and a tab left over from an earlier attempt no longer ends the
  current sign-in.
- Claude Pro accounts are shown as Pro instead of Free.

## [0.14.3] - 2026-10-24

### Fixed

- Clicking the menu bar icon again closes the quota popover instead of briefly
  hiding it and reopening it in front of the current window.

## [0.14.2] - 2026-10-24

### Fixed

- Native macOS menu bar activation opens the quota popover even without a
  mouse-release event, including accessibility activation. The context menu
  remains available on right-click.

## [0.14.1] - 2026-10-24

### Added

- Codex Team accounts show the monthly credit limit of the workspace as a
  "Monthly credits" window: credits used of the cap, the percent left, and
  the reset date. The ChatGPT usage page calls it "Workspace monthly credit
  limit".

### Changed

- Cursor on-demand usage without a spending cap shows the amount spent this
  billing cycle on the right of "Unlimited", for example "$18.40 spent".
- The app icon uses a black hexagonal gauge with clean cuts and rainbow
  edge highlights on a white plate, matching the Devie UI logo style.
- The interface uses the latest Devie UI desktop design and keeps SF Pro in
  every theme. Badges, buttons, inputs, and dialogs follow the Devie UI 8px
  grid.

### Fixed

- The menu bar popover has separate refresh and dashboard icon buttons again,
  restoring the spacing and borderless appearance from before the Devie UI update.
- A downloaded update no longer goes stale. Background checks replace it when
  a newer release ships, and the "Update ready" badge checks once more before
  it installs. The app restarts into the latest release once, instead of
  showing "Update ready" again after the restart.
- Codex credits are counted in credits, not US dollars. A Team account no
  longer shows a red "$0.00 left" credits row; its balance is not exposed
  per member.
- Codex monthly credit limits load even when the API omits the five-hour
  and weekly windows. A positive balance remains visible beside the limit.
- Codex credits with a hidden balance show "Available" or "Limit reached"
  from the reported spend state, instead of an invented zero balance.
  Availability-only rows cannot be pinned as a percentage in the menu bar.

### Security

- Next.js is updated from 16.3.2 to 16.3.6. This includes the fixes for
  GHSA-p293-qw3h-jr36 (CVE-2026-75604) and GHSA-2xp9-vwfh-vxw4. The app
  ships a static export without the image optimizer, so it was not exposed,
  but the browser preview now runs on a patched version.

## [0.13.0] - 2026-09-05

### Added

- Antigravity as an unofficial provider: Google sign-in and the grouped
  quota of the IDE (Gemini and Other, each with a five-hour and a weekly
  window). The provider page shows a warning, as Google documents no quota
  API.
- The "Stale" badge shows a tooltip with the time of the last update and
  the reason.
- The Codex row of the menu bar popover shows the available reset count.
  The list and the confirmation open from there.

### Changed

- The reset popover is titled "Available Resets" and has no subtitle.
  A missing reset date shows a blank cell.

### Fixed

- Accounts of a provider this build does not know are skipped instead of
  shown as Claude.

## [0.12.1] - 2026-09-03

### Fixed

- The Codex reset news reloads every minute and on a manual refresh. A
  long-running app kept the first answer and missed new forecasts.
- The news is fetched only when a Codex account is enabled.

## [0.12.0] - 2026-09-02

### Added

- The project is open source under the MIT license, and each release now
  attaches its DMG to GitHub Releases.

### Changed

- Renamed the app from "Devie Quota" to "Devie AI Quota Tracker". The bundle
  identifier, the update endpoint, and local data locations are unchanged.

## [0.11.0] - 2026-09-01

### Added

- The menu bar popover has its own quota filters.

### Fixed

- The menu bar header shows the active filter values.

## [0.10.0] - 2026-08-31

### Added

- Title bar navigation with contextual controls, replacing the sidebar.
- A start at login setting.
- Japanese and Simplified Chinese interface languages.
- Opt-out anonymous telemetry and crash reports (PostHog EU).

### Changed

- New monochrome quota mark as the app logo.
- Shorter dashboard title: "AI Quota".

### Removed

- The token-protected remote quota dashboard.

### Fixed

- macOS notifications use `UNUserNotificationCenter` and ask for permission.
- The popover stays open while the full screen menu bar hides.
- Native light interface and macOS surface polish.

## [0.9.7] - 2026-08-28

### Added

- Stable and nightly update channels, picked in Settings.
- Hideable quota bars on account cards.

### Fixed

- Scoped Claude weekly model limits parse correctly.
- The menu bar popover shows over full screen apps, becomes key, and keeps
  its floating level.
- Codex reset news hardening and periodic reload.

## [0.8.0] - 2026-08-27

### Added

- Cursor model pools and codex-resets.com reset news.
- A Dock icon like a regular app; the menu bar item survives closing the
  window.

## [0.7.0] - 2026-08-26

### Added

- GitHub Copilot AI Credits, paid usage rows, and plan names.
- Cursor accounts with the desktop deep-link sign-in.

## [0.6.0] - 2026-08-26

### Added

- Codex banked reset credits and localized reset dates.

### Fixed

- The menu bar popover hides on outside clicks.

## [0.5.0] - 2026-08-26

### Added

- Native-style sidebar and settings polish.

### Fixed

- The OAuth restart loop.

## [0.4.0] - 2026-08-26

### Added

- Gemini CLI quota support.
- Multilingual interface support.
- The Quota Optimizer.

### Changed

- App sign-ins only: auto-detected CLI profiles were removed.

## [0.3.0] - 2026-08-26

### Added

- Quota alerts and auto-ping.

### Changed

- Refined quota interface and menu bar logo.

## [0.2.0] - 2026-08-26

### Added

- First macOS proof of concept: menu bar item, popover, OAuth sign-in for
  Claude and Codex, SQLite storage, signed Apple silicon builds, and the
  CrabNebula auto-updater.
