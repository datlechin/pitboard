//! The app's model in Rust: what both apps show, and every decision about it.
//!
//! An app makes one [`PitboardModel`], sends it what the person or the system asked for as
//! an [`Intent`], and shows the [`Snapshot`]s its [`Listener`] is told of. Nothing it
//! exports is async, and nothing it exports waits on the core: `send` puts an intent in the
//! model's mailbox and waits for nothing, `snapshot` takes the lock the actor holds only
//! while it compares and copies a snapshot, and `shutdown` waits for the actor to take the
//! messages already in its mailbox, none of which waits on anything, and for each sign-in
//! under way to stop.
//!
//! Inside, one thread, the actor, owns the `State` and nothing else touches it. It takes
//! each message in turn, has `State::apply` say what follows, which does no I/O at all, and
//! runs the jobs that returns on the lanes in `lanes.rs`, whose answers come back to it as
//! messages, so a read still answers while a switch waits on the core or an app is given its
//! time to quit. Each sign-in runs on a thread of its own, which reads what the tool says
//! until it stops, as the Swift model's SignInCalls read it. Between messages it waits until
//! the next timer is due. After each message it makes the snapshot, and where that differs
//! from the last one it numbers it one higher and hands it to the one notifier thread, which
//! tells the listener in order, each snapshot naming the parts that changed since the one it
//! told before, so no app compares them.
//!
//! It reads accounts, notices changes made elsewhere, switches, quits an app that holds a
//! login when asked to, keeps what each tool's last switch said, runs sign-ins, enrols,
//! renames and forgets, keeps the sheet over the main window, and says which account to
//! switch to once the one in use has run out, notifying it through the app's
//! `Notifier` once for each reset, across launches. It also keeps what is about this
//! machine rather than its accounts: the daily renewal schedule, repaired once a launch,
//! doctor's checks, the activity log and the `pitboard` a terminal would run.
//! And it keeps the account windows' books, in `windows.rs`: which store is whose and the
//! page each window was last on, kept in a file of the app's own, which windows close and
//! which stores go after a read, the link waiting for an account and the downloads.
//! What each snapshot says of all that, every sentence and row the menu bar, the menu, the
//! window and the settings show, is made by `present`, in `crate::present`, which asks the
//! app's `LocalTime` for each clock time and date. A minute tick makes it again for what
//! depends on the time alone.

pub(crate) mod advice;
mod lanes;
pub(crate) mod machine;
pub(crate) mod preferences;
pub(crate) mod state;
pub(crate) mod windows;

#[cfg(test)]
mod advising;
#[cfg(test)]
mod automatic;
#[cfg(test)]
mod cadence;
#[cfg(test)]
mod changing;
#[cfg(test)]
mod glancing;
#[cfg(test)]
mod keeping;
#[cfg(test)]
mod maintaining;
#[cfg(test)]
mod presenting;
#[cfg(test)]
mod quick_actions;
#[cfg(test)]
mod reading;
#[cfg(test)]
mod removing;
#[cfg(test)]
mod signing;
#[cfg(test)]
mod stowing;
#[cfg(test)]
mod switching;
#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod threaded;
#[cfg(test)]
mod warming;
#[cfg(test)]
mod welcoming;
#[cfg(test)]
mod windowing;

use crate::account_windows::AlertText;
use crate::present::{
    AccountMenuShown, AccountSection, AccountWindowsShown, AccountsShown, FailureText, Footing,
    ItemOffer, MachineShown, MenuNotices, PanelNotice, Question, QuickAction, RemovalShown,
    SetupStep, SheetText, SigningInText, StatusItemShown, StowText, WelcomeShown, WindowQuestion,
    present,
};
use crate::{AccountKey, AppCore, Front, Surfaces, Tool, Warning};
use lanes::Lanes;
use pitboard_core::provider::ProviderId;
use pitboard_core::state::Key;
use state::{Cadence, Msg, Now, State};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the app was started with, which the model reads as the command line reads its own:
/// the environment, and where the app is. Not called `Launch`, which the macOS app already
/// has a type of.
#[derive(Debug, Clone, uniffi::Record)]
pub struct AppLaunch {
    /// The environment the app was started with, every variable of it.
    pub environment: HashMap<String, String>,
    /// Where the app is: on macOS the `.app`, which names the command line inside it that the
    /// renewal schedule runs. `None` for anything that is not an app, such as a test or a
    /// build directory.
    pub app_location: Option<String>,
    /// Which app this is, which says what differs by front: its words, its engine and where a
    /// sheet comes up.
    pub front: Front,
    /// Where the account windows' records are kept, for an app that has account windows.
    /// `None` for one that keeps them nowhere: its windows are then recorded for as long as
    /// it runs, and no store is deleted.
    #[uniffi(default)]
    pub account_windows: Option<AccountWindowsLaunch>,
    /// What the app kept in a store of its own before the model kept it, for the model to
    /// take once: on macOS what UserDefaults holds. `None` for an app with no earlier store.
    #[uniffi(default)]
    pub handover: Option<EarlierHandover>,
    /// Where the model writes the widget feed, the glance of the accounts each widget,
    /// control and Shortcuts action reads, for an app whose widgets read a file: on macOS one
    /// in the App Group's container. `None` for one that names none: the feed is then made
    /// and handed to the app, and written nowhere.
    #[uniffi(default)]
    pub widget_feed: Option<String>,
}

/// Where the account windows' records are kept, and what this launch is to them.
///
/// The records are the app's whichever Pitboard directory it serves, as its web stores are:
/// WebKit keeps every store of one app under the person's own Library, whatever `HOME` says.
/// So they are kept in a directory of the app's own, not in Pitboard's directory, and each
/// Pitboard directory's are kept apart in them, under its `key`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AccountWindowsLaunch {
    /// A directory of the app's own, the same whatever `HOME` says: on macOS the app's folder
    /// in Application Support, named by its bundle id. The model keeps `windows.json` there,
    /// making the directory where it is not there yet.
    pub directory: String,
    /// The scheme of the Pitboard links this build answers, as its Share extension writes
    /// them: `pitboard`, or `pitboard-debug` for a debug build.
    pub link_scheme: String,
    /// What this launch's Pitboard directory is called in the records, where only the app's
    /// own system can say it: on macOS the directory as Foundation standardises a file URL,
    /// which the app keyed `webStores` and `windowPages` by before the model kept them, and
    /// which reads the file system and Apple's own Unicode tables
    /// (docs/facts/foundation-urls.md). `None` for every other front, whose key the model
    /// makes itself.
    #[uniffi(default)]
    pub key: Option<String>,
}

/// What an app kept in a store of its own before the model kept it in files of its own, for
/// the model to take once: on macOS what UserDefaults held. Where the model's own file is
/// there it wins, and what is here of it is not read.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct EarlierHandover {
    /// The app's own preferences, which the model keeps in `app.json`.
    #[uniffi(default)]
    pub preferences: Option<EarlierPreferences>,
    /// The account windows' records, which the model keeps in `windows.json`: on macOS
    /// UserDefaults' `webStores` and `windowPages`.
    #[uniffi(default)]
    pub windows: Option<EarlierWindowRecords>,
}

