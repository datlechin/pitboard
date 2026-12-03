# Facts

What Pitboard's code rests on about the systems, frameworks, libraries and sites around it,
each as it was measured or read, with the build, run or date it comes from. Measure a fact
again, as [AGENTS.md](../../AGENTS.md) allows, before changing code that rests on it.

What Pitboard rests on about Claude Code, Codex, Claude Desktop and Antigravity is in each
tool's register,
`crates/pitboard-core/src/provider/<tool>/assumptions.rs`, which `pitboard-conformance` reads.
These pages are for contributors: `docs/.mintignore` keeps them off the site.

- [macOS](macos.md): `security`, the keychain, APFS and `ps`.
- [Linux](linux.md): the XDG base folders, the Linux app's programs, AppImage's folders,
  Homebrew on Linux, the login shell's descriptors, System Monitor, the user's systemd and the
  graphical session's target, zbus, the Secret Service, the tools' processes, inotify and the
  headless display.
- [Windows runners](windows-runners.md): what `windows-facts.yml` measured on GitHub's runners.
- [The session machine](windows-session.md): what the session of 18 October 2026 measured.
- [The Linux session machines](linux-session.md): what the sessions of 30 October 2026 measured
  on Fedora with GNOME and with KDE Plasma, Ubuntu 26.04 and Debian 13.
- [The Antigravity session](antigravity-session.md): how what is not measured about Antigravity
  is measured with throwaway Google accounts, and what it found.
- [Documented, not measured](windows-documented.md): what Microsoft documents and nothing has
  measured yet.
- [What the Windows app's glue rests on](windows-app.md): WinUI, WebView2, the Windows App SDK,
  WinSparkle and Microsoft's guidance.
- [The macOS app](macos-app.md): what the Swift app said, and Foundation and AppKit.
- [The Linux app](linux-app.md): its floor, its builds' names, what it installs and where,
  the GNOME, KDE and GTK readings its decisions rest on, and the images and headless display
  its checks run in.
- [The Linux packages](linux-packages.md): how dpkg and rpm order their versions, the
  repository key's packets, what gpg does as its check reads it, how Debian 13 builds the Debian
  packages and Debian 13 and Ubuntu 26.04 install them, how Fedora 43 builds the RPM packages
  and Fedora 43, Fedora 44 and Tumbleweed install them, what the repository is built with and
  how apt, dnf and zypper take it, how the release signs it and puts it in R2, and what the
  install docs' commands print.
- [WebKit and SwiftUI](webkit.md): the account windows on macOS.
- [Foundation's URLs](foundation-urls.md): how a link was read before `pitboard-sites`.
- [The bindings](bindings.md): what UniFFI generates for C# and Swift.
- [ureq](ureq.md): the proxy variables, SOCKS, and which failed connect moves on to a host's
  next address.
- [Anthropic's and OpenAI's services](services.md): the clock of Anthropic's answers, and the
  sites the account windows open.
- [One sign-in at a time](sign-in-lock.md): `flock` and std's process starts.
- [The app model](app-model.md): a look beside the app's own changes, the timers, and watching
  Pitboard's directory.
- [The fixtures](fixtures.md): the worlds the apps' debug builds launch into.
- [The site's figures](site.md): the shells, prompts and keys usepitboard.com's terminals
  draw, the keys a browser keeps from a page, a box's edges in Firefox, how the apps' menus,
  dialogs, lists and Limits controls behave, and what the Linux figures of GNOME and KDE Plasma
  rest on.
- [Not measured](not-measured.md): what nobody has measured about the tools, watching
  Pitboard's directory, the Linux app and its checks, and what Pitboard does where it cannot
  know.
