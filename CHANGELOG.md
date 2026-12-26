# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- Pitboard reads and switches the Antigravity login `agy` uses since it moved to Google's unified
  sign-in. It read and wrote the older login, which `agy` no longer reads, so usage was missing
  and a switch changed nothing (#512).
- Reading an Antigravity account's usage no longer opens Google's sign-in in the browser (#512).
- Pitboard refuses an Antigravity login whose sign-in was not finished, which `agy` reads as
  signed out, and `pitboard doctor` warns of one.
- A switch refuses with `unread_login_not_parked` where it would write over an Antigravity login
  that `agy` left behind and Pitboard has no copy of.
- On macOS, a switch refuses with `live_store_unsupported` where Claude Code moved its login to a
  second keychain item. Pitboard read that as nobody signed in, and wrote another login in without
  keeping a copy of the one it replaced.
- Pitboard switches away from a Claude Code login that has ended. Claude Code empties a login
  Anthropic refuses for good, and every switch from one stopped with `identity_unverifiable` and
  `Invalid request format`. A switch now replaces it without asking, and `pitboard status` and
  `pitboard doctor` say it no longer works (#520).
- A switch parks everything a Claude Code account signs in to. The chat history token and an
  organization's sign-in stayed behind for the next account, and the parked login lacked them.
- An account whose ended login a switch replaced reads `nothing parked`. It read
  `login replaced outside Pitboard`, though Pitboard replaced it.
- The sign-in sheet says when Claude Code refused a code, and takes another. Newer versions of
  Claude Code refuse one in other words, so the sheet went on waiting.

## [1.0.0] - 2026-12-04

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Added

- Pitboard shows the banked resets each Claude Code and Codex account holds: how many in all at
  the end of its line in the menu, and how many of each kind, and when the first lapses, in its
  details and in `pitboard status`. A Claude Code account's are Anthropic's 5-hour, weekly,
  full and Fable resets, which Anthropic offers only to Claude Code, so Pitboard asks for them,
  and spends one, naming itself Claude Code. `pitboard status --json` lists them as
  `usage.banked_resets`.
- Pitboard spends a banked reset when you ask: in the app with **Spend 5-Hour Reset…** and the
  like in the account's menu, and with `pitboard spend-reset <label>`, whose `--kind` names the
  kind. It asks first, saying how much is still left of the limit the reset refills, spends
  the one of that kind that lapses first, and says when it cannot tell whether one was spent.
- Pitboard offers and switches to the first account in your own order that has room, under
  **In Your Order** in **Use first** and with `pitboard watch --order your-order`.
- `pitboard order` lists each tool's accounts in their order, and puts the ones you name first.
  Under **In Your Order**, Settings lists them with buttons that move each one up or down, and
  the app's lists and `pitboard status` follow the same order.

### Changed

- Pitboard for Windows is out of beta, and SignPath Foundation signs its programs and
  installers.
- The Linux app is out of beta: the `stable` suite of Pitboard's Linux repository holds it.
- **Breaking:** In the public API of `pitboard-core`, `usage::Snapshot` has a new field,
  `banked_resets`, which lists the new module `banked`'s `Held`, `status::Report` has a new
  field, `order`, and `usage::Order` has a new variant, `InYourOrder`;
  [its documentation](https://docs.rs/pitboard-core/0.23.0/pitboard_core/) shows them.
- On macOS, where the Antigravity IDE alone holds Antigravity's login, the app offers to quit
  it for a switch and opens it again after, as it does the Antigravity app.
- Pitboard adds an Antigravity account while Antigravity is open.
- On macOS, Pitboard finds the `agy` the Antigravity app and IDE install in `~/.gemini/bin`.
- `login_held` and `pitboard doctor` name each Antigravity app once, with a few of its process
  ids, rather than every process it runs.

### Fixed

- Pitboard shows each of an Antigravity account's limits under the family of models it counts,
  so Gemini's limits and those of Claude and GPT no longer read as one.
- Pitboard shows no reset time for an Antigravity limit nobody has used yet, where it said the
  limit was resetting now.
- Pitboard shows an Antigravity limit that is used up as full, where it left the limit out.
- Pitboard reaches Anthropic and OpenAI over IPv4 on a network that blocks IPv6, where it gave
  up with "Network is down".

## [1.0.0-beta.16] - 2026-11-29

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Added

- Pitboard switches Antigravity between your own Google accounts on macOS, Windows and Linux:
  the Antigravity app, its IDE and `agy` share one login. It adds an account through `agy`'s
  own sign-in, shows what each account has left by running `agy`, and switches only while
  none of Antigravity runs. On macOS the app offers to quit the Antigravity app first.
  Pitboard never switches Antigravity by itself and sends Google nothing itself. Before your
  first Antigravity account, it shows Google's terms; `pitboard enroll --yes` goes on past
  them.
- On macOS, after a Codex switch, Restart App Server in the switch notice restarts Codex's
  background app server on the account you switched to, after asking.
- Where two or more accounts need a sign-in, the app tells you once and Sign In to All signs in
  to each in turn.

### Changed

- Pitboard asks you to sign in to a Claude Code account again 7 days before its sign-in ends,
  where it waited until 3 days before, and the app sends a notification for it.

### Fixed

- Pitboard refreshes a saved sign-in only once it can keep the answer, so a full disk no longer
  loses it, and says when the disk is full.

## [1.0.0-beta.15] - 2026-11-18

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Changed

- Under Resets Soonest, Pitboard stays on an account you put in use yourself until a limit
  reaches the share.

### Fixed

- Pitboard switches away from an account it put back in use itself once that account reaches
  the share, where it stayed until the limit ran out.
- Pitboard switches away from an account it just switched to as soon as Anthropic says that
  account is at the share, where it waited 5 minutes.
- Pitboard reads the account in use as often as an account with a five-hour limit, where an
  account with only a weekly limit was read every 100 minutes.
- Under Resets Soonest, Pitboard switches before the share to an account with only a weekly
  limit, which it never did.

## [1.0.0-beta.14] - 2026-11-15

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Changed

- **Breaking:** The public API of `pitboard-core` has no `Error::LiveCredentialElsewhere`;
  [its documentation](https://docs.rs/pitboard-core/0.21.0/pitboard_core/) shows the new one.

### Removed

- **Breaking:** Nothing refuses with `live_credential_elsewhere`, and `pitboard doctor` no longer
  fails its credential store check where Claude Code's config names an account with no login
  stored. A script that looks for either can stop.

### Fixed

- Pitboard switches Claude Code to an account where no login is stored and Claude Code's config
  still names the account that was signed in, as a sign-out in another session leaves it, where
  it refused every switch.
- Pitboard shows nobody in use where Claude Code holds no login, whatever its config still names.
- A Claude Code login Pitboard renews keeps the earlier of its end date and the one Anthropic
  gives, as Claude Code 2.1.325 does, so a parked login is no longer shown as good past its end.

## [1.0.0-beta.13] - 2026-11-13

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Added

- Pitboard runs on Windows 10 version 2004 and later, on Windows 11 before 24H2 and on Windows
  Server 2022, where it refused every change before.

### Changed

- **Breaking:** On Windows, `pitboard schedule install` and `pitboard watch install` refuse with
  `schedule_launcher_missing` where `pitboardw.exe` is not beside `pitboard.exe`, as after
  `cargo install`. Install from a release file or the app to turn them on.
- On Windows, the renewal schedule and the watch service start `pitboard.exe` through
  `pitboardw.exe`, so no console window shows while they run.

## [1.0.0-beta.12] - 2026-11-11

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Changed

- A Claude Code account on Max 20x shows its plan as Ultra, and one on Max 5x as Max, the
  names Anthropic gave them on 30 October 2026.

## [1.0.0-beta.11] - 2026-11-09

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Added

- Limits settings and `pitboard watch --weekly-at` set a separate weekly share or turn weekly
  triggers off, while keeping the five-hour share and existing settings.

- **Show Pace** in the app’s Limits settings restores each limit’s expected-use marker and
  pace, with an estimated run-out time for the account in use. It is off by default.

### Changed

- **Breaking:** The public API of `pitboard-core` adds weekly policy to automatic switching;
  [its documentation](https://docs.rs/pitboard-core/0.20.0/pitboard_core/) shows the new one.

### Fixed

- Limits settings keep a percentage edit when its action or weekly switch changes before the
  model answers.
- Changing the switching policy discards outdated checks and skipped-switch notices while
  still reporting completed switches.
- The website's command examples respect `--no-switch`, and its settings leave a separately
  installed watch service alone where the app has a status item.

## [1.0.0-beta.10] - 2026-11-03

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Added

- **Use first** in the app's Limits settings, and `pitboard watch --order`, choose which account
  Pitboard offers and switches to first: the one with the most room, or the one whose week resets
  soonest.
- Under **Resets Soonest**, automatic switching also switches before the share to an account whose
  week resets sooner and has room, and **Notify Me** posts a notification for it instead.
- `pitboard watch --json` gives `order`, and a `switched` event gives its `reason` and, for a
  switch before the share, when both accounts' weeks reset.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.19.0/pitboard_core/) shows the new one.

## [1.0.0-beta.8] - 2026-10-31

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Added

- A native Linux app for GNOME and KDE Plasma shows your accounts and their limits, switches,
  signs in, warms up and posts notifications.
- On Linux, GNOME's search and KRunner switch to an account by its name while Pitboard runs, and
  the app's launcher offers Add Account and Refresh.
- Where the desktop shows a tray, the Linux app keeps an icon there with its menu, and elsewhere
  closing its window quits it and the watch service keeps warming up, and switching only under
  Switch Automatically, if you turn that on.
- A Plasma widget, the `pitboard-plasma-widget` package for KDE Plasma 6.4 or later, shows the
  account in use and its limits, and switches accounts through the Linux app.
- `pitboard watch` and `pitboard watch install` take `--no-switch`, which warms up the accounts
  `pitboard warm on` turned on and never switches, and `pitboard watch status` says so.
- `pitboard vault` says where parked logins are kept, and on Linux `pitboard vault move` moves
  them between the login keyring and files.
- On Linux, `pitboard doctor` says where parked logins are kept, and warns where they are files
  though a Secret Service answers.
- On Linux, `pitboard doctor` warns of a renewal or watch unit an earlier Pitboard wrote, and
  says to install it again.
- `pitboard doctor` warns when a run of daily renewal, or a switch or warm-up of the watch
  service, could not open the parked logins, such as in a locked keychain or login keyring, until
  a later one opens them.
- On Linux, daily renewal also runs at each sign-in to GNOME or KDE Plasma, so a run that found
  the login keyring locked catches up once you sign in.
- On Linux, each release comes as `.deb` and `.rpm` packages of the app and the command line,
  for x86_64 and aarch64.
- A signed apt, dnf and zypper [repository](https://docs.usepitboard.com/install/linux-repository)
  at `packages.usepitboard.com` brings Pitboard's updates on Linux.

### Changed

- **Breaking:** On Linux, `pitboard schedule install` and `pitboard watch install` refuse with
  `schedule_manager_elsewhere` where your user's systemd would not read the unit or would run it
  in another home, and their `uninstall` and `pitboard uninstall` where it runs another home.
  Give the shell and systemd the same `HOME` and `XDG_CONFIG_HOME`.
- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.18.0/pitboard_core/) shows the new one.
- The app and `pitboard watch` see a switch or a reading another Pitboard recorded as soon as it
  is written, instead of looking for one every 2 seconds, which they still do on a network drive.
- On Linux, Pitboard writes its units in `$XDG_CONFIG_HOME/systemd/user`.
- The account index is schema 9, which earlier versions cannot read, so update the command line
  and the app together.
- On Linux, a new Pitboard directory keeps its parked logins in the Secret Service's default
  keyring, and in 0600 files only where no Secret Service answers; one that kept them in files
  keeps them there.
- On Linux, a change stops with `credential_store_locked` while the login keyring is locked,
  and only a command run in your desktop session asks to unlock it, never daily renewal, the
  watch service or a run over SSH.

### Fixed

- The app no longer says an account's numbers were read without asking Anthropic or OpenAI just
  after it asked, as it did after a cancelled switch, or once another Pitboard recorded a change
  that left the account as it was.
- Where Codex has an account of the same name, the app keeps what a switch to a Claude Code
  account said once you sign in to that account again or rename it, where it put the notice away.
- On Linux, daily renewal runs once each calendar day and catches up after the computer slept or
  was off, where it counted only time awake.
- On Linux, a renewal or watch unit whose Pitboard was removed is skipped rather than failing
  each day or at each sign-in.
- On Linux, daily renewal and the watch service run a `pitboard` whose path holds a space or a
  `%`.
- On Linux, Pitboard's messages, `pitboard doctor` and `pitboard --help` no longer name the
  keychain, a fallback store, the menu bar, Activity Monitor or Claude Desktop.
- On Linux, `pitboard warm` names the app as a warmer, a refusal while the app runs says how to
  quit it, and Preferences says your package manager updates the command line.
- On Windows, `pitboard doctor` says Credential Manager still holds Claude Code's login under
  storage v5, and no longer says to unlock a keychain for parked logins it has yet to delete or
  account for.

## [1.0.0-beta.7] - 2026-10-28

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Fixed

- On macOS, the Accounts window keeps working through a switch, and as a tool's accounts come
  or go, where macOS 27 could quit Pitboard while the list moved its rows.
- Pitboard for Windows started twice at once opens one window, where the second copy could
  quit with an error.

## [1.0.0-beta.6] - 2026-10-28

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Added

- `pitboard status`, its `--json` and the app show a Codex account's limits for one model under
  the model's name, as they show Claude Code's.
- `pitboard doctor` and the app's **Diagnostics** name each Codex setting that limits which logins
  Codex keeps, such as `forced_chatgpt_workspace_id`, and the accounts it rules out.
- `pitboard doctor` and the app's **Diagnostics** name a managed `forceLoginOrgUUID` of Claude
  Code's, and the accounts whose organisation it leaves out.
- `pitboard doctor` and the app's **Diagnostics** name a managed `forceLoginMethod` of Claude
  Code's set to `console`, under which Pitboard refuses a Claude Code sign-in.
- On macOS, Pitboard's refusals and `pitboard doctor` follow Claude Code's managed settings from
  a configuration profile too, as Claude Code does.
- A Codex switch on Linux names the ChatGPT app among what still runs Codex, and says to quit it
  and open it again.
- `pitboard watch install` has the system's own service manager run `pitboard watch` from each
  sign-in on, and `pitboard watch status` and `pitboard watch uninstall` check and remove it.
- `pitboard doctor` reports the watch service, and `pitboard uninstall` stops and removes it.
- `brew uninstall --zap` on either cask stops and removes the watch service, as it does daily
  renewal.
- `pitboard watch --help` and `pitboard watch install` say that Anthropic's terms may cover
  automatic switching and warm-ups, and link to what they say.
- The install script ends with the command to run next and, where your login shell is zsh and
  it installs into your home, the lines that make zsh load Pitboard's completions.
- The app's notification that a login was replaced outside Pitboard, and its notice in the
  window, offer **Sign In Again**.
- The app posts a notification once for each account whose saved sign-in can no longer be used,
  with **Sign In Again**.
- The app notifies you once a limit of the account in use reaches the share in **Settings**, 95%
  at first, before it runs out, with **Switch** where another account has room.
- The app's **Settings** link **Is this allowed?** under **When a limit reaches**, whatever it is
  set to.
- The macOS app's **Settings** says when Pitboard's notifications are turned off, with **Open
  Notification Settings**.
- The macOS menu bar mark carries a badge while the menu opens on something that needs
  attention.
- The Windows app's icon shows how much of its limit the account in use has left, none before it
  has a reading, and Windows' warning symbol while its menu opens on something that needs
  attention.
- The app's setup tips go on past a second account to what happens when a limit reaches 95%,
  with **Not Now**.
- The app offers **Use Pitboard with Codex** while Codex is installed and no Codex account is
  enrolled, and adds the account Codex is signed in to once you choose it.
- The macOS app's **Settings** take the share a limit is reached at in a field beside its
  stepper, once you press Return or leave the field.
- The macOS app's **Pitboard** menu offers **Check for Updates** while a window is open.
- The macOS app has an **Account** menu with what an account's shortcut menu offers, for the
  account selected, dimming what cannot be chosen now, and **Remove Account** on Command-Delete.
- The macOS app's **Edit** > **Copy** copies the email address of the account selected.
- The Windows app copies an account's email address with Ctrl+C on its row, and its shortcut
  menu shows F2, Del and Ctrl+C beside the items they do.
- After switching Claude Code by itself, the app's notification and its notice in the window
  offer **Switch Back** to the account it left, and no notification then says Claude Code wasn't
  switched until that limit resets.
- The macOS app's window has an inspector of the selected account, shown at first and hidden or
  shown with Control-Command-I: its email, each limit's reset and the time left to it, its
  sign-in, its warm-up with **Warm-Up Settings**, and what its shortcut menu offers.
- The macOS menu offers to sign in again to each account that needs it, above the accounts.
- The macOS app opens a welcome at its first launch, before the accounts, which says Pitboard
  lives in the menu bar, adds the account each tool has once you choose **Add…** and asks its
  name over the welcome, and keeps **Open Pitboard at Login** off until you turn it on.
- The macOS app's **Settings** > **Advanced** offers **Uninstall Pitboard…**, which deletes
  Pitboard's saved sign-ins and settings, then the app's own settings, login item and command line
  link, moves its caches, saved window state and account windows' website data to the Trash, as
  `brew uninstall --zap` does, and moves the app there too, or says how Homebrew removes a copy it
  installed.
- The macOS app's **Diagnostics** offers **Copy Report**, in its toolbar and the **Edit** menu,
  which copies the checks with email addresses and account identifiers hidden, and each check
  that did not pass offers what puts it right, such as **Sign In Again…**, or **Learn More**.
- The Windows app's **Diagnostics** offers each check's fix, or **Learn more**, beside it, and
  **Copy report** copies the checks for a bug report.
- An account's row in the Windows app opens on each limit with how long until it resets, the notes
  its row has no room for, its email with **Copy**, until when its saved sign-in is valid, its
  warm-up with **Warm-up settings**, and what its shortcut menu offers, such as **Open
  claude.ai**, **Sign in again…**, **Rename** and **Remove account**.
- The Windows app's commands, the buttons of its **Settings** and its welcome's **Get started**,
  and an account's shortcut menu have access keys.
- Narrator names each card of an opened account in the Windows app, says that **Copy** copies
  the email address, and names the tool each **Add** in the welcome is for.
- The Windows app's notices link **Learn more** where nothing in the app does something about
  them.
- A failure in the Windows app offers what to do about it as its button, such as **Sign in
  again…**, or links **Learn more**, and so does an account's note.
- The Windows app opens a welcome at its first launch, in place of its window: what Pitboard
  does, where its icon is with **Taskbar settings**, each tool found with **Add**, **Start when
  you sign in to Windows** and **Get started**.
- The Windows app's Jump List, on the taskbar and in **Start**, offers **Switch to** each account,
  **Add account…** and the account windows, and a notification says why a switch from there
  didn't happen.
- The Windows app's **Settings** > **Advanced** has **Uninstall Pitboard**, which asks first,
  deletes Pitboard's saved sign-ins and settings, then, in the copy its installer put there,
  uninstalls the app as **Settings** > **Apps** does.
- The macOS app offers Shortcuts the actions **Switch Account**, which asks before it quits
  ChatGPT, **Get Usage** and **Open Pitboard**, each with an App Shortcut, and on macOS 26 runs
  them from Spotlight.
- The macOS app has widgets for the desktop and Notification Center: one account's limits or the
  accounts in use, with a countdown to each reset, or every account it has room for, as the
  window lists them.
- On macOS 26, a control in Control Center or the menu bar shows an account, and how much of its
  fullest limit it has used or that it is in use, and opens Pitboard.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.17.0/pitboard_core/) shows the new one.
- **Breaking:** Pitboard refuses with `login_restricted` to switch Codex to a login that Codex's
  `forced_login_method`, `forced_chatgpt_workspace_id`, `allowed_login_methods` or
  `allowed_chatgpt_workspaces` rules out, since Codex would sign out of it and delete it, or leave
  it unused. Switch to an account those settings allow, or change them.
- **Breaking:** Pitboard refuses with `login_restricted` to switch Claude Code to an account of an
  organisation that a managed `forceLoginOrgUUID` leaves out, since Claude Code would refuse its
  login. Switch to an account of an organisation the setting names.
- **Breaking:** Pitboard refuses with `sign_in_pinned_to_console` to start a Claude Code sign-in,
  in `pitboard enroll --sign-in` and the app, where managed settings set `forceLoginMethod` to
  `console`, since Claude Code would make an Anthropic Console login Pitboard cannot enrol. Only
  whoever manages the computer can change the setting.
- **Breaking:** `--json` names every five-hour limit `session` and every weekly one `weekly_all`,
  or `weekly_scoped` for one model's, where it passed on `five_hour` and `seven_day` from Claude
  Code's status line, Anthropic's answer without `limits` and Codex. Match `kind` against
  `session` and `weekly_all` where a script matched `five_hour` and `seven_day`.
- The app adds an account as soon as you sign in to it, or choose the one a tool is signed in
  to, under a name from its email address, or `desktop` for Claude Desktop, and asks for a name
  after, where it asked for the name first.
- Clicking one of the app's notifications on macOS opens **Accounts**, or **Settings** on
  **Limits** for what switching or warming up by itself came to, and the Windows app opens the
  same.
- The app's **Switch** button on a notification no longer brings Pitboard to the front on
  macOS.
- The app's **Switch Claude Code automatically** is now **Switch Automatically**, one of three
  choices in **When a limit reaches** beside **Do Nothing** and **Notify Me**, and the app keeps
  switching where it switched before.
- Under **Switch Automatically**, the app notifies you of Codex at the share, since it never
  switches Codex.
- Under **Switch Automatically**, the app's notifications about Claude Code say only what
  switching came to, without the one at 100% that offered **Switch**.
- The app's **Switched to work** notice with nothing under its title goes once open Claude Code
  sessions have followed the switch.
- The Windows app's icon tooltip lists each account in use with its limits, after **Needs
  attention** while its menu opens on something to look at.
- The app's **Settings** say what switching, warm-up and keeping saved sign-ins fresh do in one
  sentence each.
- An account's shortcut menu leaves out **Warm Up Now** and **Sign In Again** while they cannot
  be chosen, where the Windows app dimmed them.
- **Open Pitboard** in the macOS app's menu no longer takes Command-0, which is **Actual Size**
  for an account's window.
- The macOS app's **Settings** has three panes, **General**, **Limits** and **Advanced**, and
  the Windows app's **Settings** the same three sections before **About**.
- A read that asks nobody warns with `in_use_unconfirmed` until Anthropic is first asked after an
  update from 0.9.0 or earlier, as `pitboard doctor` does, whatever Claude Code's config names.
- After the app switches Claude Code by itself, its notification and **Settings** say the
  account it left has used its share, as `pitboard watch` says it, where they said had used.
- `pitboard watch` says that no other account has room as it says every other reason it is not
  switching, after `Pitboard is not switching:`, as the app says it.
- The app and `pitboard use` say in one sentence, naming the account, why putting its login in
  place of a Claude Code login Anthropic refuses for good loses nothing, and `pitboard use`
  asks `Replace it?`.
- The app writes every sentence with curly apostrophes and contractions such as **isn't**, those
  it shares with the command line included, and without a terminal's backticks.
- `pitboard doctor` says why Pitboard leaves a Codex keychain store alone, and that Claude Code's
  config names somebody no store holds, in the words a refused switch uses.
- An account's row in the app says when its saved sign-in expires once three days or fewer are
  left, or its Claude Desktop sign-in may have lapsed, as `pitboard status` does.
- The app's notice that Pitboard set a login or its keys aside offers **Show Diagnostics**, which
  opens the checks that list it, where it said **This Mac lists it**.
- The app names a limit **5-hour** or **Weekly** beside its bar and says when it resets as a
  clock time, such as **Resets 3:45 PM** or **Resets Mon 9:00 AM**, where it said **resets in
  2h 05m**.
- The app's menu says an account's limits as **5-hour 42% used, Weekly 12%**, and only **5-hour
  limit reached, resets 6:46 PM** once one is reached.
- The app says **Switch**, **Remove Account**, **Cancel Switch** and **Clean Up**, where it said
  **Use**, **Forget**, **Give Up** and **Put Away**, and calls a parked login a saved sign-in.
- The app's **Settings** say **Keep Saved Sign-Ins Fresh** and **Warm-Up**, where they said
  **Renew parked logins daily** and **Warm up limits**.
- The app's notifications are titled in the system's case, such as **5-Hour Limit Almost
  Reached** on macOS, under the name of the tool they are about.
- What the app says went wrong names no `pitboard` command.
- The Windows app's icon menu names an account with how much it has used, or why it can't be
  switched to, as **work (42%)** or **old (sign-in expired)**, and the macOS menu names it
  alone, where both added its plan.
- The menu bar mark and the Windows icon flag that something needs attention while an account
  needs a sign-in.
- An account's row offers **Sign In…** where it said **Sign In Again…**.
- The app's **Clean Up** sheet, its notices, and the questions before **Remove Account** and
  **Cancel Switch** say one sentence each.
- The app's checks of the machine say what each found in the app's words, under the tool they
  are about, and show a check that passed only where it says something to look for.
- The Windows icon's tooltip goes on in lower case after an account's name, as **work: weekly
  18% used**.
- The macOS app's window shows only the accounts, and **Diagnostics**, where **This Mac** was,
  and **Activity** open as windows of their own from the **Window** menu.
- The macOS app draws only **Remove Account**'s answer in red, where every question's answer was.
- The macOS app's window lists each account as its name, its plan, a line for each limit and
  at most one line about what needs doing, under the notices and the tip, which no longer sit
  among the accounts.
- The macOS menu's items carry no symbols or tooltips, and the checkmark is its only mark.
- The app's **Add Account** offers only the tools Pitboard found, and where it found none, says
  how to install Claude Code.
- The app's sheet says one sentence while you finish signing in in your browser.
- Adding or signing in again to a Claude Desktop account lists what to do in three steps, with
  **Continue**, where the app said it in a paragraph.
- The macOS app's sheets put their title and one sentence over their fields, and Cancel and the
  button that does what they are for in a bar of their own, and fit what they show.
- The macOS app's **Name This Account** says **Done**, and its **Cancel** keeps the name the
  account was added under.
- The macOS app no longer draws **Clean Up** as destructive.
- The macOS app's alerts and sheets that say something went wrong offer what to do next, such
  as **Sign In Again…** or **Learn More**.
- An account's row in the macOS app offers what to do about its note, such as **Sign In Again…**
  for a saved sign-in about to expire, or **Learn More**.
- The macOS app's **Settings** open in the middle of the screen, where they opened at its top.
- The macOS app's **Settings** name each setting in title case, such as **Open Pitboard at Login**
  and **Menu Bar Shows**, and show the version under **Updates**.
- The macOS app's **Settings** > **Limits** lists **At** under **When a limit reaches**, and leaves
  it out for **Do Nothing**.
- The macOS app's **Settings** > **Advanced** shows the command line under **Command Line** as its
  **Path**, where it said **In your terminal**.
- The Windows app's window has a title bar of the standard height and a compact pane with
  **Accounts** and **Settings**, and opens at 960 by 680.
- The Windows app's **Activity** and **This PC**, now **Diagnostics**, open from **Settings** >
  **Troubleshoot**, with a back button in the title bar, and Activity's last column is **By**.
- The Windows app shows each account as a row with its name, its plan, a line for each limit and
  at most one note, and **In use** or its button at its end, its bars in the accent color until a
  limit runs low.
- The Windows app shows its setup tips as a teaching tip beside **Add account** where they are
  about adding one, and holds them back while a notice or a dialog is up, where they were a bar
  above the accounts.
- A Windows notification's **Sign in again…** ends with an ellipsis, as a command that opens a
  dialog does.
- The Windows app's icon is drawn dark on a light taskbar and white on a dark one, as Windows' own
  icons are, and follows a contrast theme's text colour, where it was a dark board on both.
- The Windows app's icon menu opens on **Open Pitboard** and ends with **Exit**, as Windows'
  guidance orders it, and says **Install Pitboard 1.2.0…** in place of **Check for updates** once
  an update is found.
- The Windows app's questions answer Enter with their verb, drawn as the accent button, except
  **Uninstall Pitboard?**, which opens on **Cancel**, and a failure's next step sits beside
  **Close**.
- A question or failure that comes while the Windows app's dialog is up takes the dialog over
  until it is answered, and the dialog then goes back to its step, where it was a bar inside it.
- The Windows installer starts Pitboard, which opens its welcome, once a first install other than
  a quiet one is done, where it started Pitboard only after an update.
- The Windows app's **Settings** shows each setting with its icon, as Windows Settings does, says
  what **Start when you sign in to Windows** is for, and names the version under **Version**
  beside **Check now**.
- The Windows app's **Settings** dims **At** while nothing happens when a limit reaches it, says
  what a warm-up does under **Warm-up** with its hours beside it, and links **Is this allowed?**
  without a sentence on the terms before it.
- The Windows app's **Settings** calls the card that says where `pitboard` is **Command line**,
  where it said **In your terminal**.

### Removed

- The macOS app's **Settings** no longer say that Anthropic's terms may cover automatic switching
  and warm-ups before **Is this allowed?**.
- The app no longer shows a tip to name the account a tool is signed in to: its row offers
  **Add**.
- The app no longer marks a limit's pace or says when a limit runs out at it: `pitboard status`
  still shows both.
- The app's account menu no longer offers **Warm Up Automatically**: **Settings** > **Limits**
  turns each account's warm-up on and off.
- The app's **Settings** no longer show **Renew Now**, **Runs** or **Scheduled in**: the app
  refreshes saved sign-ins as it reads usage, and `pitboard renew` and `pitboard schedule status`
  keep both.
- The Windows app no longer switches to an account on a double click of its row: Enter on the row
  or its button does.
- The Windows app's icon menu no longer lists **Refresh** or the notices, which the window has,
  and leaves out an account window that can't open yet, where it dimmed it.

### Fixed

- Pitboard adds and switches a Claude Desktop account whose `oauth:tokenCacheV2` holds its
  tokens while `oauth:tokenCache` stays emptied, as Claude 3.6556.2 leaves them after a sign-in,
  where it said Claude had not finished signing in.
- On Windows, Pitboard reads Codex's requirements from the file the policy `RequirementsPath` in
  `HKLM\SOFTWARE\Policies\OpenAI\Codex` names, as Codex 0.164.0 does, before it switches Codex.
- Pitboard renews a parked Codex login at the issuer and as the client Codex 0.164.0 records in
  it, instead of always as Codex's own client.
- Pitboard takes no numbers from an OpenAI usage answer that names another account than the
  Codex login it asked about.
- Pitboard keeps a parked Codex login that OpenAI refuses to renew as another client than its
  own, and says why, instead of dropping it.
- A Codex switch names Codex's background app server where it runs from the standalone package
  an older Codex left, by the process ID Codex records for it, and says to restart it, instead of
  counting it as a `codex` session.
- Pitboard warns with `auth_overridden`, and the automatic switch holds back, while
  `CLAUDE_CODE_USE_MANTLE`, managed settings that require the Cloud gateway, or an Anthropic
  profile named in the environment or in the `env` of Claude Code's settings or `~/.claude.json`
  make Claude Code sign in another way.
- Pitboard starts Claude Code's sign-in in a folder of its own, as it starts Codex's, so a
  project's `.claude/settings.json` in the folder you run Pitboard from no longer reaches it.
- On Windows, Pitboard removes its `signin` folder as a Codex sign-in ends, instead of leaving it
  until the Firefox window the sign-in opened closes.
- On Linux, Pitboard and its install script work as root where root owns every folder they write
  in, as on a server whose only user is root, and refuse only under `sudo` or as root in a folder
  another user owns.
- `pitboard --help` wraps to the terminal, lists the commands in the order you use them and
  ends with three examples.
- Where a login file behind the keychain or Credential Manager keeps running Claude Code
  sessions on their account, `pitboard use` says that `pitboard stow` puts it away, instead of
  sending you to `pitboard doctor`.
- On a Linux that systemd did not start, as in many containers, `pitboard schedule install`
  refuses with `schedule_unsupported` and `pitboard schedule status` says why, instead of a
  `home_unwritable` error that named `systemctl`.
- Shell completions leave out `pitboard renew --scheduled`, which only the daily renewal
  schedule runs.
- Shell completions leave out `pitboard manpage`, as `pitboard --help` does.
- `pitboard enroll --sign-in` checks what would refuse a Claude Code or Codex sign-in before it
  says the sign-in opens, instead of after.
- On Windows, `pitboard doctor` says where Codex keeps its home among Codex's checks, instead
  of under a second Codex heading above Pitboard's own.
- The app marks an account whose saved sign-in Anthropic or OpenAI refused **Sign-in no longer
  works** and offers **Sign In Again**, in place of a switch to a sign-in that no longer works.
- The macOS app selects an account when you click one of its usage bars, where the click
  selected nothing.
- On Windows, an update of the app leaves a file in use to be replaced at your next restart,
  instead of restarting Windows by itself.
- While the app or `pitboard watch` switches Claude Code by itself, the other waits for that
  switch and says where it went, instead of saying the account in use is tried again in a
  minute.
- The app counts a limit whose reset time has passed as back, as the command line does, and no
  longer calls it used up, notifies you of it or offers a switch away from it.
- The app notifies you of a warm-up that came to nothing once for each account and reason until
  that account warms up, as `pitboard watch` says it, where a run of Claude Code that failed in
  other words, or another account warming up, had it notified again.
- The app says why it could not cancel a Claude Desktop switch that did not finish, whose saved
  sign-in it could not look at, as the command line does.
- `pitboard doctor` says how long the Claude Code login in use has left as it says a parked
  login's, says when it has expired, and no longer warns that a login whose expiry is not known
  expires soon.
- The macOS app points a daily renewal schedule whose `pitboard` is gone at its own command line
  as it starts, as the Windows app does.
- `pitboard status` says `login refused` and the command that signs in again beside an account
  whose parked login Anthropic or OpenAI refused, and its `--json` does not count that account as
  one to switch to, as the app does not.
- `pitboard doctor` fails a stored Claude Code login that is not a JSON object, as a switch
  refuses it, where it said nobody was signed in.
- The app names an account whose name from Pitboard 0.1 holds a slash, such as `team/a`, by its
  whole name, as the command line does, where it said only what came after the slash.
- The app keeps what a switch said, its countdown and its warnings, past the read after it when
  another tool has an account of the same name, where that read put it away.
- On Windows, a switch to a Claude Code login too large for one Credential Manager item goes
  through while another program reads Credential Manager, where it could be undone as
  unfinished.
- On Windows, the app, the status line and `pitboard status` no longer show no accounts for a
  moment while another Pitboard run saves its list of accounts.
- `pitboard doctor` reads the Claude Code login in use once, so its checks of that login agree
  where Claude Code renews it while they run.
- The status line no longer waits for the disk after each response, which took it past half a
  second on a busy Windows disk.
- `pitboard warm` and `pitboard uninstall` on Linux, which has no app, say only `pitboard watch`
  warms up accounts, where they named the app too.

## [1.0.0-beta.5] - 2026-10-23

### Changed

- Pitboard says to open Claude when a Claude Desktop change finds Claude's Reset App Data
  waiting to delete its data folder, instead of asking you to update Pitboard.

### Fixed

- Pitboard adds and switches Claude Desktop accounts with Claude 3.1623.0 and later, and
  leaves the names it does not move where Claude keeps them, such as `SharedStorage` and
  `design`, instead of refusing each name it has not read.
- Pitboard switches Claude Desktop accounts beside a `Claude-3p` folder that Claude does not
  run from, such as one an earlier build left holding only `claude_desktop_config.json`.

### Security

- Pitboard's HTTPS uses rustls-webpki 0.103.16, which fixes RUSTSEC-2026-0382.

## [1.0.0-beta.4] - 2026-10-20

### Added

- Pitboard warms up Claude Code accounts on Windows, from `pitboard warm`, `pitboard watch` and
  the app.
- Where Windows' Startup settings turned Pitboard off, the Windows app's **Start when you sign in
  to Windows** offers **Open Startup settings**, and reads the setting again as you come back to
  the window.
- The Windows app's **Settings** says when Windows turned Pitboard's notifications off, or every
  app's, and offers **Open notification settings**.
- The Windows app's window opens Pitboard's help with F1, and its **About** links to it.
- The Windows app's menu shows each account's most used limit after its name, as in
  **work · Max 20x · 42%**, where the menu bar app shows the account's limits under it.
- On Windows, an account's window closes with Ctrl+W, and its toolbar takes Alt+Left, Alt+Right
  and F5 or Ctrl+R for **Back**, **Forward** and **Reload**, as its page does.
- The Windows app installs the PowerShell completions, as `completions\pitboard.ps1` in its
  folder.
- On Windows, **This PC** names the last notification Windows refused to show, with when and
  the error it gave, until the next one is posted.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.16.0/pitboard_core/) shows the new one.
- On Windows, an account's window shows its page's title before the account's label.
- On Windows, a download goes on after you close its account's window, as on macOS, and
  opening that window again before the download ends brings back the one you closed.
- Pitboard says, as it does for `ANTHROPIC_API_KEY`, when a token in
  `/home/claude/.claude/remote/.oauth_token` or `.api_key` beside it signs Claude Code sessions
  in instead of the stored login, looking at the root of each fixed drive on Windows, and warms
  up no account while `.api_key` holds a key.

### Removed

- **Breaking:** On Windows, `pitboard doctor` has no `warm_up` check, and nothing refuses with
  `warm_up_unbuilt`, since warm-ups run there. A script that looks for either can stop.

### Fixed

- On Windows, Narrator reads a note that takes another's place in an account's window.
- Under a Windows contrast theme, the Pitboard window's minimize, maximize and close buttons
  take the theme's colours, where they stayed black or white.
- After a change of display scale, Pitboard for Windows loads its notification area icon again
  at the size the new scale asks for.
- On Windows, a beta of the app checks for updates only once a full release of Pitboard for
  Windows is out, and dims **Check now** until then, instead of ending each check in an error.
- Uninstalling the Windows app turns off daily renewal where its task runs the app's own
  `pitboard.exe`, and leaves a task that runs another copy, such as Scoop's.
- On Windows, Pitboard removes the temporary files a killed run left behind, each of which can
  hold a whole login, as it does on macOS and Linux.
- On Windows, Pitboard says to run `claude.cmd` or `codex.cmd` where npm installed the tool,
  since Windows PowerShell refuses a bare `claude` or `codex` there by default.
- On Windows, `pitboard doctor` names the Claude Code and Codex builds Pitboard's facts for
  Windows were read from, not the macOS ones.
- On Windows, Pitboard says to restart Codex's background app server from a terminal that is
  not elevated, since Codex refuses to start it from an elevated one.
- On Windows, `pitboard doctor` says a switch changes the login of a Codex in WSL that uses
  the Windows Codex home, where it said every tool in WSL keeps a login of its own.

### Security

- A switch parks Claude Code's `cloudSessionsOauth` and `trustedDeviceEnrolledAfterRefusalAtMs`
  with the outgoing account's login, and no longer leaves them for the incoming account.

## [1.0.0-beta.3] - 2026-10-19

### Changed

- A Claude Desktop switch moves Claude's preview browsers, the Microsoft 365 connector's
  sign-ins and the session windows with the account, since Claude clears them only when it
  sees another account sign in.

### Fixed

- Pitboard adds and switches Claude Desktop accounts again with Claude 2.42304.0, whose data
  folder holds names earlier builds did not make, such as `GPUPersistentCache`.

## [1.0.0-beta.2] - 2026-10-19

### Changed

- Inside WSL, `pitboard doctor` says Pitboard for Windows switches the Claude Code and Codex
  installed on Windows.

### Fixed

- The Windows app finds the command line its installer puts beside it, so **Renew parked logins
  daily** turns on, and **In your terminal** says that `pitboard` updates with the app.
- `pitboard doctor`, **This Mac** and **This PC** leave out the `Claude Code daemon` and
  `what a session authenticates with` checks where Claude Code is absent, as they leave out its
  other checks.
- On Windows, the help of `pitboard warm`, its commands and `pitboard watch` no longer promises
  warm-ups, which are not available there.
- On Windows, the help of `pitboard stow` names Credential Manager instead of the keychain.
- On Linux and Windows, `pitboard repair` says why it left a parked login alone without naming a
  keychain, which holds no parked login there.

## [1.0.0-beta.1] - 2026-10-18

### Added

- The command line runs on Windows 11 24H2 and later, on x64 and ARM64, and switches Claude Code
  and Codex accounts there.
- The Windows app switches Claude Code and Codex accounts from the notification area, and installs
  per user from an MSI for x64 or ARM64.

### Changed

- **Breaking:** `pitboard uninstall` refuses with `pitboard_open` while the Pitboard app is open,
  instead of deleting a directory the app makes again. Quit the app, then run it again.

### Fixed

- `pitboard use` and **Use** put an account's login in place where nothing is signed in to
  Claude Code or Codex yet, as on a new computer after adding the first account, instead of refusing
  with `live_credential_absent`.
- The app's notice that a Claude Code or Codex login was replaced outside Pitboard points at the
  account's **Sign In Again…** button instead of naming a command.
- `pitboard doctor`, **This Mac** and **This PC** warn instead of failing where Claude Code has
  never run, so a new computer with nothing enrolled no longer reads as broken.
- `pitboard doctor`, **This Mac** and **This PC** show Codex's checks once Pitboard finds `codex`,
  before Codex has run for the first time.

## [0.15.3] - 2026-11-15

_On macOS, an update may take away a widget or control you placed, which then needs adding
again._

### Changed

- `pitboard doctor` warns that nothing is signed in, instead of failing its credential store
  check, where Claude Code's config names an account and no login is stored.

### Fixed

- Pitboard switches Claude Code to an account where no login is stored and Claude Code's config
  still names the account that was signed in, as a sign-out in another session leaves it, where
  it refused every switch with `live_credential_elsewhere`.
- `pitboard use` puts an account's login in place where nothing is signed in to Claude Code or
  Codex, where it refused with `live_credential_absent`.
- Pitboard shows nobody in use where Claude Code holds no login, whatever its config still names.
- A Claude Code login Pitboard renews keeps the earlier of its end date and the one Anthropic
  gives, as Claude Code 2.1.325 does, so a parked login is no longer shown as good past its end.

## [0.15.2] - 2026-10-28

### Fixed

- Pitboard adds and switches a Claude Desktop account whose `oauth:tokenCacheV2` holds its
  tokens while `oauth:tokenCache` stays emptied, as Claude 3.6556.2 leaves them after a sign-in,
  where it said Claude had not finished signing in.

## [0.15.1] - 2026-10-23

### Changed

- Pitboard says to open Claude when a Claude Desktop change finds Claude's Reset App Data
  waiting to delete its data folder, instead of asking you to update Pitboard.
- A Claude Desktop switch moves Claude's preview browsers, the Microsoft 365 connector's
  sign-ins and the session windows with the account, since Claude clears them only when it
  sees another account sign in.

### Fixed

- Pitboard adds and switches Claude Desktop accounts with Claude 2.42304.0 and later, Claude 3
  included, and leaves the names it does not move where Claude keeps them, such as
  `GPUPersistentCache`, `SharedStorage` and `design`, instead of refusing each name it has not
  read.
- Pitboard switches Claude Desktop accounts beside a `Claude-3p` folder that Claude does not
  run from, such as one an earlier build left holding only `claude_desktop_config.json`.

### Security

- Pitboard's HTTPS uses rustls-webpki 0.103.16, which fixes RUSTSEC-2026-0382.
- A switch parks Claude Code's `cloudSessionsOauth` and `trustedDeviceEnrolledAfterRefusalAtMs`
  with the outgoing account's login, and no longer leaves them for the incoming account.

## [0.15.0] - 2026-10-17

### Added

- Inside WSL, `pitboard doctor` says that Pitboard switches the Claude Code and Codex installed
  in that Linux, and Codex on Windows too where both use one home on a Windows drive.
- A switch from a Claude Code login whose refresh token Anthropic refuses for good asks to put the
  account's login in its place, with **Replace** in the app and `pitboard use --yes`.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.15.0/pitboard_core/) shows the new one.
- **Breaking:** Some failures get a code of their own: `live_login_refused` where `pitboard use`
  said `session_expired` for a login Anthropic no longer accepts, `account_on_hold` where it said
  `identity_unverifiable` or `renewal_failed`, and `refused` where `error.cause` and `stale` said
  `server_error`. Branch on the new codes where a script reads the old ones.
- **Add Account** offers every tool Pitboard handles, and says under a tool it cannot find what
  to install, with a link, instead of failing once you click **Sign In**.
- The app looks for Claude Code and Codex each time **Add Account** or **Sign In Again** opens
  and when Pitboard comes to the front, so a tool installed while it runs is found.

### Fixed

- **This Mac** says the times its checks name on your Mac's clock, as **Checked at** does,
  instead of always in 24 hours.
- Pitboard reads and writes Claude Code's `~/.claude.json` where an empty `.config.json` sits
  in Claude Code's config directory, as Claude Code does.
- `pitboard uninstall` and `pitboard doctor` name the Pitboard directory in use, such as one
  `PITBOARD_HOME` names, instead of always `~/.pitboard`.
- `pitboard uninstall` keeps Pitboard's directory while a warm-up runs in it, as `warming_up` in
  `--json`, and names what it could not remove, as `home_kept_by`.
- The app refuses a name with a space or a `/` as you enter it, as the command line does, instead
  of enrolling `my work` or failing on `codex/codex/work`.
- A failure in an account dialog goes once you change the name or the tool.
- Pitboard reads a Codex login again for a moment when it catches Codex rewriting it, instead
  of calling it unreadable.
- `pitboard uninstall` deletes a login a stopped sign-in left in the keychain, instead of
  leaving it there with nothing to name it.
- On Linux, Pitboard finds Claude Code's `.credentials.json` and its locks where
  `CLAUDE_CONFIG_DIR` spells an accent decomposed, as Claude Code does.
- `pitboard doctor` quotes the path in the `rm` it gives for a login file it could not read, so
  the command deletes that file where its path has a space.
- When Anthropic or OpenAI refuses a request, Pitboard says the reason and request id they gave,
  instead of only the status code.
- A refusal that asking again would not change says to sign in again, with `refused` as its
  cause, instead of telling you to check the connection.
- A switch that cannot confirm whose login is parked for the account switched to says so, instead
  of saying it could not tell which account is signed in.
- Pitboard keeps the parked login of an account Anthropic has put on hold, instead of dropping it
  as no longer accepted.
- The automatic switch passes over an account whose parked login Anthropic will not name or renew,
  or whose account is on hold, as it passes over one whose login Anthropic refuses.
- A sign-in Pitboard cannot identify says to sign in again through Pitboard, instead of with
  `claude`.
- Pitboard tells whose a Claude Code login is by asking Anthropic which account and organisation it
  is, as Claude Code does, so a switch between accounts you added works when Anthropic refuses the
  login's profile.
- A Claude Code login Pitboard cannot identify gets its own row saying why, instead of the window
  saying **No accounts** while Claude Code is signed in.
- An account you add while Pitboard cannot identify the login in use says it was parked, not put
  in use, on a first run too.
- **This Mac** names each check in sentence case, starts what a check says with a capital and
  shows commands without backticks.
- The app shows a failure or warning it has no words of its own for as a sentence, with a
  capital, a full stop and no backticks.
- `pitboard doctor` and **This Mac** say to install Claude Code where it is missing, not to run
  `claude`.
- On Linux, `pitboard doctor` notes the Claude Desktop accounts in a Pitboard directory brought
  from a Mac, which nothing there changes, instead of failing its Claude data folder check.

### Security

- Pitboard's HTTPS uses rustls 0.23.46, which fixes RUSTSEC-2026-0346, -0347, -0348 and -0349.

## [0.14.0] - 2026-10-14

### Added

- Pitboard switches [Claude Desktop](https://docs.usepitboard.com/guides/claude-desktop)
  accounts on macOS with `pitboard use desktop/<label>`, while Claude is closed.
- `pitboard enroll desktop/<label>` adds the account Claude is signed in to.
- `pitboard enroll desktop/<label> --sign-in` parks the account Claude is signed in to and adds
  the one you sign in to inside Claude.
- The app adds, switches and signs in again to Claude Desktop accounts, and asks before it quits
  Claude.
- `pitboard status` says when Pitboard last read a Claude Desktop account in use, and when a
  parked one's sign-in may lapse.
- `pitboard doctor` checks Claude Desktop under a heading of its own.
- `pitboard abandon` gives up an interrupted Claude Desktop move.
- `pitboard repair` gives a Claude Desktop account back its parked login.
- `pitboard adopt` sets aside a Claude Desktop login parked on another Mac.
- **Copy Link** in the sign-in dialog copies the sign-in page's address, to paste into another
  browser or browser profile.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.14.0/pitboard_core/) shows the new one.
- The account index is schema 8, which earlier versions cannot read, so update the command line
  and the app together.
- `pitboard uninstall` refuses while Claude is signed out and a Claude Desktop login is parked
  or set aside.
- With no account enrolled, `pitboard status` says it found no Claude Code login, not that
  nothing is signed in.
- With no account enrolled, `pitboard status` says how to enrol a Codex account and, on macOS, a
  Claude Desktop one.
- A switch that quits the ChatGPT app waits until the `codex` running inside it has quit too.
- **Open Sign-In Page** in the sign-in dialog is renamed **Open**.
- The `pitboard` cask's caveats link [Upgrade from 0.3.0 or
  earlier](https://docs.usepitboard.com/install/upgrade-from-0-3-0) in place of the commands
  that remove 0.3.0's formula.

### Fixed

- The [status line](https://docs.usepitboard.com/guides/status-line) shows a Team seat's
  five-hour limit alone, where it printed `?` for a weekly limit the seat does not have.
- `pitboard uninstall`'s question says the other accounts need signing in again, not a browser
  sign-in.
- A refused change says the interrupted switch it finished or undid before the refusal, not
  after it.
- While `CLAUDE_CODE_CUSTOM_OAUTH_URL` is set, `pitboard abandon` refuses only where a Claude
  Code switch is interrupted.

## [0.13.0] - 2026-10-13

### Added

- Pitboard can [warm up](https://docs.usepitboard.com/guides/warm-up) a Claude Code account:
  once its five-hour limit resets, Claude Code sends one short message so the next window starts
  at once.
- `pitboard warm on <account>` and **Settings** > **Limits** turn warm-ups on.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.13.0/pitboard_core/) shows the new one.
- The automatic switch and the offer when an account runs out prefer an account with no weekly
  limit for all models, such as a Team seat.
- **Settings** has a **Limits** pane, with the automatic switch and warm-ups that were under
  **General**.
- **Settings** has a **Renewal** pane, with daily renewal and **Renew Now**.
- The app's icon and menu bar mark are a pit board with its top row lit, replacing three bars
  and a speedometer.

### Fixed

- **Settings** fits on screens as small as 1024 x 768: it opens at the top of the screen, and a
  long pane scrolls.

## [0.12.0] - 2026-10-12

### Added

- Each account shows its plan, such as `Max 20x` or `Pro`, in the app, the menu and `pitboard
  status`, and as `plan` in `--json`.
- An [install script](https://docs.usepitboard.com/install), `curl -fsSL
  https://usepitboard.com/install.sh | sh`, puts `pitboard` in `~/.local/bin` on macOS and Linux
  and edits no shell profile.

## [0.11.0] - 2026-10-10

### Changed

- **Breaking:** `pitboard forget`, `stow` and `uninstall` stop with `confirmation_needed` where
  they cannot ask, such as from a script, unless given `--yes`.
- **Breaking:** `--json` no longer implies `--yes`.
- The account index is schema 7, which earlier versions cannot read, so update the command line
  and the app together.
- When Anthropic no longer accepts the Claude Code login in use, Pitboard marks the account
  `login_refused` and says to sign in again with `claude`.

### Fixed

- A switch, `pitboard stow` and the automatic switch no longer stop on an expired Claude Code
  access token, and renew it as Claude Code would.
- An interrupted `pitboard stow` no longer loses a login it renewed.

## [0.10.0] - 2026-10-10

### Added

- On macOS, `pitboard stow` and **Put Away** put away a Claude Code login left in
  `~/.claude/.credentials.json`, parking it if Pitboard has none.
- Pitboard warns with `config_names_another` when Claude Code's config names another account
  than the one whose login is stored.
- Pitboard warns with `in_use_unconfirmed` when Claude Code's config has named another account
  since Anthropic last identified the stored login.
- `pitboard doctor` has an `in use` check.
- `pitboard use` on the account in use, and **Update Claude Code's Config** in the app, write
  that account into Claude Code's config.
- `pitboard log` records why the automatic switch did not switch, as `auto-stay`, which
  **Activity** shows as **Automatic switch not made**.
- `pitboard watch --json` has the event `waiting`, and more fields on `idle`, `no_room` and
  `skipped`.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.10.0/pitboard_core/) shows the new one.
- **Breaking:** `pitboard watch --json` reports `switch_interrupted` and `custom_oauth_endpoint`
  with the new event `not_watching`, not with `skipped`.
- The account index is schema 6, which earlier versions cannot read, so update the command line
  and the app together.
- While `~/.claude/.credentials.json` is behind the keychain on macOS, every read warns with
  `fallback_login`.
- While `~/.claude/.credentials.json` is behind the keychain on macOS, a switch says running
  sessions keep their account until they renew their login or restart.
- The app and `pitboard watch` say once why Pitboard is not switching.
- The app decides whether to switch every 30 seconds, as `pitboard watch` does.
- **Switch when a limit reaches** shows which account the automatic switch watches.
- After a failed switch, the automatic switch waits a minute, doubling up to 15 minutes, before
  it tries again.
- The status line labels a session's usage `work?` or `?` while it cannot be sure whose it is.

### Removed

- **Breaking:** `pitboard status --json` no longer gives `"source": "claude_code_cache"`, since
  Pitboard no longer reads Claude Code's usage cache.
- **Breaking:** `pitboard doctor` no longer has the `usage_cache` check.
- Pitboard no longer has the error code `switch_overtaken`, which it never printed.

### Fixed

- A sign-in outside Pitboard that replaces the login of the account in use shows as `login
  replaced outside Pitboard`, not `nothing parked`.
- An account just switched to no longer shows the previous account's usage.
- Numbers filed under the wrong Claude Code account go at that account's next answer from
  Anthropic.
- The status line files a session's usage under the account the numbers belong to.
- The app no longer offers an account whose reading may leave out a limit the account in use
  has.
- The automatic switch and the app's offer can choose an account with fewer limits, such as a
  Team seat.
- The automatic switch switches at the share the menu shows, so 95% shown counts as 95%.
- Every front end rounds a half up and changes colour at 70% and 90%.
- Pitboard takes the account in use from what Anthropic last said of the stored login, not from
  Claude Code's config.
- The automatic switch identifies the stored login before it decides, and when it cannot tell,
  it decides nothing and says so.
- The automatic switch judges every limit of the account in use.
- The automatic switch says and records each reason it does not switch once.
- A Claude Code switch no longer leaves the account switched from with a refused login when a
  session renews it at the same moment.
- The app and `pitboard watch` see a change made in the same second as the last one, such as a
  `pitboard use` in a terminal.
- The app and `pitboard watch` no longer report a switch that another `pitboard` is making as
  interrupted.
- A login too large to pass without the argument line, under `PITBOARD_NO_ARGV`, counts as one
  of the automatic switch's three attempts.

## [0.9.0] - 2026-10-08

### Added

- On macOS, `pitboard doctor` and each Claude Code change warn with `fallback_login` when
  `~/.claude/.credentials.json` holds a login besides the keychain's, which [Claude Code over
  SSH](https://docs.usepitboard.com/troubleshooting#claude-code-over-ssh-uses-another-account)
  uses.
- `pitboard status`, the app and, as `▲` or `▼`, the status line compare each limit's use with
  an even [pace](https://docs.usepitboard.com/concepts/usage#pace) to its reset, such as `27%
  over pace`.
- `--json` gives each limit's `pace`.
- `pitboard status --json` gives each account's `organization_uuid`, the Claude organisation its
  login belongs to.

### Changed

- **Breaking:** A keychain locked where it cannot ask for its password stops a command with
  `credential_store_locked`, not `credential_store_unreadable`. A script that checks for the old
  code should check for both.
- The account index is schema 5, which earlier versions cannot read, so update the command line
  and the app together.
- How long the account in use lasts follows its limits' paces, as in `weekly limit runs out in
  11h 05m at this pace`.
- Accounts not in use no longer say how long they last.

### Removed

- Pitboard no longer keeps `readings/` in its directory, and deletes the files it wrote there.

### Fixed

- `pitboard doctor` and **This Mac** report a locked keychain once, as a failed `credential`
  check, not as parked logins that need a new sign-in.
- While the login in use cannot be read, the account Pitboard last switched to shows `login
  could not be read`, not **Needs signing in again**.
- Pitboard enrols one person's Claude accounts in two organisations, such as a claude.ai plan
  and a Team plan, as two accounts, where it refused the second.

## [0.8.0] - 2026-10-08

### Added

- Pitboard can [switch Claude Code
  automatically](https://docs.usepitboard.com/guides/automatic-switching) once any limit of the
  account in use reaches a share you choose.
- `pitboard watch` switches Claude Code automatically while it runs in a terminal, whatever the
  app's setting.
- `pitboard watch` takes `--at` for the share it switches at, `--once` to decide once and exit,
  and `--json` for one event per line.
- **Settings** > **General** has **Switch Claude Code automatically**, off by default, with the
  share it switches at; the app switches only while open.
- The app posts a notification for each automatic switch and for what stops one.
- `pitboard doctor` and **This Mac** have a `network` check that names the proxy Pitboard's
  requests go through, and warns about a SOCKS proxy or a proxy variable it cannot read.
- The daily renewal schedule goes through the proxy of the Pitboard that installed it.
- `pitboard doctor`'s `schedule_proxy` check warns when the schedule's proxy differs from yours.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.8.0/pitboard_core/) shows the new one.
- **Breaking:** On macOS and Linux, Pitboard [changes nothing as
  root](https://docs.usepitboard.com/troubleshooting/refused-changes#pitboard-changes-nothing-as-root)
  or with `sudo` and stops with `elevated`, though `pitboard status` still answers as with
  `--offline`. Run it as yourself.
- **Breaking:** Pitboard refuses SOCKS proxies: while `ALL_PROXY`, `HTTPS_PROXY` or `HTTP_PROXY`
  names one, requests fail as `unreachable` unless `NO_PROXY` names their host.
- **Breaking:** `pitboard schedule install` and **Renew parked logins daily** refuse with
  `schedule_not_default_home` while `PITBOARD_HOME` names a directory other than `~/.pitboard`.
  Unset `PITBOARD_HOME` to turn it on.
- On Windows, `pitboard` builds and refuses every command but `--version`, `--help`,
  `completions` and `manpage` with `windows_not_released`.
- The product is called Pitboard, with a capital P, and the `pitboard` command and every key it
  reads or prints stay the same.
- `pitboard status` names a limit that is not a whole number of hours by its minutes or seconds,
  such as `90m`.
- The app writes spans as `pitboard status` does, such as **resets in 2h 05m**.
- The app says **resetting now** once a reset is due.
- Under a minute, `pitboard status` says `about to run out` or `resets any moment`, as the app
  does.
- `pitboard doctor` sums up in the same words as **This Mac**, and `pitboard renew` as **Renew
  Now**.
- The command line runs the `claude` or `codex` that `PITBOARD_CLAUDE` or `PITBOARD_CODEX`
  names, as the app does.
- `pitboard doctor` reports the build of the `claude` or `codex` that `PITBOARD_CLAUDE` or
  `PITBOARD_CODEX` names.
- An empty `PITBOARD_CLAUDE` or `PITBOARD_CODEX` names nothing.
- Pitboard reads a few rare shared links differently, such as `ｃ%EF%BD%8Caude.ai`, which it now
  takes for claude.ai.
- The app's preferences, such as the tools you said **Not Now** to, follow `PITBOARD_HOME`.
- The app posts that the account in use has run out once per reset, even across relaunches.
- The app updates text that depends only on the time, such as **used up until 14:05**, once a
  minute.
- The app's settings update what they offer each time they are shown.
- The **Activity** list names a switch **Switch**, where it said **Use**.
- When the app cannot read its record of the account windows, it deletes no window's data and
  never writes over the record.
- `--json` output is ASCII only, with other characters as `\u` escapes that a JSON parser reads
  as before.
- Pitboard's own Codex sign-ins keep the new login in `auth.json`, even when a Codex config
  chooses the keychain.
- `pitboard doctor` and **This Mac** say which setting chose Codex's login store, such as `file
  (Codex's default)`.

### Fixed

- **Breaking:** With `HOME`, `PITBOARD_HOME` or `CLAUDE_CONFIG_DIR` empty or relative, or
  `CODEX_HOME` relative, Pitboard refuses every command but `completions`, `manpage` and
  `doctor` with `home_not_absolute`. Set a full path or unset the variable.
- When the account in use runs out, the app offers only an account with room in every limit.
- Where Pitboard cannot list running processes, a Codex switch, or a sign-in that puts a new
  login in use, warns with `sessions_unknown`.
- Pitboard reads Codex's login store from every config layer Codex reads, such as `/etc/codex`
  and managed preferences.
- Codex changes stop with `live_store_unsupported` where a Codex config layer chooses a store
  other than the file.
- Codex changes stop with `live_store_unsupported` where a Codex config layer cannot be read,
  names an unknown store or has an unmatched `profile`.
- Pitboard no longer refuses a Codex account where `config.toml` chooses another store but a
  managed setting or a requirement chooses the file.
- An account's window opens again on the page before a sign-in page, or on the site's home, not
  on the sign-in page.
- After Claude Code refuses a pasted code, the sign-in sheet asks for the code again.
- **Sign In** pressed right after **Cancel** no longer says another sign-in is already waiting.
- The app reads again right after you add, rename or forget an account, give up on a switch or
  press **Renew Now**.
- The window says when a sign-in fails, or a name cannot be saved, after its sheet has closed.
- Quitting Pitboard stops a sign-in under way, and the tool's own sign-in with it.
- The window shows two warnings with the same words as two notices.
- **This Mac** gives each account's parked login check its own row.
- **This Mac** says it is checking until the last check is in, not **Checked at** beside checks
  still running.
- After an interrupted switch Pitboard cannot finish, the app shows **An interrupted switch is
  waiting**, with **Give Up**.
- After an interrupted switch Pitboard cannot finish, `pitboard status` warns with
  `recovery_undetermined`.
- `pitboard abandon` and **Give Up** give up on an interrupted Codex switch while
  `CLAUDE_CODE_CUSTOM_OAUTH_URL` is set.
- `pitboard doctor` and the app's checks no longer warn that a parked login could not be read
  after a switch, an enrolment or a renewal.
- `pitboard doctor`'s advice about a login others can read is one sentence again.
- The note under the sign-in sheet's **Code** field says Claude Code takes the code shown after
  you sign in.
- The sign-in sheet links the right address when Claude Code prints it as a terminal hyperlink.
- With `HOME` unset, the command line uses your account's home directory, as the app does.
- The daily renewal schedule renews `~/.pitboard`, even when `PITBOARD_HOME` reaches it through
  `launchctl setenv` or systemd's user environment.
- On Linux, the daily renewal timer runs `pitboard renew --scheduled` once `pitboard schedule
  install` rewrites it.
- The command line and the app take a `claude` or `codex` only when it is a regular file you may
  run.
- The app honours the environment it was started with, such as `ANTHROPIC_API_KEY`, though
  opened from Finder it sees only what `launchctl setenv` sets.
- The **Open Link** window and the Share sheet name claude.ai and chatgpt.com in English,
  whatever the Mac's language.

### Security

- **Breaking:** Pitboard refuses any folder in `~/Library/CloudStorage` or `~/Library/Mobile
  Documents` as its directory, with `state_on_synced_drive`.
- **Breaking:** Pitboard refuses a `~/.pitboard` with a sync client's folder name, such as
  `Dropbox` or `Sync`, anywhere in its path, in any case. Set `PITBOARD_HOME` to a folder
  outside it.
- Pitboard writes the daily renewal schedule's files so only you can read them, since they can
  hold a proxy's password.
- Pitboard refuses a site's sign-in link, or a link with a `.` or `..` path segment, however the
  rest of its path is written.
- Pitboard refuses a link that names a user or a port, and a `pitboard://` link with a user, a
  port or a path.

## [0.7.0] - 2026-10-04

### Added

- The app gives each account a [window on its tool's
  site](https://docs.usepitboard.com/guides/account-windows), claude.ai or chatgpt.com, so every
  account stays signed in side by side.
- An account's window has Back, Forward, Reload, zoom and **Find**, with Safari's shortcuts.
- An account's window opens at the last page it showed.
- When an account's window first opens, a note says how to sign in, since Google's sign-in does
  not work inside apps.
- An account's window opens other web pages in your default browser.
- An account's window saves downloads to your Downloads folder without replacing a file.
- An account's window asks before a download that an artifact or another site starts.
- The **Downloads** button lists an account window's downloads.
- **File** > **Remove Website Data** signs an account's window out on this Mac only.
- **Pitboard** in a browser's Share menu opens a claude.ai or chatgpt.com page as the account
  you pick.
- While any of its windows is open, Pitboard has a Dock icon, is in Command-Tab and shows its
  menus in the menu bar.

### Changed

- **View** > **Refresh** (Command-R) works in every window, and reloads the page in an account's
  window.
- Forgetting an account also deletes everything its window keeps on this Mac, its sign-in
  included.
- `brew uninstall --zap --cask pitboard-app` also removes the account windows' data.

## [0.6.0] - 2026-10-01

### Added

- Switching Codex in the app while the ChatGPT app is open offers **Quit ChatGPT and Switch**,
  which quits ChatGPT, switches and opens it again; the command line never quits an app.

### Changed

- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.6.0/pitboard_core/) shows the new one.
- After a Codex switch, Pitboard names each program still running the old login and how to make
  it take the new one.
- `pitboard doctor`'s `codex_running` check lists the programs still running the old Codex
  login.

### Fixed

- A switch counts only your own `codex` processes, not every user's.

## [0.5.2] - 2026-09-29

### Fixed

- After a banked reset on claude.ai, Pitboard shows the account's lower weekly share at its next
  read, not 100% until the old reset.
- Pitboard shows the right weekly share after a plan upgrade mid-window.

## [0.5.1] - 2026-09-29

### Fixed

- `pitboard status --fresh` and the app's **Refresh** no longer ask again during a wait the
  service asked for with `Retry-After`.
- An account whose service never answered and then could not be reached no longer shows as rate
  limited.
- With `PITBOARD_NO_ARGV=1`, renewing a parked login too large for `security`'s standard input
  no longer loses it.
- A switch whose login could not be read back names the `pitboard use` that finishes or undoes
  it.
- With Codex's `auth.json` missing, `pitboard doctor` says to run `codex login`.
- The man page covers every command on its one page, instead of naming pages that were never
  installed.
- The app says Claude Code is not installed when it finds neither `claude` nor `codex`, and no
  login or enrolled account.

### Security

- The app, and a renewal schedule installed while `PITBOARD_NO_ARGV` is set, honour it, so a
  large login never reaches `security` as an argument another process running as you could read.

## [0.5.0] - 2026-09-28

### Added

- The window's account list can rename an account.
- Double-click or Return in the window's account list switches to that account.
- Delete in the window's account list forgets the account.
- Each account's menu in the window has **Copy Email Address** and **Sign In Again**.
- The menu has **About Pitboard**.
- **Settings** has a **Command Line** tab.
- **Menu bar shows** in **Settings** picks the account and usage, the usage alone or the icon
  alone.

### Changed

- The menu bar item opens a menu, not a panel, with each account under its tool, and choosing
  one switches to it.
- Adding an account, signing in again and renaming are sheets over Pitboard's window.
- A sheet stays open while your browser is in front.
- A failed switch, rename or forget says why in an alert, and a failed sign-in says so in its
  sheet.
- **Open Pitboard at login** says when macOS waits for your approval in Login Items.

### Fixed

- The menu shows when it last read, not "updated just now".
- The window's reset times stay current while it is open.
- Giving up on an interrupted switch shows as a note, not as a failure.
- A failure to change daily renewal or **Open Pitboard at login** shows in Settings.
- Switching one tool's account no longer hides advice about another tool's account that ran out.
- Advice to switch no longer offers an account that was forgotten, expired or ran out since.
- A read in flight when you switch no longer lands after the switch and shows the account before
  it.
- The window says why any account's numbers are not new, the one in use included.
- The menu and the window describe each account the same way.

## [0.4.1] - 2026-09-26

### Changed

- Pitboard keeps one usage reading per account that only moves forward, so a session's older
  numbers no longer replace newer ones.
- The app's **Documentation** item opens docs.usepitboard.com.

### Fixed

- Every session on one account, `pitboard status` and the menu bar show the same, newest
  numbers, and idle sessions follow with `"refreshInterval": 10` in the status line settings.
- A session still holding the previous account's numbers after a switch or a `/login` no longer
  records them as the new account's.
- The advice to switch stays for as long as the account in use is out, not only until the app's
  next read.

## [0.4.0] - 2026-09-25

### Added

- **Settings** > **Advanced** shows which `pitboard` a terminal runs.
- **Install command line tool…** in **Settings** > **Advanced** links `/usr/local/bin/pitboard`
  to the app's own, and never replaces a `pitboard` someone else installed.
- An account whose parked login has expired has a **Sign in again** button in its row.

### Changed

- **Breaking:** In the tap, `pitboard` is the command line's cask and the app's cask is
  `pitboard-app`. [Upgrade from 0.3.0 or
  earlier](https://docs.usepitboard.com/install/upgrade-from-0-3-0) has the commands to move.
- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.4.0/pitboard_core/) shows the new one.
- The app carries the command line inside it, so an update moves both.
- `brew install datlechin/tap/pitboard` installs the release's own command line as a cask, on
  macOS and Linux, without compiling.
- From the old formula, `brew update` leaves Pitboard at 0.3.0, so uninstall the formula before
  you install the cask.
- From the old app cask, `brew update` replaces the app with the command line once, and keeps
  your settings and `~/.pitboard`.
- Removing the old app cask with `--zap` moves `~/.pitboard` to the Trash, so leave `--zap` out.

### Removed

- Releases no longer publish a source tarball; the source is on crates.io and in the tag.

### Fixed

- Daily renewal turned on from the app runs the command line inside the app, instead of starting
  a second copy of the app every day.
- Opening the app points a 0.3.0 renewal schedule at the command line inside it.
- The app no longer turns daily renewal on from the temporary copy macOS runs before the app is
  in Applications.
- `pitboard doctor` and **Check this machine** fail when the renewal schedule runs a `pitboard`
  that is gone or is an app.
- On Linux, a renewal schedule turned on from the command line keeps working after `brew
  upgrade`.
- `pitboard uninstall` removes the renewal schedule first, as `schedule_removed` in `--json`.
- Both casks remove the renewal schedule only on `brew uninstall --zap`, and neither touches
  `~/.pitboard`, so run `pitboard uninstall` before removing Pitboard.
- Advice about upgrading or removing Pitboard no longer assumes Homebrew.
- On Homebrew 6 and later, the app's cask installs without the formula installed first.
- `cargo binstall pitboard` no longer falls back to a third party's build when it cannot fetch
  the release's.

## [0.3.0] - 2026-09-24

### Added

- Pitboard switches Codex accounts too, with `pitboard enroll codex/<label>` and `pitboard use
  codex/<label>`.
- `pitboard enroll codex/<label> --sign-in` runs `codex login` in a private `CODEX_HOME`.
- `pitboard` shows each Codex account's five-hour and weekly limits.
- Pitboard handles Codex's `auth.json` store, and refuses Codex's keychain stores with a reason.
- Until a Codex account is enrolled, Pitboard reads nothing of Codex's and asks OpenAI nothing.
- A Codex switch says that running `codex` sessions keep the old account until restarted, and
  how many it found.
- A Codex switch warns that signing out in a running `codex` would revoke the login just parked.
- A Codex switch writes nothing over a login that a running `codex` renewed meanwhile.
- A Codex switch refuses to park a login that names two accounts.
- The app's panel groups accounts by tool.
- The menu bar follows the signed-in account closest to running out, of either tool.
- When an account runs out, the app offers only an account of the same tool.
- **Add another account** asks which tool when both are installed.
- A Codex sign-in in the app shows the address `codex login` printed.
- Labels belong to a tool: `work` can name a Claude Code and a Codex account, and `codex/work`
  says which.
- A bare label means Claude Code for a new account, and is refused as `label_ambiguous` where it
  matches both tools.
- `pitboard adopt` takes over a `~/.pitboard` written on another computer, keeping each
  account's label, email and usage and dropping every parked login.
- `pitboard repair` finds every parked login in the keychain or vault, and gives it back to its
  account, deletes it or reports it.
- `pitboard repair` deletes only logins this Pitboard recorded.
- On macOS, a login `pitboard repair` gave back that this Pitboard never recorded is deleted
  only once Pitboard has used it.
- `pitboard uninstall` says how many parked logins it left that this Pitboard never recorded, as
  `parks_left` in `--json`.
- A failed request to Anthropic carries a cause beside its code, such as `unreachable`,
  `rate_limited` or `login_refused`, in `--json` and the app.
- A failed request to Anthropic says whether asking again can help, and `pitboard status` tells
  the causes apart.
- The app has a window with each account's usage history, the full change log and what `doctor`
  found.
- The app has a **Settings** window, opened with Command-comma, that can turn on scheduled
  renewal.
- On a first run, the app says what state the machine is in and offers the next step.
- The app's first launch opens its window.
- The app can give up on an interrupted switch that recovery cannot finish.
- `pitboard doctor` fails when anyone but the owner can read a stored login.
- `pitboard doctor` lists what fills a login too large to store, largest first.
- `pitboard doctor` says when an account has gone unused longer than its refresh token lasts.
- `pitboard doctor` reports Claude Code's supervisor daemon, which also writes the login.
- `pitboard doctor` shows the installed Claude Code version, beside the version Pitboard's facts
  about it were checked against.
- `pitboard doctor` has `environment.codex`, and Codex checks whose codes start `codex_`.
- `pitboard doctor` fails or warns about a Codex keychain store or API key login only where it
  stands in the way of enrolled Codex accounts.
- `pitboard doctor` says what Pitboard holds back from asking Anthropic.
- Pitboard keeps two weeks of each account's usage, and says how long the account lasts at its
  recent rate.
- `pitboard status` names the credential slot it reports on, which `CLAUDE_CONFIG_DIR` selects.
- `pitboard renew` renews every parked login that is due.
- `pitboard status --fresh` and the app's **Refresh** ask at once, but never during a wait the
  service asked for with `Retry-After`.
- `pitboard schedule install` runs `pitboard renew` on a schedule, through a LaunchAgent on
  macOS or a systemd user timer on Linux.
- Pitboard warns when Claude Code's settings set an `env` block, an `apiKeyHelper` or a
  third-party provider that makes sessions ignore the login it switches.
- A custom OAuth endpoint set in Claude Code's settings refuses a switch.
- `PITBOARD_NO_ARGV=1` refuses a login too large for `security`'s standard input, instead of
  passing it as an argument.
- What Pitboard removes from Claude Code's config goes into `pitboard log`.
- In `--json`, `use`, enrolments and renewals give `provider`.
- `pitboard use --json` gives `adoption`, which says whether running sessions follow on their
  own or need restarting.
- `pitboard status --json` gives each account `provider` and `qualified`, such as `codex/work`.
- `pitboard status --json` gives `login_unreadable` for a login Pitboard cannot read, and
  `login_unusable` for one it cannot switch, such as an API key.
- Each limit in `--json` gives `length_seconds`.
- Each release artefact comes with a CycloneDX bill of materials.
- The bills of materials, `SHA256SUMS` and `appcast.xml` are attested like the artefacts.

### Changed

- **Breaking:** A Claude Code credential with no account, as `/logout` leaves, makes `use` and
  `enroll` exit 1 with `live_credential_absent`, not 3 with `live_credential_shape_unexpected`.
- **Breaking:** The public API of `pitboard-core` changes; [its
  documentation](https://docs.rs/pitboard-core/0.3.0/pitboard_core/) shows the new one.
- The account index is schema 4, which earlier versions cannot read; they say which of the
  command line and the app to update.
- Pitboard brings a schema 3 account index forward on first read.
- `pitboard doctor` warns, instead of failing, when Claude Code's credential holds no account.
- Messages name the tool, service and sign-in command of the account they are about.
- Messages qualify a label to type, such as `claude/work`, where a bare one would be ambiguous.
- `CLAUDE_CODE_CUSTOM_OAUTH_URL` refuses changes to Claude Code accounts only, not to Codex
  ones.
- `pitboard doctor` warns about the storage v5 flag only when it is on and the login is in the
  fallback store.
- Pitboard asks Anthropic about an account again only once its tightest limit could have moved
  by a percentage point.
- Every front end waits out a refusal for as long as `Retry-After` says.
- An interrupted switch is recovered without a network in most cases.
- The app shows the last measured numbers when Anthropic cannot be reached, not an empty panel.
- Text in the app grows with the system text size without clipping.
- VoiceOver reads each account row as one item, and says whether each check passed.
- A login too large for `security`'s standard input is passed as an argument, as Claude Code
  does, and the switch says so.
- Homebrew serves each release as it is published, not up to a day later.

### Fixed

- The app follows a switch made elsewhere on the machine, such as in a terminal, within seconds,
  not up to five minutes later.
- A run killed while parking a login no longer leaves a live login that nothing names, and
  `pitboard doctor` reports any left.
- A parked Claude Code login keeps the account's other credential keys, such as its device
  token, and a switch back restores them.
- Cancelling a sign-in no longer holds the app.
- The app shows every warning, not only the first.
- A failed read in the app shows its own warnings, not those of the last read that worked.
- VoiceOver no longer calls the status item "speedometer".
- The app finds `claude` and `codex` installed through a Node version manager such as nvm or
  volta, or a custom npm prefix.
- `pitboard enroll <label> --sign-in` for the account in use puts the new login in use, where it
  parked it.
- When Pitboard cannot confirm a new sign-in is in use, it parks the login rather than lose it,
  and says why.
- A renewal interrupted after writing the fresh login no longer loses that login on the next
  run.
- Recovering an interrupted switch from another `CODEX_HOME` or `CLAUDE_CONFIG_DIR` stops with
  `recovery_elsewhere`.
- A command refused over a mistyped name still finishes or undoes an interrupted switch, and
  reports it.
- Labels written by 0.1.x that contain a slash can be switched to, forgotten, renamed and signed
  in to again.
- Pitboard no longer asks about an account as often as once a minute over limit kinds it did not
  know, such as `session`.
- Changing Claude Code's config no longer loses what Claude Code wrote to it meanwhile, such as
  project history.
- A renewed login's expiry follows Anthropic's clock, not this machine's.
- When Claude Code's config names a signed-in account whose login no store Pitboard reads holds,
  Pitboard refuses with `live_credential_elsewhere`.
- A switch checks the incoming login with Anthropic first, and drops a refused login and stops.
- A switch refuses an incoming login filed under the wrong account.
- A switch renews an incoming login's expired access token.
- A switch undone by a Claude Code `/logout` at the same moment fails with
  `switch_did_not_hold`, not with success.
- A switch notices when the machine slept long enough for Claude Code to take back the
  credential lock, and stops.
- A locked keychain no longer reads as a lost login: the switch keeps every copy and fails with
  `switch_unverified`.

### Security

- `pitboard doctor --json` no longer prints the signed-in email, organisation uuid, login name,
  a value derived from the refresh token or home paths with the username.

## [0.2.0] - 2026-09-22

### Added

- `pitboard log` shows what Pitboard has changed and when, and which front end asked.
- `pitboard uninstall` deletes every parked login, then Pitboard's own files.
- `pitboard abandon` gives up on an interrupted switch that cannot be finished, keeping every
  login.
- `pitboard status --offline` answers from the last measured numbers, without asking Anthropic
  or touching a login.
- Each usage row in `--json` carries `severity`, Anthropic's own grade for that limit.
- `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `CLAUDE_CODE_OAUTH_TOKEN` raise a warning on
  every change, since Claude Code signs in with them instead.
- The app shows each account's email, and when each limit resets.
- The app shows when a parked login stops working.
- The app runs `doctor`'s checks on demand.
- The app shows its own version, and a mark in the menu bar.
- The app has VoiceOver labels.
- The app can record the account in use.
- The app can drop an account.
- The app can add an account through Claude Code's sign-in, showing what that sign-in says.
- `cargo binstall pitboard` fetches the built binary instead of compiling.
- The macOS command line binaries are signed and notarised like the app.
- Each release carries build provenance.

### Changed

- `pitboard forget` asks before deleting a parked login, unless given `--yes` or `--json`.
- The minimum supported Rust version is 1.91.

### Fixed

- A state file from a newer version makes Pitboard say whether to update the command line or the
  app, not offer to delete the accounts.
- `pitboard statusline` typed at a prompt no longer waits for input.
- Offline, the account in use no longer shows as one with nothing parked.
- A switch that failed before installing anything no longer makes the next command announce a
  recovery.
- `enroll --sign-in` checks what could refuse the enrolment before the browser sign-in, not
  after.
- The status line shows numbers for every account, not question marks for all but the account in
  use.
- `doctor` and `forget` go by who is signed in, not by Pitboard's record of its last switch.
- Three ways a parked login could be left in the keychain with nothing naming it are closed.
- A renewal that could not be written no longer leaves the account with a login already spent.
- A login past the keychain's size limit gets its own error, giving the size, the limit and what
  to do.
- Columns line up in a terminal when a label is in Chinese or Japanese.
- One state file serves every credential slot, and an account switched to in one slot is no
  longer claimed in another.
- A limit scoped to one model no longer makes the menu bar read as though everything had
  stopped.
- Building on Windows stops with one sentence instead of a screen of type errors.

## [0.1.4] - 2026-09-22

### Fixed

- Renewing a parked login whose answer has no refresh-token lifetime keeps the deadline it had,
  as Claude Code does.
- Pitboard refuses to act while `CLAUDE_CODE_CUSTOM_OAUTH_URL` is set, where a switch would
  restore into an item nobody reads.

### Security

- A switch no longer leaves the outgoing account's `trustedDeviceToken`, `organizationUuid`,
  `enterpriseGateway` or `designOauth` for the incoming account to present as its own.

## [0.1.3] - 2026-09-22

### Added

- The menu bar panel says when an account has run out and which has the most left, whether or
  not notifications are allowed.
- After a switch, the panel counts down until sessions already open follow.
- A Homebrew tap installs the command line with `brew install datlechin/tap/pitboard`, and the
  app with `--cask`.

### Changed

- The app asks for permission to post notifications only when it has something to say.

### Fixed

- Pitboard run without `USER` set, as from launchd, cron or an app opened from Finder, reads the
  same keychain item as Claude Code.
- A parked login issued to another client is renewed as that client, not as the first-party one.
- The app's build number counts up with its version, where 0.1.2 shipped a number Sparkle would
  read as newer than the next release.

## [0.1.2] - 2026-09-22

### Added

- A macOS menu bar app shows the account in use and its tightest limit in the menu bar, and
  every account's limits in its panel.
- The app switches accounts in one click.
- The app posts a notification when an account runs out.
- The app can open at login.
- `status` renews a parked login whose access token has expired, so parked logins no longer
  lapse.
- `status` drops a login Anthropic refuses, and names the command that signs in to it again.

## [0.1.1] - 2026-09-21

### Fixed

- `enroll --sign-in` no longer holds Pitboard's lock while the browser sign-in waits, so `use`,
  `forget` and `rename` work meanwhile.
- A second `enroll --sign-in` is refused while one waits.
- `enroll --sign-in --json` prints exactly one JSON line, with Claude Code's sign-in output on
  stderr.

## [0.1.0] - 2026-09-21

### Added

- Pitboard has the commands `enroll`, `use`, `forget`, `status`, `doctor` and `statusline`.
- `status` shows live usage for every enrolled account, which accounts can be switched to, and
  until when.
- `enroll <label> --sign-in` on an enrolled label renews its parked login.
- `rename` changes an account's label.
- A switch refuses a parked login that has expired.
- `doctor` checks every parked login and reports an interrupted switch.
- Every command takes `--json`, with a versioned envelope and stable error codes, even for a
  mistyped command line.
- Pitboard has shell completions and a man page.
- Pitboard runs on Linux, with parked logins in a file vault, not yet tried against a signed-in
  Claude Code there.
- Pitboard keeps an audit log of every change it makes.
- The account index is schema 3, with one parked login per account and its expiry.

[Unreleased]: https://github.com/datlechin/pitboard/compare/v1.0.0...HEAD
[1.0.0]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.16...v1.0.0
[1.0.0-beta.16]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.15...v1.0.0-beta.16
[1.0.0-beta.15]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.14...v1.0.0-beta.15
[1.0.0-beta.14]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.13...v1.0.0-beta.14
[1.0.0-beta.13]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.12...v1.0.0-beta.13
[1.0.0-beta.12]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.11...v1.0.0-beta.12
[1.0.0-beta.11]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.10...v1.0.0-beta.11
[1.0.0-beta.10]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.8...v1.0.0-beta.10
[1.0.0-beta.8]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.7...v1.0.0-beta.8
[1.0.0-beta.7]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.6...v1.0.0-beta.7
[1.0.0-beta.6]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.5...v1.0.0-beta.6
[1.0.0-beta.5]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.4...v1.0.0-beta.5
[1.0.0-beta.4]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.3...v1.0.0-beta.4
[1.0.0-beta.3]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.2...v1.0.0-beta.3
[1.0.0-beta.2]: https://github.com/datlechin/pitboard/compare/v1.0.0-beta.1...v1.0.0-beta.2
[1.0.0-beta.1]: https://github.com/datlechin/pitboard/compare/v0.15.0...v1.0.0-beta.1
[0.15.3]: https://github.com/datlechin/pitboard/compare/v0.15.2...v0.15.3
[0.15.2]: https://github.com/datlechin/pitboard/compare/v0.15.1...v0.15.2
[0.15.1]: https://github.com/datlechin/pitboard/compare/v0.15.0...v0.15.1
[0.15.0]: https://github.com/datlechin/pitboard/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/datlechin/pitboard/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/datlechin/pitboard/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/datlechin/pitboard/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/datlechin/pitboard/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/datlechin/pitboard/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/datlechin/pitboard/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/datlechin/pitboard/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/datlechin/pitboard/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/datlechin/pitboard/compare/v0.5.2...v0.6.0
[0.5.2]: https://github.com/datlechin/pitboard/compare/v0.5.1...v0.5.2
[0.5.1]: https://github.com/datlechin/pitboard/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/datlechin/pitboard/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/datlechin/pitboard/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/datlechin/pitboard/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/datlechin/pitboard/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/datlechin/pitboard/compare/v0.1.4...v0.2.0
[0.1.4]: https://github.com/datlechin/pitboard/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/datlechin/pitboard/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/datlechin/pitboard/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/datlechin/pitboard/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/datlechin/pitboard/releases/tag/v0.1.0