/// The account windows' records as an app's earlier store held them, every Pitboard
/// directory's, by the key each was kept under, as `EarlierHandover` hands them over once. A
/// store id may be in either case: Foundation writes a UUID in upper case.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct EarlierWindowRecords {
    /// The stores each directory's windows were made with: `webStores`.
    pub stores: HashMap<String, Vec<String>>,
    /// The page each window was last on, by its store, for each directory: `windowPages`.
    pub pages: HashMap<String, HashMap<String, String>>,
}

/// How a download an account window started ended.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadEnd {
    /// The whole file is where it was saving to.
    Finished,
    /// It stopped, for the reason given, as the app's system says it.
    Failed { reason: String },
    /// Somebody stopped it, or Pitboard did, as it quit.
    Cancelled,
}

/// The app's own preferences as an app's earlier store held them, as `EarlierHandover` hands
/// them over once.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EarlierPreferences {
    /// The tools, by code, somebody said "Not Now" to a second account for:
    /// `secondAccountDeclined`.
    pub second_account_declined: Vec<String>,
    /// Whether the app has ever shown anybody anything: `hasBeenSeen`.
    pub has_been_seen: bool,
    /// "Not Now" said before there was a second tool, which was about Claude Code:
    /// `hideSecondAccountNudge`.
    pub second_account_nudge_hidden: bool,
}

