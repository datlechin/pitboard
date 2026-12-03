import PitboardKit

extension Site {
    // pitboard-sites' sites, with the hosts and paths a snapshot carries.
    package static let claude = Site(
        host: "claude.ai", name: "claude.ai", tool: .claude, aliases: [],
        hosts: ["claude.ai"], signInHosts: [], blockedHosts: ["accounts.google.com"],
        signInPaths: [["magic-link"]], storeName: "claude", signInSteps: "",
        blockedServices: "")
    package static let chatGPT = Site(
        host: "chatgpt.com", name: "chatgpt.com", tool: .codex,
        aliases: ["chat.openai.com", "www.chatgpt.com", "chat.com"],
        hosts: ["chatgpt.com", "chat.openai.com", "www.chatgpt.com", "chat.com"],
        signInHosts: [
            "auth.openai.com", "login.live.com", "login.microsoftonline.com",
            "appleid.apple.com",
        ],
        blockedHosts: ["accounts.google.com"], signInPaths: [["api", "auth"]],
        storeName: "codex", signInSteps: "", blockedServices: "")
}

package func window(
    _ label: String, on site: Site = .claude, email: String? = nil, inUse: Bool = false,
    store: String
) -> WindowAccount {
    WindowAccount(
        site: site, label: label, email: email ?? "\(label)@example.com", store: store,
        inUse: inUse, title: label)
}

package func windowsShown(
    _ accounts: [WindowAccount] = [], menus: [SiteMenu] = [], closing: [String] = [],
    deleting: [StoreDeletion] = []
) -> AccountWindowsShown {
    AccountWindowsShown(
        accounts: accounts, menus: menus, open: [],
        waiting: WindowWaiting(
            windowTitle: "Account", shown: .reading(title: "Reading accounts…")),
        closing: closing, deleting: deleting, picker: nil, downloads: [],
        noLink: EmptyList(
            title: "No Link to Open",
            detail: "Share a claude.ai or chatgpt.com page with Pitboard from your browser’s "
                + "Share menu to open it as one of your accounts."))
}

// What the Rust model tells: the parts a snapshot names as changed since the one numbered
// `revision`.
package func since(_ revision: UInt64, _ parts: Part...) -> Changed {
    Changed(since: revision, parts: parts)
}

// What a model that has read nothing yet would make, apart from what a test says, naming every
// part as `snapshot()` does unless the test says what changed.
package func snapshot(
    _ revision: UInt64, changed: Changed = Changed(since: 0, parts: everyPart()),
    updated: String = "", reading: Bool = false,
    windows: AccountWindowsShown = windowsShown(), warming: [WarmAccountShown] = [],
    sections: [AccountSection] = [], notices: [PanelNotice] = [],
    menuNotices: MenuNotices = MenuNotices(
        install: nil, switches: [], signIns: [], others: nil),
    removal: RemovalShown? = nil, welcomeTools: [WelcomeTool] = [], widgetRevision: UInt64 = 0,
    answers: [OutsideAnswer] = []
) -> Snapshot {
    Snapshot(
        revision: revision, changed: changed, reading: reading, quitQuestion: nil,
        replaceQuestion: nil,
        windowRequest: WindowRequest(serial: 0, place: nil), signingIn: nil, sheet: nil,
        sheetFailure: nil,
        statusItem: StatusItemShown(
            nameAndUsage: "", usage: "", spoken: "Pitboard", level: nil, attention: false,
            tip: "Pitboard"),
        sections: sections,
        accountMenu: AccountMenuShown(
            offers: ["Use", "Sign In Again…", "Rename…"], forget: "Forget…"),
        notices: notices,
        menuNotices: menuNotices,
        footing: .ready,
        setup: nil,
        accountsShown: sections.isEmpty ? .reading(title: "Reading accounts…") : .list,
        menuAccountsNote: nil, updatedAt: nil, updatedMenu: updated, updatedWindow: updated,
        sheetText: nil,
        signingInText: nil, stowText: nil, failureAlert: nil,
        machine: MachineShown(
            schedule: ScheduleShown(
                on: false, enabled: true, note: nil, failed: nil, about: ""),
            checks: ChecksShown(
                groups: [], summary: nil, verdict: nil, level: .ok, checking: false,
                checked: nil, waiting: nil, report: nil),
            activity: ActivityShown(lines: [], empty: nil),
            commandLine: CommandLineShown(
                found: nil, inTerminal: nil, updateNote: nil, offersLink: false,
                cannotLink: nil, terminalNote: nil),
            atLimit: AtLimitShown(
                title: "Before an account runs out", choice: .notify,
                choices: [
                    AtLimitChoice(choice: .nothing, title: "Do Nothing"),
                    AtLimitChoice(choice: .notify, title: "Notify Me"),
                    AtLimitChoice(choice: .switch, title: "Switch Automatically"),
                ], at: 95, lowest: 50, highest: 99, order: .mostLeft,
                orders: [
                    OrderChoice(order: .mostLeft, title: "Most Left"),
                    OrderChoice(order: .resetsSoonest, title: "Resets Soonest"),
                    OrderChoice(order: .inYourOrder, title: "In Your Order"),
                ], orderLabel: "Use first", listed: [], enabled: true, shareEnabled: true,
                heading: "When a limit reaches", atLabel: "When a limit reaches 95%",
                shareLabel: "5-hour limit", shareRange: "From 50% to 99%", note: nil,
                standing: nil,
                terms: TermsShown(
                    sentence: "Anthropic’s terms may cover automatic switching and warm-ups.",
                    linkTitle: "Is this allowed?",
                    link: "https://docs.usepitboard.com/concepts/limits#is-this-allowed"),
                weekly: WeeklyLimitShown(
                    on: true, at: 95, title: "Use Weekly Limits", shareLabel: "Weekly limits",
                    atLabel: "When a weekly limit reaches 95%", range: "From 50% to 99%",
                    note: "Includes weekly limits for individual models.", enabled: true,
                    shareEnabled: true)),
            pace: PaceShown(
                on: false, enabled: true, title: "Show Pace",
                note: "Compare use with an even pace and estimate when a limit will run out."),
            warm: WarmShown(
                title: "Warm up limits", from: 360, to: 1320, rangeLabel: "06:00 to 22:00",
                accounts: warming,
                noneEnrolled: warming.isEmpty ? "No Claude Code account is enrolled yet." : nil,
                standing: nil, note: "", enabled: false)),
        accountWindows: windows,
        uninstall: ItemOffer(
            title: "Uninstall Pitboard…", intent: .uninstall, enabled: true, confirm: nil),
        removal: removal,
        welcome: WelcomeShown(
            title: "Welcome to Pitboard", lines: [], iconLink: nil, toolsHeading: nil,
            tools: welcomeTools,
            openAtLogin: WelcomeLogin(title: "Open Pitboard at Login", on: false, note: ""),
            done: Choice(
                title: "Continue", intent: .show(place: .accounts), enabled: true)),
        widgetRevision: widgetRevision, answers: answers)
}