/// Something the person or the system asked the model for.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Intent {
    /// Start what runs by itself: a read now and every five minutes; a look now for a change
    /// made somewhere else, which reads what is already known, and again each time the watch
    /// on Pitboard's directory hears the account index or the readings written, or every two
    /// seconds where nothing watches them; and the minute tick. Read what the model keeps in
    /// Pitboard's directory, the record of what was told. It also repairs, once a launch, a
    /// daily renewal schedule an app up to 0.3.0 wrote, which runs that app and renews
    /// nothing: where this home's schedule is such a one, the core writes it again in the
    /// machine's own scheduler, as `pitboard schedule install` would, to run the command line
    /// inside this copy, and logs the repair. That changes the machine, so only the app sends
    /// this, over the home it serves, and a test only over a scratch home. Until an app sends
    /// this, nothing runs by itself. Sent again, it starts nothing more.
    Start,
    /// The machine woke from sleep: numbers read before it slept say nothing about now. Every
    /// front sends it each time its system wakes: the model's timers count only the time the
    /// machine is awake, on each system (`pitboard_core::host::awake`), so without it the
    /// timer's read after a long sleep comes up to five minutes late.
    Woke,
    /// Somebody looked, by opening the app's menu: the accounts are read again where the
    /// numbers shown are a minute old.
    Glanced,
    /// What the front's system now gives it beside its windows and notifications, which the
    /// front had as `Front::surfaces` says until it sends this: a status item comes and goes
    /// as the system's host for one does. Neither shipping app sends it: each has its status
    /// item from launch to quit.
    SurfacesChanged {
        surfaces: Surfaces,
    },
    /// Read the accounts again. `asked` is somebody asking, from a Refresh button, rather
    /// than something producing it, and has each tool's service asked about every account
    /// whatever it was asked moments ago.
    Refresh {
        asked: bool,
    },
    /// Switch to `account`, from the window, the menu or a notification. One switch at a
    /// time: asked for while another is under way, it does nothing, beyond bringing a question
    /// about quitting an app back to the front. Where an app keeps the tool's login in memory,
    /// as ChatGPT keeps Codex's, the switch waits on `Snapshot::quit_question`.
    SwitchTo {
        account: AccountKey,
    },
    /// The person let Pitboard quit the app the quit question last asked names, whatever it
    /// asked for: a switch, a sign-in, recording an account. It is asked to quit the way a
    /// person quits it, what was asked for is done once it has, and the copy that was running
    /// is opened again where the core says it may be. An app still open after thirty
    /// seconds, or one that leaves part of itself running, stops it before anything has
    /// changed.
    ///
    /// It names the question it answers, as AppModel.swift's quitAndSwitch took it, because
    /// an alert can say it closed before its button acts: it is taken before or after
    /// `KeepAppOpen` closed that question, and does nothing once taken, or once another
    /// switch has been asked for in that question's place.
    QuitAndSwitch {
        account: AccountKey,
    },
    /// From the notification or notice of a switch by itself, which left `from` for `to`.
    SwitchBack {
        from: AccountKey,
        to: AccountKey,
    },
    /// The person kept the app open, or the question was closed some other way: the quit
    /// question goes, and nothing is switched.
    KeepAppOpen,
    /// The person agreed to put `account` in place of a login in use its service refuses for
    /// good, which the switch to it asked about. It names the question it answers, and is
    /// taken before or after `KeepLogin` closed that question, as `QuitAndSwitch` is.
    ReplaceAndSwitch {
        account: AccountKey,
    },
    /// The person kept the login in use, or the question was closed some other way: the
    /// question goes, and nothing is switched.
    KeepLogin,
    /// Somebody has read what `tool`'s last switch said, and put it away.
    DismissSwitch {
        tool: Tool,
    },
    /// Somebody keeps one account of `tool` on purpose: "Not Now" to the nudge to add a
    /// second. Per tool, since that says nothing about another, and kept in the app's
    /// preferences in Pitboard's directory.
    DeclineSecondAccount {
        tool: Tool,
    },
    /// Give up on an interrupted switch nothing can finish, keeping every login it names.
    AbandonStuckSwitch,
    /// Somebody has read what giving up on an interrupted switch kept, and put it away.
    DismissAbandoned,
    /// Somebody read the terms the Add sheet shows for `tool` before its first account,
    /// Antigravity's, and pressed Continue: kept for the whole home, then the sign-in, or the
    /// adding of the login in use, that waited for it goes on.
    ReadTerms {
        tool: Tool,
    },
    /// A new account is added under a name from its email, which `Sheet::Name` offers to change.
    SignIn {
        tool: Tool,
        again: Option<String>,
    },
    // Each account due a sign-in, one after another: the next sheet is put up once the last signed in.
    SignInToAll,
    /// Type back the code the browser showed, to the sign-in under way, once its tool asks
    /// for one: `RunningSignIn::wants_code`. Taken without the white space around it, and one
    /// with nothing else in it is not typed. A code is asked for once, and again once Claude
    /// Code has refused the one typed back, since it reads another in the same sign-in.
    PasteCode {
        code: String,
    },
    /// Stop the sign-in under way, at whichever of three moments it comes. Before the tool
    /// has started, the tool is stopped once it has, rather than watched. While the tool waits
    /// on the browser, it is stopped now, and nothing is enrolled. Once the tool has finished
    /// and what it signed in to is being enrolled, it comes too late to stop that, so the
    /// accounts are read once it is, and nothing else is touched. Nothing is said of it, since
    /// somebody asked for it to stop, and its sheet stays until the app closes it.
    CancelSignIn,
    /// Put `sheet` over the main window, and open the window on the accounts it is about. A
    /// sign-in under way keeps its own sheet: replacing it would leave the tool's sign-in
    /// running with nothing on screen to finish or stop it. A sheet that signs in, put up
    /// where none was, asks again which tools are installed.
    PresentSheet {
        sheet: Sheet,
    },
    /// The sheet over the main window has gone, however it went, and what went wrong in it
    /// goes with it. A sign-in it started goes on until it ends or is cancelled.
    CloseSheet,
    /// Show `place`, or the main window as it was left: `Snapshot::window_request` moves.
    Show {
        place: Option<Place>,
    },
    /// Anything that starts the app can hand it any text, so only what a notice asks for is read.
    NotificationClicked {
        argument: String,
    },
    /// Somebody has read the failure the window said, and put it away.
    DismissFailure,
    /// The sheet's name or tool changed, so the failure about the last of them goes.
    DismissSheetFailure,
    /// Look again which tools are installed, while a sheet that signs in is up.
    LookForTools,
    /// Add the login `tool` has signed in now, with no browser, as `SignIn` adds a new one;
    /// where the tool stores none, its sign-in is offered instead.
    Enrol {
        tool: Tool,
    },
    /// Give `account` the name `to`, inside its own tool: the Rename sheet's Save, by the same
    /// rules, and a name it has already saves nothing. What was said about the account is said
    /// about it under its new name.
    Rename {
        account: AccountKey,
        to: String,
    },
    /// Drop `account`, and the login parked for it, once somebody has answered the question
    /// its row asks first. What goes wrong is said in the window.
    Forget {
        account: AccountKey,
    },
    /// Spend one of `account`'s banked resets of `kind`, once its row's question is answered.
    SpendReset {
        account: AccountKey,
        kind: crate::ResetKind,
    },
    /// Write `account`, the one in use, into its tool's config where that names another
    /// account, as `pitboard use` with it does: the button on the notice that says Claude
    /// Code's config names another account. A change like a rename and not a switch, so
    /// nothing said about a switch or the account in use goes. Refused, writing nothing, where
    /// another account is in use by then. What it warned of is said beside the read after it,
    /// and what stopped it in the window.
    UpdateConfig {
        account: AccountKey,
    },
    /// Start again what still runs `account`'s tool on the login its switch to `account` left,
    /// where the tool's own command does it and the front offers to: the switch notice's
    /// Restart App Server, once the person confirmed. Codex's background app server stops and
    /// starts on the login in use, under the core's lock. Asked only while that notice offers
    /// it, and not again until it is over. Afterwards the notice says what still runs on the
    /// old login, read again; what stopped it is said in the window, and the offer stays.
    Restart {
        account: AccountKey,
    },
    /// Put away the login left in the file behind Claude Code's store, as the sheet for it
    /// says, `Sheet::Stow`: once that sheet has looked, and only while the file still holds
    /// what it looked at. Not where the login is of an account nobody enrolled, which the sheet
    /// says, and not a second time while one is under way. What goes wrong is said in the
    /// sheet; once it is done the sheet closes, what it did is said until somebody puts it
    /// away, and the accounts are read again.
    Stow,
    /// Somebody has read what putting away the login left in a file did, and put it away.
    DismissStowed,
    /// `pane` of the main window is shown, or its own button asks for what it shows to be
    /// read again, as Check Again and the activity's Refresh do: what it shows is read every
    /// time, as the Swift panes read it on every visit, since an app runs for days and a check
    /// fixed in a terminal since would otherwise still read as failing. For `Pane::Checks`,
    /// every check `pitboard doctor` makes; for `Pane::Activity`, what Pitboard has changed;
    /// for `Pane::Accounts`, the accounts where the numbers shown are a minute old, as for
    /// `Glanced`. What was shown stays meanwhile.
    PaneShown {
        pane: Pane,
    },
    /// Read the daily renewal schedule again, and the watch service where the settings offer
    /// it, as the settings do when they show them: a terminal can change either while the app
    /// runs.
    ReadSchedule,
    /// Hand renewing parked logins to this machine's own scheduler, or take it back: the
    /// settings' switch. One change at a time: the switch shows what was asked for until the
    /// scheduler has answered and the schedule has been read back, and pressed again meanwhile
    /// it does nothing. Turning it on is refused, with why, where this copy of the app has no
    /// command line that a schedule would keep reaching, and nothing is asked of the
    /// scheduler; turning it off never is, since that is how such a schedule is taken away.
    SetSchedule {
        on: bool,
    },
    /// Have this machine's own service manager run the automatic switch and the warm-ups from
    /// each sign-in, at the share the settings have, or take that away: the switch
    /// `MachineShown::watch_service` offers, on a front with no status item to keep Pitboard
    /// running once its window is closed, and taken only there. One change at a time, refused
    /// as `SetSchedule` is.
    SetWatchService {
        on: bool,
    },
    /// Taken only once the preferences are read, as `AtLimitShown::enabled` says.
    SetAtLimit {
        choice: AtLimit,
        at: u8,
    },
    /// Changes only the action, preserving shares whose snapshot may not have arrived yet.
    SetAtLimitChoice {
        choice: AtLimit,
    },
    /// Changes only the short-window share, preserving the current action and weekly share.
    SetAtLimitShare {
        at: u8,
    },
    /// Whether weekly limits trigger the chosen action, and the share kept for them.
    SetWeeklyLimit {
        on: bool,
        at: u8,
    },
    /// Changes only whether weekly limits trigger, retaining the current weekly share.
    SetWeeklyLimitEnabled {
        on: bool,
    },
    /// Changes only the weekly share, retaining whether its trigger is enabled.
    SetWeeklyLimitShare {
        at: u8,
    },
    /// Which account goes first when Pitboard picks one, taken as `SetAtLimit` is.
    SetOrder {
        order: SwitchOrder,
    },
    /// List `accounts`, all of one tool, first and in this order: the order every listing
    /// shows, and In Your Order tries them in.
    SetAccountOrder {
        accounts: Vec<AccountKey>,
    },
    /// Whether to show each limit’s pace, independent of automatic switching.
    SetShowPace {
        on: bool,
    },
    /// "Not Now" to a setup tip, kept with the app's preferences.
    DeclineTip {
        tip: Tip,
    },
    /// What the app's system says of opening the app at login. A setup step offers it for the
    /// app to do itself, which then says what its system says.
    OpensAtLogin {
        on: bool,
    },
    /// The settings, on what happens at a limit, from the tip that asks, which it ends.
    ShowLimits,
    /// Turned on, an account due is warmed up at once.
    SetWarm {
        account: AccountKey,
        on: bool,
    },
    /// Warm up accounts only from `from` to `to`, in minutes of the day, `to` up to 24 hours;
    /// a `from` later than `to` runs past midnight.
    SetWarmRange {
        from: u16,
        to: u16,
    },
    /// Warm up `account` now, whatever the span of the day: its own menu's **Warm Up Now**.
    /// One warm-up at a time: asked for while one is under way, it does nothing. What goes
    /// wrong is said in the window.
    WarmNow {
        account: AccountKey,
    },
    /// Look for the `pitboard` a terminal would run, as the settings do when they show it, and
    /// as an app does once it has linked its own onto the `PATH`.
    LookForCommandLine,
    /// An account's window opened, the one whose store is `store`: from a menu, the Dock, the
    /// account picker, or as the system brought it back. Its store is recorded before the
    /// app makes it, since a store made and never recorded would never be deleted, and once
    /// it is, `AccountWindowsShown::open` lists the window with the page it starts at. A
    /// store is compared without regard to case.
    WindowOpened {
        store: String,
    },
    /// The window whose store is `store` has closed.
    WindowClosed {
        store: String,
    },
    /// The page of the window whose store is `store` is now `url`: kept as the page it opens
    /// at next time, where it is one of its site's own pages and not its sign-in.
    PageShown {
        store: String,
        url: String,
    },
    /// Everything the window whose store is `store` keeps was removed, as somebody asked:
    /// the page it was last on goes too.
    WebsiteDataRemoved {
        store: String,
    },
    /// The app deleted the store `store`, which `AccountWindowsShown::deleting` asked for,
    /// and everything in it.
    StoreDeleted {
        store: String,
    },
    /// The app could not delete the store `store`, which something still holds: it stays
    /// recorded, and is asked for again after the next read.
    StoreHeld {
        store: String,
    },
    /// A Pitboard link the app was asked to open, as `text`, such as one the Share extension
    /// wrote. Nothing opens by itself: it waits in `AccountWindowsShown::picker` for somebody
    /// to choose an account, replacing one still waiting.
    LinkArrived {
        text: String,
    },
    /// Somebody chose the account whose store is `store` for the link `arrival` names, and
    /// the app opens that account's window: the link is its first page, or loads in it where
    /// it is open. Only once `LinkPicker::armed` says Open answers, and only for the link
    /// still waiting.
    OpenLink {
        arrival: u64,
        store: String,
    },
    /// The picker on the link `arrival` names was closed without a choice.
    DismissLink {
        arrival: u64,
    },
    /// A page of the window whose store is `store` started a download, which the app calls
    /// `id`, named `name` after the address it came from where that names one.
    DownloadStarted {
        id: String,
        store: String,
        name: Option<String>,
    },
    /// The download `id` is saving to `file`, the path the app chose with
    /// `download_destination`.
    DownloadSaving {
        id: String,
        file: String,
    },
    /// The download `id` has ended.
    DownloadEnded {
        id: String,
        end: DownloadEnd,
    },
    /// Somebody cleared the downloads of the window whose store is `store` that have ended.
    ClearDownloads {
        store: String,
    },
    /// Once `Snapshot::uninstall` was confirmed: nothing more is read or written until it ends.
    Uninstall,
    /// From a widget, a control or an intent, answered by `request` in `Snapshot::answers`.
    Outside {
        request: u64,
        ask: OutsideAsk,
    },
}

/// Never more than a click in the app does.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum OutsideAsk {
    /// `account`: its id in the widget feed
    Switch {
        account: String,
    },
    // the person let Pitboard quit the app an earlier Switch's answer asked about
    QuitAndSwitch {
        account: String,
    },
    Refresh,
}

// How a request from outside ended, in words, kept for the ten newest.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OutsideAnswer {
    pub request: u64,
    pub done: bool,
    pub said: String,
    // what an asker that can ask asks before sending QuitAndSwitch
    pub question: Option<Question>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Tip {
    UseCodex,
    AtLimit,
}

// What the app does once a limit of the account in use reaches the share chosen. Only Claude
// Code switches: Codex is notified of under Switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AtLimit {
    Nothing,
    Notify,
    Switch,
}

// Which account Pitboard offers or switches to first: the core's `Order`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SwitchOrder {
    MostLeft,
    ResetsSoonest,
    InYourOrder,
}

impl From<SwitchOrder> for pitboard_core::usage::Order {
    fn from(order: SwitchOrder) -> Self {
        match order {
            SwitchOrder::MostLeft => Self::MostLeft,
            SwitchOrder::ResetsSoonest => Self::ResetsSoonest,
            SwitchOrder::InYourOrder => Self::InYourOrder,
        }
    }
}

impl From<pitboard_core::usage::Order> for SwitchOrder {
    fn from(order: pitboard_core::usage::Order) -> Self {
        match order {
            pitboard_core::usage::Order::MostLeft => Self::MostLeft,
            pitboard_core::usage::Order::ResetsSoonest => Self::ResetsSoonest,
            pitboard_core::usage::Order::InYourOrder => Self::InYourOrder,
        }
    }
}

/// A sheet over the main window, as the Swift model's `AccountSheet` has them. Not called
/// `AccountSheet`, which the macOS app already has a type of.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Sheet {
    /// A new account, which means the tool's own sign-in in a browser. The tool it starts on,
    /// when something already said which.
    Add { tool: Option<Tool> },
    /// An enrolled account whose parked login can no longer be used, signed in to again
    /// through the same sign-in as a new one.
    SignInAgain { account: AccountKey },
    /// The account just added, under a label the core picked, to be given a name.
    Name { account: AccountKey, email: String },
    /// A new name for an enrolled account.
    Rename { account: AccountKey },
    /// Putting away the login Claude Code left in a file behind the keychain: put up, it
    /// looks at the file, and says whose the login is once that is known, before anything is
    /// changed. `Snapshot::stow_text` is what it says.
    Stow,
}

/// A sign-in under way, as far as its tool has said.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RunningSignIn {
    /// Tells this sign-in from any other, where the Swift model compared objects: one higher
    /// for each sign-in asked for.
    pub id: u64,
    /// The address the tool printed for a person to open when the browser did not open by
    /// itself, as printed, for the app to open or to copy into another browser. Read by the
    /// tool's own module.
    pub url: Option<String>,
    /// Whether to offer a field for the code the browser shows, which the tool is waiting to
    /// have typed back. Read by the tool's own module.
    pub wants_code: bool,
}

// The app a quit question asks to quit, for `account`: of an empty label before it has a name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QuitQuestion {
    pub(crate) account: Key,
    // as the core's holder detection names it and `OtherApps` takes it
    pub(crate) app: AppId,
    // as a person knows it: "ChatGPT"
    pub(crate) name: String,
}

// For a tool whose running sessions keep the account they started with until started again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RestartNeeded {
    // the command a person quits and starts again: `codex`
    pub program: String,
    // by its label alone, since the tool is named already
    pub from: String,
}

// What a tool's last switch said that the reads after it do not say again, until the tool no
// longer has that account signed in or somebody puts it away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LastSwitch {
    pub provider: ProviderId,
    pub to: Key,
    // when sessions already open will have picked it up, for a tool that follows by itself
    pub follows_at: Option<i64>,
    pub restart: Option<RestartNeeded>,
    // a sign-in that replaced the account's login in use, since no switch did
    pub said: Option<SignedIn>,
    pub warnings: Vec<Warning>,
    // what of what still runs on the login it left Pitboard can start again, until it has
    pub restartable: Option<crate::Restartable>,
    // for a tool whose app holds the login from when it is next opened
    pub opens: Option<Opens>,
    // where switching by itself made it
    pub back: Option<Back>,
}

// A sign-in that put `label` in use: `again` where it was added already, `in_its_app` where the
// tool's app signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SignedIn {
    pub label: String,
    pub again: bool,
    pub in_its_app: bool,
}

// What put the account in that app: a switch that closed it, or a sign-in in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Opens {
    // a switch, which closed `app` for it
    Switched { app: &'static str },
    // a sign-in in the app to an account it did not have in use before
    SignedIn(SignedIn),
}

// The account a switch by itself left, which Switch Back puts back in use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Back {
    pub from: Key,
    // when the limit it left resets
    pub resets_at: Option<i64>,
}

// Something a person asked for that did not happen, numbered one higher for each said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    pub id: u64,
    pub doing: Doing,
    pub cause: Cause,
    pub code: Option<String>,
    pub warnings: Vec<Warning>,
    // the account its next step is for
    pub account: Option<Key>,
}

// What was being done when something did not happen, which titles what `present` says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Doing {
    Switch { account: Key },
    CancelSwitch,
    // `again`: the account signed in to again, or none for a new one
    SignIn { again: Option<String> },
    Remove { account: Key },
    Rename { account: Key },
    UpdateConfig,
    // `what`, as a sentence names it: "Codex's background app server"
    Restart { what: String },
    TellWhose,
    CleanUp,
    ChangeWarm,
    ChangeOrder,
    Uninstall,
    Warm { account: Key },
    SpendReset { account: Key },
    ReadUsage,
}

// Why it did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cause {
    // the core's refusal, in the app's words, as the launch boundary worded it
    Refused { message: String },
    // the app holding the tool's login, as a person knows it, did not quit when asked
    StillOpen { app: String },
    // it quit, and part of it is still running
    PartStillRunning { app: String },
    // the core found no program for the tool
    ProgramMissing { tool: ProviderId },
    // the job came to nothing, so how it went is not known
    NotKnownHowItWent,
}

// What the model reads afresh each time an app shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Pane {
    Accounts,
    Activity,
    Checks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Place {
    Accounts,
    Activity,
    // doctor's checks, which the apps call Diagnostics
    Checks,
    Settings { section: SettingsSection },
    // what the first launch shows
    Welcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingsSection {
    General,
    Limits,
    Advanced,
    // Limits, opened on the warm-up's hours and its accounts' toggles
    WarmUp,
}

// Shown each time `serial` moves; a failure or a question asked from a menu is said in a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct WindowRequest {
    pub serial: u64,
    // none: the main window as it was left
    pub place: Option<Place>,
}

/// Why the last read of the accounts did not answer.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReadFailure {
    /// Stable, for the app to branch on: an offer survives its message changing.
    pub code: String,
    /// Pitboard's own sentence, which already says what to do, to show as it is.
    pub message: String,
}

/// Everything the model has to show, as of one moment.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Snapshot {
    /// One higher than the snapshot made before it. The listener is told only the newest of
    /// those waiting, and `snapshot` can give one it was never told, so an app can see 3 and
    /// then 5. It keeps the snapshot with the highest it has seen and drops any other.
    pub revision: u64,
    /// The parts that differ from the snapshot told before this one, numbered `since`. An app
    /// that shows that one shows only these again, and one that shows another shows every
    /// part, so no app compares them. What `snapshot` gives names every part.
    pub changed: Changed,
    /// Whether a read of the accounts is under way, so a Refresh button can say so.
    pub reading: bool,
    /// The question asked before Pitboard quits an app that holds a tool's login, for a
    /// switch, a sign-in or the account it shows, while it is asked.
    pub quit_question: Option<WindowQuestion>,
    /// The question a switch asks before it replaces a login its service refuses for good.
    pub replace_question: Option<WindowQuestion>,
    pub window_request: WindowRequest,
    /// The sign-in under way, from the moment it is asked for until it has finished, failed
    /// or been cancelled. Nothing else is signed in to meanwhile, so the rows hold back.
    pub signing_in: Option<RunningSignIn>,
    /// The sheet over the main window, while one is asked for.
    pub sheet: Option<Sheet>,
    /// What went wrong in the sheet that is up, said inside it, where what was typed is still
    /// there to correct: a sign-in started from it that could not start or finish, or a name
    /// it could not save. Numbered with the failures said in the window, and gone with the
    /// sheet.
    pub sheet_failure: Option<FailureText>,
    /// What the front's status item says, while it has one: `None` while its system gives it
    /// none, as `Intent::SurfacesChanged` last said.
    pub status_item: Option<StatusItemShown>,
    /// The accounts, a section per tool once there is more than one, each as its row.
    pub sections: Vec<AccountSection>,
    pub account_menu: AccountMenuShown,
    /// Everything to tell somebody that is not an account, the most pressing first.
    pub notices: Vec<PanelNotice>,
    /// What the menu says of the notices.
    pub menu_notices: MenuNotices,
    /// How far setting Pitboard up this machine is.
    pub footing: Footing,
    /// The one next thing to do on a machine that is not set up yet.
    pub setup: Option<SetupStep>,
    /// What the window's accounts pane shows: its list, or what stands in for one.
    pub accounts_shown: AccountsShown,
    /// What the menu says where it has no accounts to list.
    pub menu_accounts_note: Option<String>,
    // when the accounts were last read
    pub updated_at: Option<i64>,
    /// When the accounts were read, as the menu's Refresh item says it: "Updated 14:05".
    pub updated_menu: String,
    /// The same, as the window's subtitle says it.
    pub updated_window: String,
    /// What the sheet over the main window says, while one is up that names an account.
    pub sheet_text: Option<SheetText>,
    /// What a sign-in under way says.
    pub signing_in_text: Option<SigningInText>,
    /// What the sheet for putting away the login left in a file says, while it is up.
    pub stow_text: Option<StowText>,
    /// The alert for something asked for that did not happen, until somebody has read it.
    pub failure_alert: Option<AlertText>,
    /// What the settings and the window's other panes show of this machine rather than its
    /// accounts: daily renewal, doctor's checks, the activity log and the command line a
    /// terminal runs.
    pub machine: MachineShown,
    /// The account windows: which accounts have one, the windows open and what each loads,
    /// the windows to close and the stores to delete, the link waiting for an account, and
    /// the downloads.
    pub account_windows: AccountWindowsShown,
    // Uninstall Pitboard…, with its question
    pub uninstall: ItemOffer,
    pub removal: Option<RemovalShown>,
    pub welcome: WelcomeShown,
    /// One higher each time what a widget shows of the widget feed changed, which reloads
    /// widgets. Where the app named a file, only once the model has written it there.
    pub widget_revision: u64,
    pub answers: Vec<OutsideAnswer>,
    /// What the front offers to start Pitboard with from outside it, where it keeps such a
    /// list (`Front::keeps_quick_actions`): the Windows Jump List's tasks. `None` where the
    /// list stays as it was.
    #[uniffi(default)]
    pub quick_actions: Option<Vec<QuickAction>>,
}

/// One part of a [`Snapshot`], named for its field: each field but `revision` and `changed`
/// has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Part {
    Reading,
    QuitQuestion,
    ReplaceQuestion,
    WindowRequest,
    SigningIn,
    Sheet,
    SheetFailure,
    StatusItem,
    Sections,
    AccountMenu,
    Notices,
    MenuNotices,
    Footing,
    Setup,
    AccountsShown,
    MenuAccountsNote,
    UpdatedAt,
    UpdatedMenu,
    UpdatedWindow,
    SheetText,
    SigningInText,
    StowText,
    FailureAlert,
    Machine,
    AccountWindows,
    Uninstall,
    Removal,
    Welcome,
    WidgetRevision,
    Answers,
    QuickActions,
}

impl Part {
    /// Every part, in the order of the snapshot's fields, as `every_part` gives them.
    pub(crate) const EVERY: [Part; 31] = [
        Part::Reading,
        Part::QuitQuestion,
        Part::ReplaceQuestion,
        Part::WindowRequest,
        Part::SigningIn,
        Part::Sheet,
        Part::SheetFailure,
        Part::StatusItem,
        Part::Sections,
        Part::AccountMenu,
        Part::Notices,
        Part::MenuNotices,
        Part::Footing,
        Part::Setup,
        Part::AccountsShown,
        Part::MenuAccountsNote,
        Part::UpdatedAt,
        Part::UpdatedMenu,
        Part::UpdatedWindow,
        Part::SheetText,
        Part::SigningInText,
        Part::StowText,
        Part::FailureAlert,
        Part::Machine,
        Part::AccountWindows,
        Part::Uninstall,
        Part::Removal,
        Part::Welcome,
        Part::WidgetRevision,
        Part::Answers,
        Part::QuickActions,
    ];
}

/// The parts of a snapshot that differ from those of the snapshot numbered `since`, in the
/// order of the snapshot's fields.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Changed {
    pub since: u64,
    pub parts: Vec<Part>,
}

impl Changed {
    /// Every part, since the first snapshot: what `snapshot` gives, which the listener may
    /// never have been told.
    pub(crate) fn every() -> Changed {
        Changed {
            since: 0,
            parts: Part::EVERY.to_vec(),
        }
    }
}

impl Snapshot {
    /// The parts of this snapshot that differ from `before`'s, in the order of its fields. Each
    /// field is named, and there are as many comparisons as `Part::EVERY` holds parts, so a
    /// field added to `Snapshot` does not compile until it has a part there.
    pub(crate) fn parts_changed_since(&self, before: &Snapshot) -> Vec<Part> {
        let Snapshot {
            revision: _,
            changed: _,
            reading,
            quit_question,
            replace_question,
            window_request,
            signing_in,
            sheet,
            sheet_failure,
            status_item,
            sections,
            account_menu,
            notices,
            menu_notices,
            footing,
            setup,
            accounts_shown,
            menu_accounts_note,
            updated_at,
            updated_menu,
            updated_window,
            sheet_text,
            signing_in_text,
            stow_text,
            failure_alert,
            machine,
            account_windows,
            uninstall,
            removal,
            welcome,
            widget_revision,
            answers,
            quick_actions,
        } = self;
        let compared: [(Part, bool); Part::EVERY.len()] = [
            (Part::Reading, before.reading != *reading),
            (Part::QuitQuestion, before.quit_question != *quit_question),
            (
                Part::ReplaceQuestion,
                before.replace_question != *replace_question,
            ),
            (
                Part::WindowRequest,
                before.window_request != *window_request,
            ),
            (Part::SigningIn, before.signing_in != *signing_in),
            (Part::Sheet, before.sheet != *sheet),
            (Part::SheetFailure, before.sheet_failure != *sheet_failure),
            (Part::StatusItem, before.status_item != *status_item),
            (Part::Sections, before.sections != *sections),
            (Part::AccountMenu, before.account_menu != *account_menu),
            (Part::Notices, before.notices != *notices),
            (Part::MenuNotices, before.menu_notices != *menu_notices),
            (Part::Footing, before.footing != *footing),
            (Part::Setup, before.setup != *setup),
            (
                Part::AccountsShown,
                before.accounts_shown != *accounts_shown,
            ),
            (
                Part::MenuAccountsNote,
                before.menu_accounts_note != *menu_accounts_note,
            ),
            (Part::UpdatedAt, before.updated_at != *updated_at),
            (Part::UpdatedMenu, before.updated_menu != *updated_menu),
            (
                Part::UpdatedWindow,
                before.updated_window != *updated_window,
            ),
            (Part::SheetText, before.sheet_text != *sheet_text),
            (
                Part::SigningInText,
                before.signing_in_text != *signing_in_text,
            ),
            (Part::StowText, before.stow_text != *stow_text),
            (Part::FailureAlert, before.failure_alert != *failure_alert),
            (Part::Machine, before.machine != *machine),
            (
                Part::AccountWindows,
                before.account_windows != *account_windows,
            ),
            (Part::Uninstall, before.uninstall != *uninstall),
            (Part::Removal, before.removal != *removal),
            (Part::Welcome, before.welcome != *welcome),
            (
                Part::WidgetRevision,
                before.widget_revision != *widget_revision,
            ),
            (Part::Answers, before.answers != *answers),
            (Part::QuickActions, before.quick_actions != *quick_actions),
        ];
        (compared.into_iter())
            .filter_map(|(part, changed)| changed.then_some(part))
            .collect()
    }
}

/// What a platform's own code could not do. Every method of a trait an app implements
/// returns it, so an exception the app's code throws reaches the model as an error rather
/// than as a crash.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum PlatformError {
    #[error("{reason}")]
    Failed { reason: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for PlatformError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> PlatformError {
        PlatformError::Failed {
            reason: error.reason,
        }
    }
}

// A notification, posted once for what it says: an account near or past a limit, a login to
// sign in to again, what switching or warming up by itself came to, or how a request from
// outside ended.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Notice {
    // the same for the same news, so the system shows it once
    pub id: String,
    pub title: String,
    // the tool, beside another tool's accounts
    pub subtitle: Option<String>,
    pub body: String,
    // what a click on the notification hands back, as `Intent::NotificationClicked`
    pub clicked: String,
    pub button: Option<NoticeButton>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NoticeButton {
    pub kind: NoticeButtonKind,
    pub title: String,
    // what a click on it hands back, as `Intent::NotificationClicked`
    pub clicked: String,
}

/// What a notice's button does, which a front may show its own way: macOS beside a symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum NoticeButtonKind {
    SwitchTo,
    SwitchBack,
    SignInAgain,
}

// A button any notice can carry, by its title, for a system that registers each before any
// notice is posted, as macOS does.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NoticeButtonOffer {
    pub kind: NoticeButtonKind,
    pub title: String,
    // what it asks for always opens a window, so the system brings the app forward with it
    pub opens_window: bool,
}

// The app's system's notifications, called on a thread of the model's own. Asking for
// permission is the app's, and a refusal is no error: the window says the same either way.
#[uniffi::export(with_foreign)]
pub trait Notifier: Send + Sync {
    // This Mac and This PC show why it was refused, so the reason names no path or secret.
    fn post(&self, notice: Notice) -> Result<(), PlatformError>;
}

/// The person's own clock, as the app's system formats it: their locale, and whether they read
/// 12 or 24 hours. Asked as a snapshot is made, on the model's own thread, and as doctor's
/// checks are made, on the lane that makes them, which every method answers at once without
/// waiting on anything. Where one throws, the command line's form is said instead.
#[uniffi::export(with_foreign)]
pub trait LocalTime: Send + Sync {
    /// The time of `epoch`, in epoch seconds, as a clock shows it: "14:05", "2:05 PM". With
    /// its weekday abbreviated before it where `with_weekday` says so: "Wed 14:05".
    fn clock(&self, epoch: i64, with_weekday: bool) -> Result<String, PlatformError>;
    /// Whether two moments, in epoch seconds, fall on one day of the person's calendar, in
    /// their time zone: whether a clock time needs its weekday, which only the system knows.
    fn same_day(&self, first: i64, second: i64) -> Result<bool, PlatformError>;
    /// The date and time of `epoch`, in epoch seconds, as a list of what happened when says
    /// it, a date abbreviated and a time short. Where it throws, a change's own time is said
    /// instead, as the log keeps it and `pitboard log` prints it.
    fn date_and_time(&self, epoch: i64) -> Result<String, PlatformError>;
    // `minutes` past midnight, under a day, as the person's clock says it: "06:00", "6:00 AM".
    fn time_of_day(&self, minutes: u16) -> Result<String, PlatformError>;
    // The day of `epoch`, its month abbreviated and no year: "Nov 20", "20 Nov".
    fn date(&self, epoch: i64) -> Result<String, PlatformError>;
}

/// Told of every snapshot, by the app.
#[uniffi::export(with_foreign)]
pub trait Listener: Send + Sync {
    /// A newer snapshot, on a thread of the model's own, never the app's main thread, and
    /// one call at a time, in order. It may call `snapshot` and `send` on the model, and
    /// should hand the snapshot to the app's main thread and return: the next one waits.
    fn changed(&self, snapshot: Snapshot) -> Result<(), PlatformError>;
}

/// An app on this machine, as its own system names it, which `OtherApps` is asked about.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum AppId {
    /// A Mac app, by its bundle id.
    MacBundle { id: String },
    /// A Windows app, by its Application User Model ID, `<package family>!<app>`.
    WindowsAumid { id: String },
}

impl From<pitboard_core::holder::AppId> for AppId {
    fn from(app: pitboard_core::holder::AppId) -> AppId {
        use pitboard_core::holder::AppId as Core;
        match app {
            Core::MacBundle(id) => AppId::MacBundle { id: id.into() },
            Core::WindowsAumid(id) => AppId::WindowsAumid { id: id.into() },
            // The core's `AppId` is `non_exhaustive`, and a system it adds is given an `AppId`
            // here before any holder of it is found, as
            // `every_app_a_holder_names_is_one_the_apps_name` holds.
            _ => unreachable!("{app:?} is an app the apps do not name"),
        }
    }
}

#[cfg(any(test, feature = "fixture"))]
impl AppId {
    // What a stand-in keeps an app by, whichever system names it.
    pub(crate) fn id(&self) -> &str {
        match self {
            AppId::MacBundle { id } | AppId::WindowsAumid { id } => id,
        }
    }
}

/// The other apps on this machine that hold a tool's login, which Pitboard may quit and open
/// again for a switch. A front whose system has no such app Pitboard can quit names none, and
/// what holds a login there is said in words, as the command line says it.
#[uniffi::export(with_foreign)]
pub trait OtherApps: Send + Sync {
    /// Where the running copy of `app` was opened from, which is what `reopen` takes, or
    /// `None` when it is not running.
    fn running(&self, app: AppId) -> Result<Option<String>, PlatformError>;
    /// Asks `app` to quit the way a person quits it, which lets it ask about work in
    /// progress. Returns at once; the app may take a while, or decline.
    fn request_quit(&self, app: AppId) -> Result<(), PlatformError>;
    // Not `open`, which UniFFI 0.31.2 backticks into the C header and no C compiler takes.
    // front: brought to the front, for a sign-in in the app; otherwise behind Pitboard's window
    fn reopen(&self, location: String, front: bool) -> Result<(), PlatformError>;
}

/// The app's model. Making one starts its threads and asks nothing of anyone: the core is
/// made when the first read needs it, which can mean asking the person's login shell.
#[derive(uniffi::Object)]
pub struct PitboardModel {
    mailbox: Sender<Msg>,
    shown: Arc<Mutex<Snapshot>>,
    widget_feed: Arc<Mutex<Option<String>>>,
    /// Set once the model is stopped, after which the listener is told nothing more.
    stopped: Arc<AtomicBool>,
    actor: Mutex<Option<JoinHandle<()>>>,
    /// The sign-ins under way, which `shutdown` waits for.
    sign_ins: Arc<lanes::SignIns>,
    #[cfg(test)]
    next_look: Arc<lanes::NextLook>,
}

#[uniffi::export]
impl PitboardModel {
    /// The app's model, over the core the app's environment and location make, read the
    /// way the command line reads its own; over `other_apps`, the apps on this machine
    /// Pitboard may quit, where the front names any; posting what has run out through
    /// `notifier`; and saying clock times as `local_time` does, the person's own. Nothing runs
    /// by itself until the app sends `Intent::Start`.
    #[uniffi::constructor]
    pub fn new(
        launch: AppLaunch,
        listener: Arc<dyn Listener>,
        other_apps: Option<Arc<dyn OtherApps>>,
        notifier: Arc<dyn Notifier>,
        local_time: Arc<dyn LocalTime>,
    ) -> Arc<Self> {
        let pitboard = crate::pitboard_directory(launch.environment.clone());
        let handover = launch.handover.unwrap_or_default();
        PitboardModel::over(
            AppCore::for_app(launch.environment, launch.app_location, launch.front),
            listener,
            Platform {
                front: launch.front,
                other_apps,
                notifier,
                local_time,
                earlier: handover.preferences,
                windows: launch.account_windows.map(|windows| {
                    WindowsPlace::of(
                        launch.front,
                        windows,
                        &pitboard,
                        handover.windows,
                        windows::WEB_SCHEME,
                    )
                }),
                widget_feed: launch.widget_feed.map(PathBuf::from),
                link_scheme: None,
            },
            Cadence::APP,
        )
    }

    /// The last snapshot, for a first paint and whenever an app wants it, naming every part:
    /// the listener may never have been told it. A lock and a copy, on any thread, the
    /// listener's own included.
    pub fn snapshot(&self) -> Snapshot {
        lock(&self.shown).clone()
    }

    // The widget feed's text, file or not, for an intent in the app, set before its snapshot.
    pub fn widget_feed(&self) -> Option<String> {
        lock(&self.widget_feed).clone()
    }

    /// Asks the model for `intent`. Waits for nothing and calls nothing back: what comes of
    /// it is told to the listener. Once the model has stopped, nothing comes of it.
    pub fn send(&self, intent: Intent) {
        let _ = self.mailbox.send(Msg::Intent(intent));
    }

    /// Stops the model: its timers, its lanes once each has finished what it is doing, its
    /// listener, which is called no more once this returns, beyond a call already under way
    /// on its own thread, and every sign-in under way, which has stopped by the time this
    /// returns. Waits for the actor to end, which it does once it has taken the messages
    /// already in its mailbox, none of which waits on anything; then for the lane of calls
    /// to sign-ins, which stops each sign-in once the actor has gone, to have stopped each
    /// one's tool and waited for it, and for a sign-in still starting, or enrolling what it
    /// signed in to, to end, for no longer than ten seconds in all. Nothing else, and
    /// nothing a sign-in does waits on the listener, so the listener may call it too.
    ///
    /// For an app to call as it quits: the listener holds the app, which holds the model, so
    /// neither is freed before that, and the app's process ends once this returns, which
    /// ends no tool it started. Returning before the lane had stopped them, it let the
    /// process end first.
    pub fn shutdown(&self) {
        self.stop();
        let actor = self.actor.lock().ok().and_then(|mut actor| actor.take());
        if let Some(actor) = actor
            && actor.thread().id() != std::thread::current().id()
        {
            let _ = actor.join();
            let _ = self.sign_ins.stopped_within(SIGN_INS_STOP_WITHIN);
        }
    }
}

/// How long `shutdown` waits for the sign-ins under way to stop. One still starting can wait
/// on the person's login shell, which the core gives five seconds
/// (`host::unix::shell::PATIENCE`), and stops its tool at once once started. Past this the
/// app quits all the same.
const SIGN_INS_STOP_WITHIN: Duration = Duration::from_secs(10);

/// What the model asks of the app's own system.
pub(crate) struct Platform {
    /// Which app this is.
    pub(crate) front: Front,
    /// The apps on this machine Pitboard may quit, for a front that names them.
    pub(crate) other_apps: Option<Arc<dyn OtherApps>>,
    /// The system's notifications.
    pub(crate) notifier: Arc<dyn Notifier>,
    /// The person's own clock.
    pub(crate) local_time: Arc<dyn LocalTime>,
    /// The app's preferences as its earlier store held them, taken once.
    pub(crate) earlier: Option<EarlierPreferences>,
    /// Where the account windows' records are kept, for an app that keeps them.
    pub(crate) windows: Option<WindowsPlace>,
    /// Where the widget feed is written, for an app that names a file.
    pub(crate) widget_feed: Option<PathBuf>,
    /// The scheme of the Pitboard links this build answers, where its front has no account
    /// windows to name it: a fixture's, on such a front. A release's where `None`.
    pub(crate) link_scheme: Option<String>,
}

/// Where the account windows' records are kept and the key this launch's are kept under,
/// what the app's earlier store held of them, and the schemes their links and pages are on.
pub(crate) struct WindowsPlace {
    /// A directory of the app's own, which holds `windows.json`.
    pub(crate) directory: PathBuf,
    pub(crate) key: String,
    pub(crate) link_scheme: String,
    pub(crate) earlier: Option<EarlierWindowRecords>,
    /// The scheme every page a window keeps is on: `https`, or a fixture's own.
    pub(crate) web_scheme: String,
}

impl WindowsPlace {
    /// Where `front`'s app keeps the records `launch` names, for the Pitboard directory
    /// `pitboard`, as the environment gives it.
    pub(crate) fn of(
        front: Front,
        launch: AccountWindowsLaunch,
        pitboard: &str,
        earlier: Option<EarlierWindowRecords>,
        web_scheme: &str,
    ) -> WindowsPlace {
        WindowsPlace {
            directory: PathBuf::from(launch.directory),
            key: crate::account_windows::records::key(front, pitboard, launch.key),
            link_scheme: launch.link_scheme,
            earlier,
            web_scheme: web_scheme.into(),
        }
    }
}

impl PitboardModel {
    /// A model over `core` and `platform`, doing what it does by itself every `cadence`.
    pub(crate) fn over(
        core: Arc<AppCore>,
        listener: Arc<dyn Listener>,
        platform: Platform,
        cadence: Cadence,
    ) -> Arc<PitboardModel> {
        let clock = Clock::starting();
        let mut state = State::new(platform.front, cadence);
        if platform.widget_feed.is_some() {
            state.glance_to_a_file();
        }
        if let Some(scheme) = &platform.link_scheme {
            state.windows.reads_links_of(scheme);
        }
        if let Some(place) = &platform.windows {
            state.windows.on(
                platform.front.engine(),
                &place.link_scheme,
                &place.web_scheme,
            );
        }
        let first = present(&state, clock.now().epoch(), platform.local_time.as_ref());
        let shown = Arc::new(Mutex::new(first.clone()));
        let widget_feed = Arc::new(Mutex::new(None));
        let stopped = Arc::new(AtomicBool::new(false));
        let (mailbox, mail) = channel();
        let lanes = Lanes::open(
            core,
            platform.other_apps,
            platform.notifier,
            Arc::clone(&platform.local_time),
            lanes::Keeping {
                earlier: platform.earlier,
                windows: platform.windows.map(lanes::RecordsFile::of),
                widget_feed: platform.widget_feed,
            },
            cadence,
            &mailbox,
        );
        let sign_ins = lanes.sign_ins();
        #[cfg(test)]
        let next_look = lanes.next_look();
        let actor = Actor {
            state,
            lanes,
            shown: Arc::clone(&shown),
            widget_feed: Arc::clone(&widget_feed),
            tell: lanes::notifier(listener, first, Arc::clone(&stopped)),
            clock,
            local_time: platform.local_time,
        };
        let actor = std::thread::Builder::new()
            .name("pitboard-model".into())
            .spawn(move || actor.run(&mail))
            .expect("the system starts a thread for the model");
        Arc::new(PitboardModel {
            mailbox,
            shown,
            widget_feed,
            stopped,
            actor: Mutex::new(Some(actor)),
            sign_ins,
            #[cfg(test)]
            next_look,
        })
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.mailbox.send(Msg::Stop);
    }
}

/// Stops the model and waits for nothing: .NET's finalizer thread can be the one dropping
/// it, and must never wait on the model's threads.
impl Drop for PitboardModel {
    fn drop(&mut self) {
        self.stop();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A snapshot or a widget feed is whole whenever the lock is let go, so one held through a panic
    // is still worth showing.
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

// The timers count time awake, which stops while the machine sleeps, and a snapshot's time is
// the wall clock's.
struct Clock {
    started: Duration,
}

impl Clock {
    fn starting() -> Clock {
        Clock {
            started: pitboard_core::host::awake(),
        }
    }

    fn now(&self) -> Now {
        let epoch_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            });
        Now {
            running: pitboard_core::host::awake().saturating_sub(self.started),
            epoch_ms,
        }
    }
}

/// The actor thread's own: the state, the lanes, and where snapshots go.
struct Actor {
    state: State,
    lanes: Lanes,
    shown: Arc<Mutex<Snapshot>>,
    widget_feed: Arc<Mutex<Option<String>>>,
    tell: Sender<Snapshot>,
    clock: Clock,
    local_time: Arc<dyn LocalTime>,
}

impl Actor {
    /// Takes each message in turn, waiting no longer than the next timer, until told to
    /// stop. Dropping the lanes and the notifier's sender then ends their threads.
    fn run(mut self, mail: &Receiver<Msg>) {
        loop {
            let msg = match self.state.next_due() {
                None => mail.recv().unwrap_or(Msg::Stop),
                Some(due) => {
                    match mail.recv_timeout(due.saturating_sub(self.clock.now().running)) {
                        Ok(msg) => msg,
                        Err(RecvTimeoutError::Timeout) => Msg::Tick,
                        Err(RecvTimeoutError::Disconnected) => Msg::Stop,
                    }
                }
            };
            if matches!(msg, Msg::Stop) {
                return;
            }
            let now = self.clock.now();
            for job in self.state.apply(msg, now) {
                self.lanes.run(job);
            }
            let glance = crate::present::glance(&self.state, now.epoch(), self.local_time.as_ref());
            if let Some(job) = self.state.glanced(glance) {
                self.lanes.run(job);
            }
            let made = self.state.glance();
            let mut kept = lock(&self.widget_feed);
            if kept.as_deref() != made {
                *kept = made.map(str::to_owned);
            }
            drop(kept);
            self.publish(now);
        }
    }

    // Made before the lock is taken: making it asks the app's `LocalTime`, and the model never
    // holds a lock while it calls out. Its parts are compared, never its revision or what it
    // says changed, which the notifier says of what it tells.
    fn publish(&self, now: Now) {
        let mut made = present(&self.state, now.epoch(), self.local_time.as_ref());
        let mut shown = lock(&self.shown);
        if made.parts_changed_since(&shown).is_empty() {
            return;
        }
        made.revision = shown.revision + 1;
        *shown = made.clone();
        drop(shown);
        let _ = self.tell.send(made);
    }
}
