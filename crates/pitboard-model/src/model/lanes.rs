//! Where the model's jobs run, and the thread that tells an app what changed.
//!
//! Each lane is a thread of its own that takes jobs in the order they come and answers each
//! with [`Msg::Done`], as the Swift service's queues did. `reads` is the one queue of reads,
//! so a look for changes waits behind a read on the network exactly as it did there.
//! `changes` makes one change at a time, so a read answers while a switch waits on a lock or
//! on a service. `processes` asks what holds a tool's login, which lists processes and
//! nothing else, and asks the app's own code about the other apps it names, waiting while one
//! is given its time to quit. `discovery` asks which tools are installed, which can wait on
//! the person's login shell, and is needed before the first read can say anything useful
//! about it, so it waits behind nothing. `kept` reads and writes what the model keeps: in
//! Pitboard's directory, and the account windows' records in the app's own, read again as
//! each write is made, so another copy of the app's records stay as it wrote them. A lane ends
//! once the actor has gone and its last job is done.
//!
//! Each sign-in has a thread of its own, as the Swift model's SignInCalls made one for each
//! call that waits on a person in a browser: it starts the tool's sign-in, hands on what the
//! tool says until it stops, and then enrols what it signed in to, or lets it go, as it is
//! told. Typing a code back and stopping a sign-in run on `sign_in_calls`, apart from the
//! thread reading, which they would otherwise wait behind until the browser came back. The
//! model asks for the next sign-in's thread only once the one before has let go of the core's
//! one sign-in at a time, which a stop that stopped its tool says, and its thread's last
//! answer: that comes only once the tool's output has closed too, which a program the tool
//! started can hold open long after it. Once the actor has gone, that lane stops every
//! sign-in still under way, so each thread ends, and `PitboardModel::shutdown` waits until
//! it has.
//!
//! The watch on Pitboard's directory has a thread of its own too, which waits for the next
//! write to the account index or the readings and says each as it comes. It is stopped as the
//! lanes go, which waits for nothing, and before an uninstall, which waits until it has let go
//! of the directory.

use super::advice::Told;
use super::machine::Scheduled;
use super::preferences::Preferences;
use super::state::{Answer, Cadence, Job, Msg, QuitOutcome};
use super::{
    AppId, Changed, EarlierPreferences, Listener, LocalTime, Notifier, OtherApps, QuitQuestion,
    Snapshot, WindowsPlace,
};
use crate::account_windows::records::{self, Records};
use crate::{AppCore, Holding, Remedy, SignInSession};
use pitboard_core::app::AppFile;
use pitboard_core::duty::written::{Stop, Waited};
use pitboard_core::provider::ProviderId;
use pitboard_core::state::Key;
use pitboard_core::switch::Naming;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// Which lane a job runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lane {
    Reads,
    Changes,
    Processes,
    Discovery,
    /// The sign-in's own thread.
    SignIn,
    /// Typing a code back to a sign-in and stopping one.
    SignInCalls,
    /// What the model keeps of its own, read and written: in Pitboard's directory, and the
    /// account windows' records in the app's own.
    Kept,
    /// Posting through the app's system's notifications.
    Notify,
    /// The watch on Pitboard's directory's own thread.
    Watch,
    /// Warming up accounts, which runs Claude Code for seconds, apart from every read and
    /// change.
    Warm,
}

impl Job {
    /// The lane `self` runs on, as the Swift service put each call on its queue.
    pub(crate) fn lane(&self) -> Lane {
        match self {
            // The schedule, doctor and the log are read where the Swift service read them, on
            // its queue of reads, and changes to the schedule are made on its queue of changes,
            // one at a time with every other.
            Job::Read { .. }
            | Job::ReadOffline { .. }
            | Job::Look
            | Job::AutoLook { .. }
            | Job::ReadSchedule { .. }
            | Job::ReadWatchService { .. }
            | Job::Check
            | Job::ReadLog { .. }
            | Job::LookLeft => Lane::Reads,
            Job::Switch { .. }
            | Job::Replace { .. }
            | Job::Restart { .. }
            | Job::AutoSwitch { .. }
            | Job::Abandon
            | Job::Enrol { .. }
            | Job::Rename { .. }
            | Job::ReadTerms { .. }
            | Job::Forget { .. }
            | Job::SpendReset { .. }
            | Job::UpdateConfig { .. }
            | Job::Stow { .. }
            | Job::RepairSchedule
            | Job::SetSchedule { .. }
            | Job::SetWatchService { .. }
            | Job::SetWarm { .. }
            | Job::SetWarmRange { .. }
            | Job::PutInOrder { .. }
            | Job::Uninstall => Lane::Changes,
            Job::WarmUp | Job::WarmNow { .. } => Lane::Warm,
            Job::Holding { .. } | Job::Quit { .. } | Job::Open { .. } => Lane::Processes,
            // Where the login shell's `PATH` is asked, as the Swift service asked it for
            // `searchPath`, apart from every queue of its own.
            Job::AskInstalled | Job::FindCommandLine => Lane::Discovery,
            Job::SignIn { .. } | Job::SignInOver { .. } => Lane::SignIn,
            Job::PasteCode { .. } | Job::StopSignIn { .. } => Lane::SignInCalls,
            Job::LoadKept
            | Job::KeepTold { .. }
            | Job::KeepPreferences { .. }
            | Job::KeepWindows { .. }
            | Job::KeepGlance { .. }
            | Job::CheckShared { .. } => Lane::Kept,
            Job::Post { .. } => Lane::Notify,
            Job::Watch => Lane::Watch,
        }
    }
}

/// The lanes, as the actor hands them jobs. Dropped, they end.
pub(crate) struct Lanes {
    reads: Sender<Job>,
    changes: Sender<Job>,
    processes: Sender<Job>,
    discovery: Sender<Job>,
    sign_in_calls: Sender<Job>,
    kept: Sender<Job>,
    notify: Sender<Job>,
    warm: Sender<Job>,
    /// What a sign-in's own thread works with and answers to.
    worker: Arc<Worker>,
    answers: Sender<Msg>,
}

impl Lanes {
    /// The sign-ins under way, for the model to wait for as it shuts down: apart from the
    /// worker, which holds the core, so that the model holding them holds nothing else.
    pub(crate) fn sign_ins(&self) -> Arc<SignIns> {
        Arc::clone(&self.worker.sign_ins)
    }

    #[cfg(test)]
    pub(crate) fn next_look(&self) -> Arc<NextLook> {
        Arc::clone(&self.worker.next_look)
    }
}

/// What the model keeps that the app handed it or named: its preferences as its earlier
/// store held them, where the account windows' records are, and where the widget feed goes.
pub(crate) struct Keeping {
    pub(crate) earlier: Option<EarlierPreferences>,
    pub(crate) windows: Option<RecordsFile>,
    pub(crate) widget_feed: Option<PathBuf>,
}

/// The account windows' records: `windows.json` in the directory the app named, the key this
/// launch's are kept under in it, and what the app's earlier store held of them, the file's
/// stand-in until the file is there.
pub(crate) struct RecordsFile {
    pub(crate) path: PathBuf,
    pub(crate) key: String,
    pub(crate) earlier: Option<Records>,
}

impl RecordsFile {
    pub(crate) fn of(place: WindowsPlace) -> RecordsFile {
        RecordsFile {
            path: place.directory.join(records::FILE),
            key: place.key,
            earlier: place.earlier.as_ref().map(Records::earlier),
        }
    }

    /// The file as it is now: its text, `None` where it is not there, and an error where it
    /// is there and cannot be read.
    fn read(&self) -> std::io::Result<Option<String>> {
        pitboard_core::app::read_file(&self.path)
    }
}

impl Lanes {
    /// Starts the lanes over `core`, `other_apps`, `notifier` and the person's clock,
    /// `local_time`, answering to `answers`, giving an app as long to quit as `cadence` says,
    /// with what the model keeps as `keeping` says.
    pub(crate) fn open(
        core: Arc<AppCore>,
        other_apps: Option<Arc<dyn OtherApps>>,
        notifier: Arc<dyn Notifier>,
        local_time: Arc<dyn LocalTime>,
        keeping: Keeping,
        cadence: Cadence,
        answers: &Sender<Msg>,
    ) -> Lanes {
        let worker = Arc::new(Worker {
            core,
            other_apps,
            notifier,
            local_time,
            earlier: keeping.earlier,
            windows: keeping.windows,
            widget_feed: keeping.widget_feed,
            quit_within: cadence.quit_within,
            quit_checked_every: cadence.quit_checked_every,
            sign_ins: Arc::default(),
            watch: Watching::default(),
            #[cfg(test)]
            next_look: Arc::default(),
        });
        Lanes {
            reads: lane("pitboard-reads", &worker, answers, |_| {}),
            changes: lane("pitboard-changes", &worker, answers, |_| {}),
            processes: lane("pitboard-processes", &worker, answers, |_| {}),
            discovery: lane("pitboard-discovery", &worker, answers, |_| {}),
            // Once the actor has gone, nothing is left to say a sign-in is over, so every one
            // still under way is stopped.
            sign_in_calls: lane("pitboard-sign-in-calls", &worker, answers, |worker| {
                worker.sign_ins.close();
            }),
            kept: lane("pitboard-kept", &worker, answers, |_| {}),
            notify: lane("pitboard-notify", &worker, answers, |_| {}),
            warm: lane("pitboard-warm", &worker, answers, |_| {}),
            worker,
            answers: answers.clone(),
        }
    }

    /// Hands `job` to its lane, and waits for nothing.
    pub(crate) fn run(&self, job: Job) {
        let lane = match job.lane() {
            Lane::Reads => &self.reads,
            Lane::Changes => &self.changes,
            Lane::Processes => &self.processes,
            Lane::Discovery => &self.discovery,
            Lane::SignInCalls => &self.sign_in_calls,
            Lane::Kept => &self.kept,
            Lane::Notify => &self.notify,
            Lane::Warm => &self.warm,
            Lane::SignIn => return self.sign_in(job),
            Lane::Watch => return self.watch(),
        };
        // A lane that has gone has nothing left to answer to.
        let _ = lane.send(job);
    }

    /// Starts the watch on a thread of its own, unless one is under way or the lanes have
    /// gone. One the system cannot start comes to nothing.
    fn watch(&self) {
        if !self.worker.watch.begin() {
            return;
        }
        let worker = Arc::clone(&self.worker);
        let answers = self.answers.clone();
        let started = std::thread::Builder::new()
            .name("pitboard-watch".into())
            .spawn(move || watching(&worker, &answers));
        if started.is_err() {
            self.worker.watch.end();
            let _ = self.answers.send(Msg::Done(Answer::Lost(Job::Watch)));
        }
    }

    /// Starts a sign-in on a thread of its own, or tells one whether to enrol.
    fn sign_in(&self, job: Job) {
        match job {
            Job::SignIn { id, tool, again } => self.start_sign_in(id, tool, again, |run| {
                std::thread::Builder::new()
                    .name("pitboard-sign-in".into())
                    .spawn(run)
                    .map(drop)
            }),
            Job::SignInOver { id, enrol } => self.worker.sign_ins.tell(id, enrol),
            // Every other job has a lane of its own.
            _ => {}
        }
    }

    /// Starts the sign-in `id` on the thread `spawn` starts. One the system cannot start comes
    /// to nothing, as one that stops with a panic does: this runs on the actor's own thread,
    /// which a panic would stop, and the model with it.
    fn start_sign_in(
        &self,
        id: u64,
        tool: ProviderId,
        again: Option<String>,
        spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
    ) {
        let (tell, told) = channel();
        self.worker.sign_ins.begin(id, tell);
        let worker = Arc::clone(&self.worker);
        let answers = self.answers.clone();
        let lost = Job::SignIn {
            id,
            tool,
            again: again.clone(),
        };
        let started = spawn(Box::new(move || {
            signing_in(&worker, &answers, id, tool, again, &told);
        }));
        if started.is_err() {
            self.worker.sign_ins.end(id);
            let _ = self.answers.send(Msg::Done(Answer::Lost(lost)));
        }
    }
}

// The actor has gone, and nothing is left to take what the watch hears.
impl Drop for Lanes {
    fn drop(&mut self) {
        self.worker.watch.close();
    }
}

/// A lane named `name`, which does `closing` once the actor has gone and its last job is
/// done.
fn lane(
    name: &str,
    worker: &Arc<Worker>,
    answers: &Sender<Msg>,
    closing: fn(&Worker),
) -> Sender<Job> {
    let (jobs, taken) = channel::<Job>();
    let worker = Arc::clone(worker);
    let answers = answers.clone();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            for job in taken {
                // The core does not panic on purpose, and a panic there must not stop every
                // job after it, so it is taken as the job coming to nothing.
                let answer = catch_unwind(AssertUnwindSafe(|| worker.work(job.clone())))
                    .unwrap_or(Answer::Lost(job));
                if answers.send(Msg::Done(answer)).is_err() {
                    break;
                }
            }
            closing(&worker);
        })
        .expect("the system starts a thread for one of the model's lanes");
    jobs
}

/// A sign-in on a thread of its own, as `Job::SignIn` starts one. Starting the tool can wait
/// on the person's login shell, and reading what it says waits on a person in a browser.
///
/// Once the tool has stopped saying anything, it waits to be told whether to enrol what the
/// tool signed in to, which only the sign-in still under way is. A sign-in that is not is
/// stopped, which reaps a tool that ended by itself and stops one the model has gone from.
///
/// Its last answer, whichever way it goes, comes once nothing of it holds the core's one
/// sign-in at a time: its tool could not start, or has finished or been stopped and waited
/// for, or what it was doing came to nothing. The model starts the next sign-in then, unless
/// a stop from the lane of sign-in calls said so first: a tool stopped while reading what it
/// says goes on being read until its output closes, which a program it started can put off
/// for as long as that program runs.
fn signing_in(
    worker: &Worker,
    answers: &Sender<Msg>,
    id: u64,
    tool: ProviderId,
    again: Option<String>,
    told: &Receiver<bool>,
) {
    let tell = |answer| answers.send(Msg::Done(answer)).is_ok();
    let started = catch_unwind(AssertUnwindSafe(|| {
        worker.core.sign_in(tool, again.clone())
    }));
    let session = match started {
        Ok(Ok(session)) => session,
        Ok(Err(error)) => {
            tell(Answer::SignInStarted {
                id,
                started: Err(error),
                put_back: None,
            });
            return worker.sign_ins.end(id);
        }
        Err(_) => {
            tell(Answer::Lost(Job::SignIn { id, tool, again }));
            return worker.sign_ins.end(id);
        }
    };
    let enrol = worker.sign_ins.started(id, &session)
        && tell(Answer::SignInStarted {
            id,
            started: Ok(()),
            put_back: session.put_back.clone(),
        })
        && {
            // A read that stopped with a panic is taken as the tool having stopped saying
            // anything, so the sign-in is still over, one way or the other.
            let _ = catch_unwind(AssertUnwindSafe(|| {
                while let Some(text) = session.next_line() {
                    let step = session.step();
                    if !tell(Answer::SignInSaid { id, text, step }) {
                        break;
                    }
                }
            }));
            // Too late to stop it from here: what it signed in to may be being enrolled.
            worker.sign_ins.quiet(id);
            tell(Answer::SignInQuiet { id })
        }
        && told.recv().unwrap_or(false);
    if enrol {
        let answer = match catch_unwind(AssertUnwindSafe(|| session.finish())) {
            Ok(done) => Answer::SignInFinished { id, done },
            Err(_) => Answer::Lost(Job::SignInOver { id, enrol: true }),
        };
        tell(answer);
    } else {
        // A stop that panicked dropped what it held as it unwound, the core's one sign-in at
        // a time with it, and the next sign-in waits for this answer, so it is given
        // whatever the stop came to.
        let _ = catch_unwind(AssertUnwindSafe(|| session.cancel()));
        tell(Answer::SignInStopped { id });
    }
    worker.sign_ins.end(id);
}

/// The watch's own thread, as `Job::Watch` starts it: each write it hears is said, and where
/// nothing is watched that is said once, until a watch begins again. A watch that stopped with
/// a panic comes to nothing, which the model takes as nothing watched.
fn watching(worker: &Worker, answers: &Sender<Msg>) {
    let tell = |answer| answers.send(Msg::Done(answer)).is_ok();
    let watched = catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut written) = worker.core.written() else {
            tell(Answer::Unwatched);
            return;
        };
        if !worker.watch.made(written.stop_handle()) {
            return;
        }
        let mut unwatched = false;
        loop {
            let told = match written.wait(Duration::MAX) {
                Waited::Written => {
                    unwatched = false;
                    tell(Answer::Written)
                }
                Waited::Unwatched if !unwatched => {
                    unwatched = true;
                    tell(Answer::Unwatched)
                }
                Waited::Unwatched | Waited::Elapsed => true,
                Waited::Stopped => false,
            };
            if !told {
                return;
            }
        }
    }));
    if watched.is_err() {
        tell(Answer::Lost(Job::Watch));
    }
    worker.watch.end();
}

/// The watch on Pitboard's directory, which the lanes start and stop and its own thread runs.
#[derive(Default)]
pub(crate) struct Watching {
    held: Mutex<WatchHeld>,
    /// Told as its thread ends.
    ended: Condvar,
}

#[derive(Default)]
struct WatchHeld {
    /// The lanes have gone: no watch begins, and the one under way stops.
    closed: bool,
    /// A thread is watching, or making its watch.
    running: bool,
    /// Asked to stop before its watch was made.
    stopped: bool,
    /// What stops its wait, once its watch is made.
    stop: Option<Stop>,
}

impl Watching {
    fn held(&self) -> MutexGuard<'_, WatchHeld> {
        // Every change here is whole whenever the lock is let go.
        self.held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A watch is to begin: false where one is under way or the lanes have gone.
    fn begin(&self) -> bool {
        let mut held = self.held();
        if held.closed || held.running {
            return false;
        }
        held.running = true;
        held.stopped = false;
        true
    }

    /// The thread has made its watch, which `stop` stops: false where it was stopped
    /// meanwhile, when it is let go of at once.
    fn made(&self, stop: Stop) -> bool {
        let mut held = self.held();
        if held.closed || held.stopped {
            return false;
        }
        held.stop = Some(stop);
        true
    }

    /// The thread has let go of its watch.
    fn end(&self) {
        let mut held = self.held();
        held.running = false;
        held.stop = None;
        self.ended.notify_all();
    }

    /// Stops the watch, and returns once its thread has let go of Pitboard's directory.
    fn stop(&self) {
        let mut held = self.held();
        held.stopped = true;
        if let Some(stop) = held.stop.take() {
            stop.stop();
        }
        drop(
            self.ended
                .wait_while(held, |held| held.running)
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
    }

    /// The lanes have gone: the watch stops, waited for by nothing.
    fn close(&self) {
        let mut held = self.held();
        held.closed = true;
        if let Some(stop) = held.stop.take() {
            stop.stop();
        }
    }
}

/// The sign-ins under way, by id, which the actor's jobs and each sign-in's own thread
/// share: the session to type a code back to and to stop, from when its tool has started
/// until it stops saying anything, and the word its thread waits for after that.
#[derive(Default)]
pub(crate) struct SignIns {
    held: Mutex<Held>,
    /// Told each time a sign-in is stopped from here or its thread ends.
    changed: Condvar,
}

#[derive(Default)]
struct Held {
    /// Set once the model has gone, after which a sign-in that starts is stopped at once.
    closed: bool,
    running: HashMap<u64, Running>,
}

struct Running {
    session: Option<Arc<SignInSession>>,
    over: Option<Sender<bool>>,
    /// Its tool has been stopped and waited for from here, so nothing of it is left running
    /// but its thread, which may still be reading what the tool's output was held open by.
    stopped: bool,
}

impl SignIns {
    fn held(&self) -> MutexGuard<'_, Held> {
        // Every change here is whole whenever the lock is let go.
        self.held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The sign-in `id` is starting, and `over` is how its thread is told whether to enrol.
    pub(crate) fn begin(&self, id: u64, over: Sender<bool>) {
        self.held().running.insert(
            id,
            Running {
                session: None,
                over: Some(over),
                stopped: false,
            },
        );
    }

    /// The tool of the sign-in `id` has started as `session`, which a code can be typed back
    /// to and which can be stopped from now on. False once the model has gone, when it is to
    /// be stopped at once.
    pub(crate) fn started(&self, id: u64, session: &Arc<SignInSession>) -> bool {
        let mut held = self.held();
        if held.closed {
            return false;
        }
        match held.running.get_mut(&id) {
            Some(running) => {
                running.session = Some(Arc::clone(session));
                true
            }
            None => false,
        }
    }

    /// The tool of the sign-in `id` has stopped saying anything, and is no longer typed to or
    /// stopped from outside.
    pub(crate) fn quiet(&self, id: u64) {
        if let Some(running) = self.held().running.get_mut(&id) {
            running.session = None;
        }
    }

    /// The session of the sign-in `id`, while a code can be typed back to it.
    pub(crate) fn session(&self, id: u64) -> Option<Arc<SignInSession>> {
        self.held()
            .running
            .get(&id)
            .and_then(|running| running.session.clone())
    }

    /// Tells the thread of the sign-in `id` whether to enrol what its tool signed in to.
    pub(crate) fn tell(&self, id: u64, enrol: bool) {
        let over = self
            .held()
            .running
            .get_mut(&id)
            .and_then(|running| running.over.take());
        if let Some(over) = over {
            let _ = over.send(enrol);
        }
    }

    /// The thread of the sign-in `id` has ended.
    pub(crate) fn end(&self, id: u64) {
        self.held().running.remove(&id);
        self.changed.notify_all();
    }

    /// The model has gone: every sign-in still under way is stopped, and every thread
    /// waiting to be told whether to enrol is told not to, by its word going. Returns once
    /// each tool it stops has stopped and been waited for, and says so of each.
    pub(crate) fn close(&self) {
        let stopping: Vec<(u64, Arc<SignInSession>)> = {
            let mut held = self.held();
            held.closed = true;
            held.running
                .iter_mut()
                .filter_map(|(&id, running)| {
                    running.over = None;
                    running.session.take().map(|session| (id, session))
                })
                .collect()
        };
        for (id, session) in stopping {
            session.cancel();
            if let Some(running) = self.held().running.get_mut(&id) {
                running.stopped = true;
            }
            self.changed.notify_all();
        }
    }

    /// Waits, once closed, for no longer than `within`, until nothing a sign-in started may
    /// still be running: each sign-in's tool has been stopped from here, or its thread has
    /// ended. That covers one still starting, which stops its tool as it starts, one whose
    /// thread was waiting to be told whether to enrol, which stops its tool once told not
    /// to, and one enrolling what it signed in to. Whether every one did.
    pub(crate) fn stopped_within(&self, within: Duration) -> bool {
        let held = self.held();
        let (held, waited) = self
            .changed
            .wait_timeout_while(held, within, |held| {
                held.running.values().any(|running| !running.stopped)
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        drop(held);
        !waited.timed_out()
    }
}

/// What every lane works with.
pub(crate) struct Worker {
    pub(crate) core: Arc<AppCore>,
    pub(crate) other_apps: Option<Arc<dyn OtherApps>>,
    pub(crate) notifier: Arc<dyn Notifier>,
    /// The person's clock, which doctor's checks say their moments on.
    pub(crate) local_time: Arc<dyn LocalTime>,
    pub(crate) earlier: Option<EarlierPreferences>,
    pub(crate) windows: Option<RecordsFile>,
    pub(crate) widget_feed: Option<PathBuf>,
    pub(crate) quit_within: Duration,
    pub(crate) quit_checked_every: Duration,
    pub(crate) sign_ins: Arc<SignIns>,
    pub(crate) watch: Watching,
    #[cfg(test)]
    pub(crate) next_look: Arc<NextLook>,
}

// Where a test holds the next look for changes, on the lane of reads before it reads anything.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct NextLook(Mutex<Option<(Sender<()>, Receiver<()>)>>);

#[cfg(test)]
impl NextLook {
    // The receiver hears once the look waits, and it goes on once the sender is dropped.
    pub(crate) fn hold(&self) -> (Receiver<()>, Sender<()>) {
        let (arrived, arrival) = channel();
        let (release, held) = channel();
        *self.0.lock().expect("a test's own lock") = Some((arrived, held));
        (arrival, release)
    }

    fn wait_if_held(&self) {
        let asked = self.0.lock().expect("a test's own lock").take();
        if let Some((arrived, held)) = asked {
            let _ = arrived.send(());
            let _ = held.recv();
        }
    }
}

impl Worker {
    /// Does `job` with the core or the app's own code, either of which may block: the core
    /// on the keychain, a lock, the network or the login shell, and an app given its time to
    /// quit for as long as `quit_within`.
    pub(crate) fn work(&self, job: Job) -> Answer {
        let core = &self.core;
        match job {
            Job::Read { ticket, fresh } => {
                // Before the read: a session can record newer numbers, and a terminal can
                // switch, while the read waits on a service. One job, where the Swift awaited
                // each of the three calls on its queue of reads, so no look runs between
                // them.
                let readings_before = core.readings_changed_at();
                let changed_before = core.changed_at();
                let read = core.status(fresh).map(Box::new);
                Answer::Read {
                    ticket,
                    readings_before,
                    changed_before,
                    read,
                    warm: core.warm_overview(),
                }
            }
            Job::ReadOffline { why } => Answer::ReadOffline {
                why,
                read: core.status_offline().map(Box::new),
                warm: core.warm_overview(),
            },
            Job::Look => {
                #[cfg(test)]
                self.next_look.wait_if_held();
                Answer::Looked {
                    changed: core.changed_at(),
                    measured: core.readings_changed_at(),
                }
            }
            Job::AskInstalled => {
                let tools = core.installed();
                let terms_due = tools
                    .iter()
                    .copied()
                    .filter(|&tool| !tool.terms().is_empty() && core.terms_due(tool))
                    .collect();
                Answer::Installed { tools, terms_due }
            }
            Job::ReadTerms { tool, then } => Answer::TermsRead {
                tool,
                then,
                done: core.terms_read(tool),
            },
            Job::Holding { account, then } => {
                let holdings = core.holding(account.provider);
                Answer::Held {
                    question: holder(&holdings, self.other_apps.as_deref(), &account),
                    account,
                    then,
                }
            }
            // Only asked of a question `holder` asked, which it asks only of other apps.
            Job::Quit { question, then } => Answer::Quit {
                outcome: self
                    .other_apps
                    .as_deref()
                    .map_or(QuitOutcome::StillRunning, |apps| {
                        quit(
                            apps,
                            &question.app,
                            self.quit_within,
                            self.quit_checked_every,
                            || core.holds_app(question.account.provider, &question.app),
                            pitboard_core::host::awake,
                        )
                    }),
                question,
                then,
            },
            Job::Switch { account, reopen } => Answer::Switched {
                done: core.switch_to(&account),
                account,
                reopen,
            },
            Job::Replace { account } => Answer::Switched {
                done: core.replace_with(&account),
                account,
                reopen: None,
            },
            Job::AutoLook { policy } => Answer::AutoLooked {
                policy,
                looked: core.auto_look(policy),
            },
            Job::AutoSwitch { policy } => Answer::AutoSwitched {
                policy,
                done: core.auto_switch(policy),
            },
            Job::WarmUp => Answer::WarmedUp {
                asked: None,
                done: core.warm_up(),
            },
            Job::WarmNow { account } => Answer::WarmedUp {
                done: core.warm_now(&account),
                asked: Some(account),
            },
            Job::PutInOrder { accounts } => Answer::PutInOrder {
                done: core.put_in_order(&accounts),
            },
            Job::SetWarm { account, on } => Answer::WarmSet {
                done: core
                    .warm_turn(&account, on)
                    .and_then(|()| core.warm_overview()),
            },
            Job::SetWarmRange { from, to } => Answer::WarmSet {
                done: core
                    .warm_range(from, to)
                    .and_then(|()| core.warm_overview()),
            },
            // One that cannot be opened again is the person's to open: nothing here mends it.
            Job::Open {
                location,
                tool,
                front,
            } => {
                let may = if front {
                    !core.moving(tool)
                } else {
                    core.whole(tool)
                };
                let opened = may
                    && self
                        .other_apps
                        .as_ref()
                        .is_some_and(|apps| apps.reopen(location, front).is_ok());
                Answer::Opened {
                    tool,
                    front,
                    opened,
                }
            }
            Job::Abandon => Answer::Abandoned(core.abandon_recovery()),
            Job::Enrol {
                tool,
                again,
                from,
                reopen,
            } => Answer::Enrolled {
                done: core
                    .enroll_current(tool, again.clone().map_or(Naming::FromEmail, Naming::As)),
                tool,
                again,
                from,
                reopen,
            },
            Job::Rename { account, to, from } => Answer::Renamed {
                done: core.rename(&account, &to),
                account,
                to,
                from,
            },
            Job::Forget { account } => Answer::Forgot {
                done: core.forget(&account),
                account,
            },
            Job::SpendReset { account, kind } => Answer::SpentReset {
                done: core.spend_reset(&account, kind),
                account,
            },
            Job::UpdateConfig { account } => Answer::ConfigUpdated(core.update_config(&account)),
            Job::Restart {
                account,
                restartable,
            } => Answer::Restarted {
                done: core.restart(account.provider, &restartable),
                account,
                restartable,
            },
            Job::LookLeft => Answer::LookedLeft(core.left_login()),
            Job::Stow { seen, from } => Answer::Stowed {
                done: core.stow(&seen),
                from,
            },
            // Nothing kept, a record that is there and cannot be read, and one that does not
            // read as a record of what was told, are each nothing told. The record is written
            // whole the next time something is told, over one that could not be read too: at
            // worst a run-out is notified once more. Preferences that are there and cannot be
            // read are not none: they are left as they are, and never written over unread.
            // Nor are the account windows' records that are there and cannot be read as
            // records, whatever reads them.
            Job::LoadKept => Answer::Kept {
                told: core
                    .app_file(AppFile::Told)
                    .ok()
                    .flatten()
                    .and_then(|text| serde_json::from_str::<Told>(&text).ok())
                    .unwrap_or_default(),
                preferences: core
                    .app_file(AppFile::Preferences)
                    .ok()
                    .map(|text| Preferences::kept(text.as_deref(), self.earlier.as_ref())),
                windows: self
                    .windows
                    .as_ref()
                    .and_then(|file| records::load(&file.read(), &file.key, file.earlier.as_ref())),
            },
            // Read again as it is written, so what another copy of the app wrote of its own
            // directory's since is kept, and never written over where it cannot be read as
            // records.
            Job::KeepWindows { entry, write } => {
                if let Some(file) = &self.windows
                    && let Some(text) =
                        records::kept(&file.read(), &file.key, file.earlier.as_ref(), &entry)
                    && let Ok(permit) = core.permit()
                {
                    let _ = pitboard_core::app::write_file(permit, &file.path, &text);
                }
                Answer::WindowsKept { write }
            }
            Job::KeepGlance { text, reload } => {
                if let Some(path) = &self.widget_feed
                    && let Ok(permit) = core.permit()
                {
                    let _ = pitboard_core::app::write_file(permit, path, &text);
                }
                Answer::GlanceKept { reload }
            }
            Job::CheckShared { stores } => Answer::SharedChecked {
                shared: self.windows.as_ref().and_then(|file| {
                    records::shared(
                        &file.read(),
                        &file.key,
                        file.earlier.as_ref(),
                        &stores,
                        |directory| Path::new(directory).exists(),
                    )
                }),
                stores,
            },
            Job::KeepPreferences { preferences } => {
                if let Some(body) = preferences.text() {
                    let _ = core.keep_app_file(AppFile::Preferences, &body);
                }
                Answer::Saved
            }
            Job::KeepTold { told } => {
                if let Ok(body) = serde_json::to_string(&told) {
                    let _ = core.keep_app_file(AppFile::Told, &body);
                }
                Answer::Saved
            }
            Job::Post { notice } => Answer::Posted {
                title: notice.title.clone(),
                refused: self
                    .notifier
                    .post(notice)
                    .err()
                    .map(|refused| refused.to_string()),
            },
            Job::RepairSchedule => Answer::Repaired {
                repaired: core.schedule_repair(),
                own: core.own_command_line(),
            },
            Job::ReadSchedule { after_change } => Answer::ScheduleRead {
                schedule: core.schedule(),
                own: core.own_command_line(),
                after_change,
            },
            Job::SetSchedule { on } => {
                let own = core.own_command_line();
                Answer::ScheduleSet {
                    outcome: set_schedule(on, own, |on| {
                        if on {
                            core.schedule_install().map(drop)
                        } else {
                            core.schedule_uninstall().map(drop)
                        }
                    }),
                    own,
                }
            }
            Job::ReadWatchService { after_change } => Answer::WatchServiceRead {
                service: core.watch_service(),
                own: core.own_command_line(),
                after_change,
            },
            Job::SetWatchService { on, switching } => {
                let own = core.own_command_line();
                Answer::WatchServiceSet {
                    outcome: set_schedule(on, own, |on| {
                        if on {
                            core.watch_service_install(switching).map(drop)
                        } else {
                            core.watch_service_uninstall().map(drop)
                        }
                    }),
                    own,
                }
            }
            Job::Check => Answer::Checked {
                doctored: core.doctor(self.local_time.as_ref()),
            },
            Job::ReadLog { limit } => Answer::Logged {
                changes: core.log(limit),
            },
            Job::FindCommandLine => Answer::CommandLineFound {
                found: core.command_line(),
                own: core.own_command_line(),
            },
            Job::Uninstall => {
                self.watch.stop();
                let done = core.uninstall();
                if done.is_ok()
                    && let Some(path) = &self.widget_feed
                {
                    let _ = std::fs::remove_file(path);
                }
                Answer::Uninstalled(done)
            }
            // Typed back as the Swift model typed it, whatever comes of it: the tool says
            // itself whether it took the code.
            Job::PasteCode { id, code } => {
                if let Some(session) = self.sign_ins.session(id) {
                    let _ = session.paste(&code);
                }
                Answer::Pasted
            }
            // A stop that stopped the tool has waited for it and let go of the core's one
            // sign-in at a time, so it says so, and the next sign-in starts without waiting
            // for the sign-in's own thread: that answers only once the tool's output has
            // closed, which a program the tool started can hold open long after the tool was
            // stopped, as `codex login` does once Codex's npm launcher is killed.
            Job::StopSignIn { id } => {
                if self
                    .sign_ins
                    .session(id)
                    .is_some_and(|session| session.cancel())
                {
                    Answer::SignInStopped { id }
                } else {
                    Answer::Stopped
                }
            }
            // A sign-in and the watch run on threads of their own, and never here.
            Job::SignIn { .. } | Job::SignInOver { .. } | Job::Watch => Answer::Lost(job),
        }
    }
}

/// Turns daily renewal or the watch service on or off through `change`, which asks the
/// system's scheduler, as MachineModel.swift's `setSchedule` did. Turning one on is refused
/// before the scheduler is asked where the command line inside this copy, `own`, is not one a
/// job would keep reaching, so nothing writes a job that fails every time without telling
/// anyone. Turning one off never is: that is how such a job is taken away.
pub(crate) fn set_schedule(
    on: bool,
    own: crate::OwnCommandLine,
    change: impl FnOnce(bool) -> Result<(), crate::PitboardError>,
) -> Scheduled {
    if on && !own.lasting() {
        return Scheduled::CannotSchedule;
    }
    match change(on) {
        Ok(()) => Scheduled::Done,
        Err(error) => Scheduled::Refused(error),
    }
}

/// An app on this machine running `account`'s tool with its login in memory, that Pitboard may
/// quit and open again, as the question to ask about it. Asked of the core,
/// which read the process list into `holdings`, and only taken where the app is running:
/// what is left of one that has gone cannot be quit. An app whose own code cannot say
/// whether it runs is asked about, since the process list says it does. With no `other_apps`
/// nothing is asked: the app is the person's to quit, as the switch's warning says.
pub(crate) fn holder(
    holdings: &[Holding],
    other_apps: Option<&dyn OtherApps>,
    account: &Key,
) -> Option<QuitQuestion> {
    let apps = other_apps?;
    // A tool whose switch waits for everything that holds its login has an app quit for it only
    // where that one app is all that does: quitting it while anything else still holds the login,
    // another app included, would gain nothing but a refused switch.
    if account.provider.waits_for_holders()
        && !matches!(holdings, [only] if matches!(only.remedy, Remedy::ReopenApp { .. }))
    {
        return None;
    }
    holdings.iter().find_map(|held| match &held.remedy {
        Remedy::ReopenApp { app, name } => {
            let running = !matches!(apps.running(app.clone()), Ok(None));
            running.then(|| QuitQuestion {
                account: account.clone(),
                app: app.clone(),
                name: name.clone(),
            })
        }
        Remedy::Restart | Remedy::Run { .. } | Remedy::Do { .. } => None,
    })
}

/// Asks the app `app` to quit and waits until it has, for as long as `within`, asking every
/// `every` whether it still runs. One not running is not asked. An app whose own code fails
/// to answer is taken as still running, and one it fails to ask is still running, so nothing
/// is switched under it.
pub(crate) fn quit(
    apps: &dyn OtherApps,
    app: &AppId,
    within: Duration,
    every: Duration,
    held: impl Fn() -> bool,
    awake: impl Fn() -> Duration,
) -> QuitOutcome {
    let copy = match apps.running(app.clone()) {
        Ok(Some(copy)) => copy,
        Ok(None) => return QuitOutcome::NotRunning,
        Err(_) => return QuitOutcome::StillRunning,
    };
    if apps.request_quit(app.clone()).is_err() {
        return QuitOutcome::StillRunning;
    }
    let deadline = awake() + within;
    let wait = |until: &dyn Fn() -> bool| {
        while !until() {
            let now = awake();
            if now >= deadline {
                return false;
            }
            std::thread::sleep(every.min(deadline - now));
        }
        true
    };
    if !wait(&|| matches!(apps.running(app.clone()), Ok(None))) {
        return QuitOutcome::StillRunning;
    }
    if !wait(&|| !held()) {
        return QuitOutcome::Lingering { copy };
    }
    QuitOutcome::Quit { copy }
}

/// Starts the one thread that calls `listener`, with each snapshot sent to the returned
/// sender, in the order they were sent. One thread, so revisions arrive in the order they
/// were made, which several threads calling at once would not keep.
///
/// Where several are waiting, only the newest is told: an app shows the newest and drops
/// the rest. Each told names the parts that changed since the one told before it, the first
/// since `first`, which `snapshot` gives until another is made, so an app that shows that one
/// shows only those again. Once `stopped` is set nothing more is told. The thread ends once
/// the sender has gone, and drops the listener then.
pub(crate) fn notifier(
    listener: Arc<dyn Listener>,
    first: Snapshot,
    stopped: Arc<AtomicBool>,
) -> Sender<Snapshot> {
    let (tell, told) = channel::<Snapshot>();
    std::thread::Builder::new()
        .name("pitboard-notifier".into())
        .spawn(move || notify(listener.as_ref(), first, &told, &stopped))
        .expect("the system starts a thread for the model's listener");
    tell
}

fn notify(
    listener: &dyn Listener,
    mut last: Snapshot,
    told: &Receiver<Snapshot>,
    stopped: &AtomicBool,
) {
    while let Ok(mut snapshot) = told.recv() {
        while let Ok(newer) = told.try_recv() {
            snapshot = newer;
        }
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        snapshot.changed = Changed {
            since: last.revision,
            parts: snapshot.parts_changed_since(&last),
        };
        last = snapshot.clone();
        // What the app could not take in is the app's to say. The next snapshot comes all the
        // same, changed since this one, so an app that did not show this one shows all of it.
        let _ = listener.changed(snapshot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Front;
    use crate::model::Intent;
    use crate::model::QuitQuestion;
    use crate::model::state::{After, Cadence, Now, State};
    use crate::model::testing::platform::{PATIENCE, Posted, StandInApps, Told};
    use crate::model::testing::records::{CHATGPT_CODEX, CLAUDE, chatgpt_holding, mac_app};
    use crate::model::testing::world::World;
    use crate::model::{Part, Sheet};
    use pitboard_core::host::awake;
    use pitboard_core::provider::ProviderId;
    use pitboard_core::testing::fs as files;
    use std::time::Instant;

    const CHATGPT: &str = crate::model::testing::records::CHATGPT;

    fn worker(core: Arc<AppCore>, apps: Arc<StandInApps>) -> Worker {
        Worker {
            core,
            other_apps: Some(apps),
            notifier: Arc::new(Posted::default()),
            local_time: Arc::new(crate::present::testing::Utc),
            earlier: None,
            windows: None,
            widget_feed: None,
            quit_within: Duration::from_millis(50),
            quit_checked_every: Duration::from_millis(5),
            sign_ins: Arc::default(),
            watch: Watching::default(),
            next_look: Arc::default(),
        }
    }

    /// The read the state asks for first, once what is installed is in.
    fn a_read(worker: &Worker) -> Job {
        let mut state = State::new(Front::MacMenuBar, Cadence::APP);
        let now = Now {
            running: Duration::ZERO,
            epoch_ms: 0,
        };
        state.apply(Msg::Intent(Intent::Refresh { asked: false }), now);
        let answer = worker.work(Job::AskInstalled);
        let mut jobs = state.apply(Msg::Done(answer), now);
        jobs.pop().expect("a read")
    }

    #[test]
    fn a_notification_the_system_refused_answers_with_why() {
        let world = World::new("refused-post");
        let mut worker = worker(world.core(), StandInApps::new(&[], true));
        let ran_out = crate::present::words::ran_out("work", "5-hour");
        let notice = crate::model::Notice {
            id: "claude/work/session/-1800018000".into(),
            title: ran_out.clone(),
            subtitle: None,
            body: crate::present::words::other_used("spare", Some(80)),
            clicked: "accounts".into(),
            button: None,
        };
        let answered = |worker: &Worker| match worker.work(Job::Post {
            notice: notice.clone(),
        }) {
            Answer::Posted { title, refused } => (title, refused),
            _ => panic!("a post answers as one"),
        };
        assert_eq!(answered(&worker), (ran_out.clone(), None));

        worker.notifier = Arc::new(Posted::refusing("COMException 0x80070490"));
        assert_eq!(
            answered(&worker),
            (ran_out, Some("COMException 0x80070490".into()))
        );
    }

    /// A read takes when the readings and the index were last written as they stood before
    /// it, though the read itself records what it measured: taken after, a session's newer
    /// numbers recorded while the read waited counted as seen though nothing showed them.
    #[test]
    fn a_read_takes_the_stamps_as_they_stood_before_it() {
        let world = World::new("stamps");
        world.enrolled("work", "here", 10.0);
        let core = world.core();
        let worker = worker(Arc::clone(&core), StandInApps::new(&[], true));
        let job = a_read(&worker);
        let (readings, changed) = (core.readings_changed_at(), core.changed_at());
        let Answer::Read {
            readings_before,
            changed_before,
            read,
            ..
        } = worker.work(job)
        else {
            panic!("a read answers as one");
        };
        assert!(read.is_ok());
        assert_eq!((readings_before, changed_before), (readings, changed));
        assert!(
            core.readings_changed_at() > readings_before,
            "the read recorded what it measured"
        );
    }

    /// Reads answer while a switch runs, as the Swift service's queue of reads answered
    /// while its queue of changes waited: a switch and giving up are changes, made one at a
    /// time on a lane of their own, and what holds a login and quitting an app are asked on
    /// another, which lists processes and waits on apps and never on the network.
    #[test]
    fn a_switch_runs_on_a_lane_of_its_own() {
        let question = QuitQuestion {
            account: Key::new(ProviderId::Codex, "work"),
            app: mac_app(CHATGPT),
            name: "ChatGPT".into(),
        };
        let switch = Job::Switch {
            account: Key::new(ProviderId::Codex, "work"),
            reopen: None,
        };
        assert_eq!(switch.lane(), Lane::Changes);
        assert_eq!(Job::Abandon.lane(), Lane::Changes);
        for change in [
            Job::Enrol {
                tool: ProviderId::Codex,
                again: None,
                from: None,
                reopen: None,
            },
            Job::Rename {
                account: Key::new(ProviderId::Claude, "work"),
                to: "office".into(),
                from: None,
            },
            Job::Forget {
                account: Key::new(ProviderId::Claude, "spare"),
            },
            Job::SpendReset {
                account: Key::new(ProviderId::Codex, "work"),
                kind: crate::ResetKind::Full,
            },
            Job::UpdateConfig {
                account: Key::new(ProviderId::Claude, "work"),
            },
        ] {
            assert_eq!(change.lane(), Lane::Changes, "{change:?}");
        }
        for job in [
            Job::Holding {
                account: Key::new(ProviderId::Codex, "work"),
                then: After::Switch,
            },
            Job::Quit {
                question,
                then: After::Switch,
            },
            Job::Open {
                location: "/Applications/ChatGPT.app".into(),
                tool: ProviderId::Codex,
                front: false,
            },
        ] {
            assert_eq!(job.lane(), Lane::Processes, "{job:?}");
        }
        assert_eq!(Job::Look.lane(), Lane::Reads);
        assert_eq!(Job::AskInstalled.lane(), Lane::Discovery);
    }

    /// The look at whether to switch Claude Code by itself reads files and claims nothing, so
    /// it answers on the lane of reads while a switch waits. The switch it may lead to is a
    /// change, made one at a time with every other.
    #[test]
    fn a_look_whether_to_switch_by_itself_runs_with_the_reads() {
        let policy = pitboard_core::duty::autoswitch::Policy::default();
        assert_eq!(Job::AutoLook { policy }.lane(), Lane::Reads);
        assert_eq!(Job::AutoSwitch { policy }.lane(), Lane::Changes);
    }

    /// Only a running app holding the tool is asked about, on the real core, whose holder
    /// detection reads the process list: `switching.rs` has it over the holdings a test says.
    /// What is left of an app that has gone cannot be quit, and a tool nothing holds is
    /// switched at once: ChatGPT holds Codex's login, not Claude Code's.
    #[test]
    fn the_core_says_which_running_app_holds_a_login() {
        let world = World::new("holder");
        world.host.runs_at("codex", &[CHATGPT_CODEX, "codex"]);
        let apps = StandInApps::new(&[CHATGPT], true);
        let worker = worker(world.core(), Arc::clone(&apps));

        let held = |account: Key| match worker.work(Job::Holding {
            account,
            then: After::Switch,
        }) {
            Answer::Held { question, .. } => question,
            other => panic!("not what holds the login: {other:?}"),
        };
        assert_eq!(
            held(Key::new(ProviderId::Codex, "spare")),
            Some(QuitQuestion {
                account: Key::new(ProviderId::Codex, "spare"),
                app: mac_app(CHATGPT),
                name: "ChatGPT".into(),
            })
        );
        assert_eq!(
            held(Key::new(ProviderId::Claude, "personal")),
            None,
            "not Claude Code's login"
        );

        apps.set_running(&[]);
        assert_eq!(
            held(Key::new(ProviderId::Codex, "spare")),
            None,
            "gone, so nothing to quit"
        );
        assert!(apps.asked().is_empty(), "and nothing was asked to quit");
    }

    /// A tool whose sessions are started again by a person, or by a command, has nothing
    /// for Pitboard to quit.
    #[test]
    fn only_an_app_pitboard_may_reopen_is_asked_about() {
        let apps = StandInApps::new(&[CHATGPT], true);
        let sessions = Holding {
            kind: "session".into(),
            phrase: "2 `codex` sessions".into(),
            pids: vec![1, 2],
            remedy: Remedy::Restart,
        };
        let daemon = Holding {
            kind: "app_server_daemon".into(),
            phrase: "Codex's background app server".into(),
            pids: vec![3],
            remedy: Remedy::Run {
                command: "codex app-server daemon restart".into(),
            },
        };
        assert_eq!(
            holder(
                &[sessions, daemon],
                Some(apps.as_ref()),
                &Key::new(ProviderId::Codex, "w")
            ),
            None
        );
        let found = holder(
            &[chatgpt_holding()],
            Some(apps.as_ref()),
            &Key::new(ProviderId::Codex, "w"),
        );
        assert_eq!(found.map(|q| q.name), Some("ChatGPT".into()));
    }

    /// An app whose own code cannot say whether it runs is asked about: the core's process
    /// list says it does, and switched under it, it would go on with the account left.
    #[test]
    fn an_app_nobody_can_see_is_taken_as_running() {
        let apps = StandInApps::new(&[], true);
        apps.fail_running(true);
        let found = holder(
            &[chatgpt_holding()],
            Some(apps.as_ref()),
            &Key::new(ProviderId::Codex, "w"),
        );
        assert_eq!(found.map(|q| q.app), Some(mac_app(CHATGPT)));
    }

    /// An app that quits when asked is waited for, and the copy that ran is the one to open
    /// again; one not running is not asked; one that does not quit is given its time and no
    /// more, and is left running.
    #[test]
    fn an_app_is_given_its_time_to_quit_and_no_more() {
        let apps = StandInApps::new(&[CHATGPT], true);
        let within = Duration::from_millis(50);
        let every = Duration::from_millis(5);
        assert_eq!(
            quit(
                apps.as_ref(),
                &mac_app(CHATGPT),
                within,
                every,
                || false,
                awake
            ),
            QuitOutcome::Quit {
                copy: StandInApps::copy_of(CHATGPT)
            }
        );
        assert_eq!(
            quit(
                apps.as_ref(),
                &mac_app(CHATGPT),
                within,
                every,
                || false,
                awake
            ),
            QuitOutcome::NotRunning
        );
        assert_eq!(
            apps.asked(),
            [format!("quit {CHATGPT}")],
            "one not running is not asked"
        );

        let busy = StandInApps::new(&[CHATGPT], false);
        let within = Duration::from_millis(100);
        let started = Instant::now();
        assert_eq!(
            quit(
                busy.as_ref(),
                &mac_app(CHATGPT),
                within,
                every,
                || false,
                awake
            ),
            QuitOutcome::StillRunning
        );
        assert!(started.elapsed() >= within);
        assert!(busy.is_running(CHATGPT));
    }

    // An hour asleep while ChatGPT is asked to quit, after which it quits within 20 seconds
    // awake: QueryPerformanceCounter, Instant's clock on Windows, counts the hour.
    #[test]
    fn a_sleep_while_an_app_is_asked_to_quit_takes_none_of_its_wait() {
        let quit_across_a_sleep = |counted: bool| {
            let apps = StandInApps::new(&[CHATGPT], false);
            let reads = std::sync::atomic::AtomicU64::new(0);
            let awake = || {
                let read = reads.fetch_add(1, Ordering::SeqCst);
                if read == 20 {
                    apps.set_running(&[]);
                }
                let slept = if counted && read >= 2 { 3600 } else { 0 };
                Duration::from_secs(read + slept)
            };
            let within = Duration::from_secs(30);
            quit(
                apps.as_ref(),
                &mac_app(CHATGPT),
                within,
                Duration::from_millis(1),
                || false,
                awake,
            )
        };
        assert_eq!(
            quit_across_a_sleep(false),
            QuitOutcome::Quit {
                copy: StandInApps::copy_of(CHATGPT)
            }
        );
        assert_eq!(quit_across_a_sleep(true), QuitOutcome::StillRunning);
    }

    /// While it waits it asks whether the app still runs every so often, and not more:
    /// thirty seconds at every 200 milliseconds is 150 questions, not a busy loop.
    #[test]
    fn an_app_given_its_time_is_asked_after_it_every_so_often() {
        assert_eq!(Cadence::APP.quit_within, Duration::from_secs(30));
        assert_eq!(Cadence::APP.quit_checked_every, Duration::from_millis(200));
        let busy = StandInApps::new(&[CHATGPT], false);
        let outcome = quit(
            busy.as_ref(),
            &mac_app(CHATGPT),
            Duration::from_millis(100),
            Duration::from_millis(20),
            || false,
            awake,
        );
        assert_eq!(outcome, QuitOutcome::StillRunning);
        // Once before asking it to quit, then at 0, 20, 40, 60, 80 and 100 ms, give or take
        // a slow machine's sleeps, which only ever ask less: never fewer than once before
        // and once at the end.
        let asked = busy.running_calls();
        assert!((2..=7).contains(&asked), "asked {asked} times");
    }

    /// An app whose own code fails is still running as far as Pitboard can tell, so nothing
    /// is switched under it: failing to say where it runs, failing to ask it, and failing to
    /// say it has gone all end as an app still open.
    #[test]
    fn an_app_nobody_can_ask_or_see_go_is_still_running() {
        let every = Duration::from_millis(5);
        let within = Duration::from_millis(30);
        let unseen = StandInApps::new(&[CHATGPT], true);
        unseen.fail_running(true);
        assert_eq!(
            quit(
                unseen.as_ref(),
                &mac_app(CHATGPT),
                within,
                every,
                || false,
                awake
            ),
            QuitOutcome::StillRunning
        );
        assert!(
            unseen.asked().is_empty(),
            "nothing asked of an app not seen"
        );

        let unasked = StandInApps::new(&[CHATGPT], true);
        unasked.fail_quit(true);
        assert_eq!(
            quit(
                unasked.as_ref(),
                &mac_app(CHATGPT),
                within,
                every,
                || false,
                awake
            ),
            QuitOutcome::StillRunning
        );
        assert!(unasked.is_running(CHATGPT));
    }

    /// A sign-in runs on a thread of its own, which is told whether to enrol, and a code typed
    /// back and a stop run on the lane of sign-in calls, apart from it and from every other
    /// lane: the thread waits on a browser, and the Swift model's SignInCalls ran each of
    /// those calls apart from the one reading.
    #[test]
    fn a_sign_in_runs_on_a_thread_of_its_own() {
        for job in [
            Job::SignIn {
                id: 1,
                tool: ProviderId::Claude,
                again: None,
            },
            Job::SignInOver { id: 1, enrol: true },
        ] {
            assert_eq!(job.lane(), Lane::SignIn, "{job:?}");
        }
        for job in [
            Job::PasteCode {
                id: 1,
                code: "c#s".into(),
            },
            Job::StopSignIn { id: 1 },
        ] {
            assert_eq!(job.lane(), Lane::SignInCalls, "{job:?}");
        }
    }

    /// A sign-in's thread is told once whether to enrol. Once the model has gone, its word
    /// goes, which tells it not to, and a sign-in whose tool starts after that is stopped as
    /// it starts: nothing is left to say it is over.
    #[test]
    fn a_sign_in_is_told_once_and_let_go_once_the_model_has_gone() {
        let sign_ins = SignIns::default();
        let (tell, told) = channel();
        sign_ins.begin(1, tell);
        sign_ins.tell(1, true);
        sign_ins.tell(1, false);
        assert_eq!(told.try_recv(), Ok(true));
        assert!(told.try_recv().is_err(), "told once");

        let mut world = World::new("let-go");
        let claude = world.claude_stand_in();
        let core = world.core();
        let (tell, told) = channel();
        sign_ins.begin(2, tell);
        let session = core
            .sign_in(ProviderId::Claude, None)
            .expect("the stand-in starts");
        // Once it has written its process id, so that it stopping below is not taken from
        // one stopped before it wrote it.
        assert!(claude.is_running(), "the stand-in started");
        assert!(sign_ins.started(2, &session));
        assert!(sign_ins.session(2).is_some());
        sign_ins.quiet(2);
        assert!(
            sign_ins.session(2).is_none(),
            "nothing typed to or stopped once quiet"
        );

        let (tell_late, told_late) = channel();
        sign_ins.begin(3, tell_late);
        sign_ins.close();
        assert!(told.recv().is_err(), "let go");
        assert!(told_late.recv().is_err(), "let go before it started");
        assert!(!sign_ins.started(3, &session), "stopped as it starts");
        session.cancel();
        let stopped = Instant::now();
        while claude.is_running() {
            assert!(
                stopped.elapsed() < Duration::from_secs(20),
                "the stand-in stopped"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Closing stops each sign-in whose tool has started, and has stopped it and waited for
    /// it by the time it returns. The sign-ins have stopped once every one's tool has been
    /// stopped from here or its thread has ended: one still starting holds them up until its
    /// thread ends, for no longer than asked, and one whose tool was stopped does not, though
    /// its thread may still be reading what the tool said.
    #[test]
    fn the_sign_ins_have_stopped_once_each_tool_has_or_its_thread_has_ended() {
        let sign_ins = Arc::new(SignIns::default());
        let mut world = World::new("stopped-within");
        let claude = world.claude_stand_in();
        let core = world.core();
        let (tell, _told) = channel();
        sign_ins.begin(1, tell);
        let session = core
            .sign_in(ProviderId::Claude, None)
            .expect("the stand-in starts");
        assert!(sign_ins.started(1, &session));
        let (tell, _told_starting) = channel();
        sign_ins.begin(2, tell);
        // It writes its process id before it says anything.
        assert!(session.next_line().is_some(), "the stand-in says something");
        assert!(claude.is_running());

        sign_ins.close();
        assert!(!claude.is_running(), "stopped and waited for as it closes");
        assert!(
            !sign_ins.stopped_within(Duration::from_millis(50)),
            "one still starting"
        );
        let (answer, answered) = channel();
        let waiting = {
            let sign_ins = Arc::clone(&sign_ins);
            std::thread::spawn(move || {
                let _ = answer.send(sign_ins.stopped_within(Duration::from_secs(20)));
            })
        };
        assert_eq!(
            answered.recv_timeout(Duration::from_millis(50)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout),
            "still waiting for the one starting"
        );
        sign_ins.end(2);
        assert_eq!(
            answered.recv_timeout(Duration::from_secs(20)),
            Ok(true),
            "stopped once it ended"
        );
        waiting.join().expect("the thread that waits");
    }

    /// A sign-in whose thread the system cannot start comes to nothing, as one whose thread
    /// stops with a panic does, which the model says as a failure. It starts on the actor's
    /// own thread, where a panic stopped the model, which answered no intent after it, and
    /// nothing is left waiting to be told whether to enrol.
    #[test]
    fn a_sign_in_whose_thread_cannot_start_comes_to_nothing() {
        let world = World::new("no-thread");
        let (answers, answered) = channel();
        let lanes = Lanes::open(
            world.core(),
            Some(StandInApps::new(&[], true)),
            Arc::new(Posted::default()),
            Arc::new(crate::present::testing::Utc),
            Keeping {
                earlier: None,
                windows: None,
                widget_feed: None,
            },
            Cadence::APP,
            &answers,
        );
        let refused = catch_unwind(AssertUnwindSafe(|| {
            lanes.start_sign_in(1, ProviderId::Claude, None, |_| {
                Err(std::io::Error::other("no thread left"))
            });
        }));
        assert!(refused.is_ok(), "the actor's thread goes on");
        let answer = answered
            .recv_timeout(Duration::from_secs(20))
            .expect("an answer");
        assert!(
            matches!(
                &answer,
                Msg::Done(Answer::Lost(Job::SignIn { id: 1, tool, again: None }))
                    if *tool == ProviderId::Claude
            ),
            "{answer:?}"
        );
        assert!(
            lanes.worker.sign_ins.held().running.is_empty(),
            "nothing left waiting"
        );
    }

    /// A code typed back and a stop reach a sign-in only while its tool has started and is
    /// saying something: before, there is nothing to reach, and after, what it signed in to
    /// may be being enrolled. A stop that stops the tool says so by the sign-in's id, since by
    /// then the tool has been waited for and the core's one sign-in at a time let go of, and
    /// one that reaches nothing says nothing of it.
    #[test]
    fn a_code_and_a_stop_reach_only_a_tool_that_has_started_and_still_speaks() {
        let mut world = World::new("reach");
        let claude = world.claude_stand_in();
        let core = world.core();
        let worker = worker(Arc::clone(&core), StandInApps::new(&[], true));
        let (tell, _told) = channel();
        worker.sign_ins.begin(1, tell);
        let paste = Job::PasteCode {
            id: 1,
            code: "the-code#the-state".into(),
        };
        assert!(matches!(worker.work(paste.clone()), Answer::Pasted));

        let session = core
            .sign_in(ProviderId::Claude, None)
            .expect("the stand-in starts");
        assert!(worker.sign_ins.started(1, &session));
        let mut said = String::new();
        while !said.contains("Paste code") {
            said.push_str(&session.next_line().expect("the stand-in's prompt"));
        }
        assert!(matches!(worker.work(paste), Answer::Pasted));
        let typed = Instant::now();
        while claude.typed().is_empty() {
            assert!(
                typed.elapsed() < Duration::from_secs(20),
                "typed to the tool"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            claude.typed(),
            ["the-code#the-state"],
            "the one typed once it started"
        );
        // Stops the stand-in, which ends once it has taken the code, and reaps it.
        session.cancel();

        // In the same home, at once: the cancel has let go of the core's one sign-in at a
        // time by the time it returns, whatever processes other tests start meanwhile.
        let session = core
            .sign_in(ProviderId::Claude, None)
            .expect("the stand-in starts again");
        assert!(worker.sign_ins.started(1, &session));
        // It writes its process id before it says anything.
        assert!(session.next_line().is_some(), "the stand-in says something");
        let stopped = worker.work(Job::StopSignIn { id: 1 });
        assert!(
            matches!(stopped, Answer::SignInStopped { id: 1 }),
            "{stopped:?}"
        );
        assert!(!claude.is_running(), "stopped and waited for as it answers");
        assert!(
            core.sign_in(ProviderId::Claude, None)
                .expect("the one sign-in at a time let go of")
                .cancel(),
            "the next stopped too"
        );
        assert!(matches!(
            worker.work(Job::StopSignIn { id: 1 }),
            Answer::Stopped
        ));
        worker.sign_ins.quiet(1);
        assert!(matches!(
            worker.work(Job::StopSignIn { id: 1 }),
            Answer::Stopped
        ));
    }

    /// What is about the machine runs where the Swift service ran it: the schedule, doctor and
    /// the log on the lane of reads, so they answer while a switch waits; the repair, a
    /// change to the schedule and a renewal on the lane of changes, one at a time with every
    /// other change; and the command line where the login shell's `PATH` is asked, apart from
    /// both.
    #[test]
    fn what_is_about_the_machine_runs_where_the_swift_service_ran_it() {
        for job in [
            Job::ReadSchedule {
                after_change: false,
            },
            Job::Check,
            Job::ReadLog { limit: 500 },
        ] {
            assert_eq!(job.lane(), Lane::Reads, "{job:?}");
        }
        for job in [Job::RepairSchedule, Job::SetSchedule { on: true }] {
            assert_eq!(job.lane(), Lane::Changes, "{job:?}");
        }
        assert_eq!(Job::FindCommandLine.lane(), Lane::Discovery);
    }

    fn pitboard() -> String {
        format!("pitboard{}", std::env::consts::EXE_SUFFIX)
    }

    #[test]
    fn the_command_line_is_looked_for_where_a_terminal_would_find_it() {
        use crate::FoundCommandLine;
        let mut world = World::new("command-line");
        let helper = world.app_with_a_command_line();
        let (bin, cargo) = (world.dir("bin"), world.dir("cargo/bin"));
        std::fs::create_dir_all(&bin).expect("a bin");
        let login =
            std::env::join_paths([world.dir("nowhere/bin"), cargo.clone()]).expect("a search path");
        world.looks_for_pitboard_in(vec![bin.clone()], Some(login.to_string_lossy().into()));
        let worker = worker(world.core(), StandInApps::new(&[], true));
        let found = |worker: &Worker| match worker.work(Job::FindCommandLine) {
            Answer::CommandLineFound { found, own } => {
                assert!(own.lasting(), "{own:?}");
                found
            }
            other => panic!("not the command line: {other:?}"),
        };
        assert_eq!(found(&worker), FoundCommandLine::Nowhere);

        files::link(&helper, &bin.join(pitboard())).expect("a link");
        assert_eq!(
            found(&worker),
            FoundCommandLine::Bundled {
                path: bin.join(pitboard()).to_string_lossy().into_owned()
            }
        );

        crate::model::testing::world::a_program_at(&cargo.join(pitboard()));
        assert_eq!(
            found(&worker),
            FoundCommandLine::Another {
                path: cargo.join(pitboard()).to_string_lossy().into_owned()
            },
            "the login shell's PATH first"
        );
    }

    // Nothing of this machine is looked in: each tool is named outright, and no login shell or
    // registry read.
    #[test]
    fn the_settings_look_for_the_command_line_where_the_login_shell_says() {
        use crate::{FoundCommandLine, Made, OwnCommandLine};
        use pitboard_core::context::{Context, Environment};
        use pitboard_core::host::{OS, Os};
        use std::path::Path;
        let world = World::new("installs");
        let (app, helper) = match OS {
            Os::MacOs | Os::Linux => {
                let app = world.dir("Pitboard.app");
                let helper = app.join("Contents/Helpers/pitboard");
                (app, helper)
            }
            Os::Windows => {
                let install = world.dir("Pitboard");
                (
                    install.join("Pitboard.exe"),
                    install.join("bin").join(pitboard()),
                )
            }
        };
        let (bin, home) = (world.dir("bin"), world.dir("home"));
        let cargo = home.join(".cargo").join("bin").join(pitboard());
        crate::model::testing::world::a_program_at(&helper);
        crate::model::testing::world::a_program_at(&cargo);
        std::fs::create_dir_all(&bin).expect("a bin");
        let linked = bin.join(pitboard());
        files::link(&helper, &linked).expect("a link");
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let bundled = |path: &Path| FoundCommandLine::Bundled { path: text(path) };
        let another = |path: &Path| FoundCommandLine::Another { path: text(path) };
        let found = |core: Arc<AppCore>| match worker(core, StandInApps::new(&[], true))
            .work(Job::FindCommandLine)
        {
            Answer::CommandLineFound { found, own } => (found, own),
            other => panic!("not the command line: {other:?}"),
        };

        let at_home: Environment = [("HOME", text(&home)), ("USERPROFILE", text(&home))]
            .into_iter()
            .collect();
        let told = |search_path: Option<String>, helper: Option<&Path>| {
            let (home, helper) = (home.clone(), helper.map(Path::to_path_buf));
            let places = pitboard_core::app::command_line_places(&at_home, None);
            Arc::new(AppCore::asking(
                Front::MacMenuBar,
                move || {
                    let made = Made {
                        core: pitboard_core::service::Pitboard::new(
                            Context::new(home.clone())
                                .with_pitboard_home(home.join(".pitboard"))
                                .with_search_path(String::new())
                                .with_caller("app".into()),
                        ),
                        search_path: search_path.clone(),
                        helper: helper.clone(),
                        command_line_places: places.clone(),
                    };
                    (made, false)
                },
                crate::ASK_AGAIN_AFTER,
            ))
        };
        let login =
            std::env::join_paths([world.dir("nowhere/bin"), bin.clone()]).expect("a search path");
        let login = Some(login.to_string_lossy().into_owned());
        assert_eq!(
            found(told(login.clone(), Some(&helper))).0,
            bundled(&linked),
            "ahead of the one cargo installed"
        );
        assert_eq!(
            found(told(login, None)).0,
            another(&linked),
            "not run from an app"
        );
        assert_eq!(
            found(told(None, Some(&helper))).0,
            another(&cargo),
            "the login shell could not be asked"
        );

        let environment: HashMap<String, String> = [
            ("HOME", text(&home)),
            ("USERPROFILE", text(&home)),
            ("SHELL", "/nowhere/at/all/sh".into()),
            ("PITBOARD_HOME", text(&home.join(".pitboard"))),
            ("CLAUDE_CONFIG_DIR", text(&home.join(".claude"))),
            ("CODEX_HOME", text(&home.join(".codex"))),
            ("PITBOARD_CLAUDE", "/nowhere/claude".into()),
            ("PITBOARD_CODEX", "/nowhere/codex".into()),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect();
        let started_at =
            |at: &Path| AppCore::for_app(environment.clone(), Some(text(at)), Front::MacMenuBar);
        let (from_the_app, own) = found(started_at(&app));
        assert_eq!(
            from_the_app,
            another(&cargo),
            "the login shell could not be run"
        );
        // No app runs on Linux, so nothing there has a command line inside it.
        let inside = match OS {
            Os::MacOs | Os::Windows => true,
            Os::Linux => false,
        };
        assert_eq!(own.lasting(), inside, "{own:?}");
        let (from_a_build, own) = found(started_at(&world.dir(".build/debug")));
        assert_eq!(from_a_build, another(&cargo));
        assert_eq!(
            own,
            OwnCommandLine::default(),
            "a build directory has no command line inside it"
        );

        std::fs::remove_file(&cargo).expect("cargo's copy taken away");
        files::link(&helper, &cargo).expect("a link where cargo installs");
        assert_eq!(
            found(started_at(&app)).0,
            if inside {
                bundled(&cargo)
            } else {
                another(&cargo)
            },
            "the app's own, linked to where cargo installs"
        );
    }

    /// Whether this copy has a command line a schedule or a link would keep reaching is read
    /// from the file inside it each time: none at all, one nobody may run, and one that runs.
    /// A copy with none, or one that cannot run, is refused before the scheduler is asked.
    #[test]
    fn the_command_line_inside_is_read_from_the_file_each_time() {
        let read = |worker: &Worker| match worker.work(Job::ReadSchedule {
            after_change: false,
        }) {
            Answer::ScheduleRead { own, .. } => own,
            other => panic!("not the schedule: {other:?}"),
        };
        let none = World::new("no-command-line");
        let without = worker(none.core(), StandInApps::new(&[], true));
        assert_eq!(read(&without), crate::OwnCommandLine::default());
        assert!(matches!(
            without.work(Job::SetSchedule { on: true }),
            Answer::ScheduleSet {
                outcome: Scheduled::CannotSchedule,
                ..
            }
        ));

        let mut world = World::new("unrunnable");
        let helper = world.app_with_a_command_line();
        let worker = worker(world.core(), StandInApps::new(&[], true));
        files::deny_running(&helper).expect("a mode nobody runs");
        let own = read(&worker);
        assert!(own.inside && !own.temporary && !own.runs, "{own:?}");
        assert!(matches!(
            worker.work(Job::SetSchedule { on: true }),
            Answer::ScheduleSet {
                outcome: Scheduled::CannotSchedule,
                ..
            }
        ));
        files::make_runnable(&helper).expect("a mode that runs");
        assert!(read(&worker).lasting());

        let mut temporary = World::new("translocated");
        temporary.app_with_a_command_line_in(match pitboard_core::host::OS {
            pitboard_core::host::Os::MacOs | pitboard_core::host::Os::Linux => {
                "AppTranslocation/0A1B2C/d"
            }
            // Where Explorer copies a program it opens from inside a zip.
            pitboard_core::host::Os::Windows => "Temp1_pitboard-v0.15.0-x86_64-pc-windows-msvc.zip",
        });
        let gone_on_quit = self::worker(temporary.core(), StandInApps::new(&[], true));
        let own = read(&gone_on_quit);
        assert!(own.inside && own.temporary && own.runs, "{own:?}");
        assert!(matches!(
            gone_on_quit.work(Job::SetSchedule { on: true }),
            Answer::ScheduleSet {
                outcome: Scheduled::CannotSchedule,
                ..
            }
        ));
    }

    /// An app is opened again through the app's own code, where `running` said it was, and
    /// one that cannot be opened is not the switch's failure.
    #[test]
    fn opening_again_goes_through_the_apps_own_code() {
        let apps = StandInApps::new(&[], true);
        let world = World::new("open");
        let worker = worker(world.core(), Arc::clone(&apps));
        let open = || Job::Open {
            location: StandInApps::copy_of(CHATGPT),
            tool: ProviderId::Codex,
            front: false,
        };
        let answer = worker.work(open());
        assert!(matches!(answer, Answer::Opened { opened: true, .. }));
        assert_eq!(apps.asked(), [format!("open {CHATGPT}")]);

        apps.fail_open(true);
        let answer = worker.work(open());
        assert!(matches!(answer, Answer::Opened { opened: false, .. }));
    }

    #[test]
    fn a_quit_waits_for_what_the_core_still_finds_of_the_app() {
        let apps = StandInApps::new(&[CHATGPT], true);
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let outcome = quit(
            apps.as_ref(),
            &mac_app(CHATGPT),
            Duration::from_millis(500),
            Duration::from_millis(5),
            || asked.fetch_add(1, Ordering::SeqCst) < 3,
            awake,
        );
        assert_eq!(
            outcome,
            QuitOutcome::Quit {
                copy: StandInApps::copy_of(CHATGPT)
            }
        );
        assert_eq!(asked.load(Ordering::SeqCst), 4, "asked until nothing held");
    }

    #[test]
    fn a_quit_whose_app_leaves_something_running_is_lingering() {
        let apps = StandInApps::new(&[CHATGPT], true);
        let (arrivals, release) = apps.hold_running();
        let within = Duration::from_millis(200);
        let asked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let quitting = {
            let (apps, asked) = (Arc::clone(&apps), Arc::clone(&asked));
            std::thread::spawn(move || {
                quit(
                    apps.as_ref(),
                    &mac_app(CHATGPT),
                    within,
                    Duration::from_millis(5),
                    || {
                        asked.fetch_add(1, Ordering::SeqCst);
                        true
                    },
                    awake,
                )
            })
        };
        arrivals.recv().expect("asked where it is");
        release.send(()).expect("let go");
        arrivals.recv().expect("asked whether it has gone");
        // Seen gone only once the whole time is spent.
        std::thread::sleep(within);
        drop(release);
        assert_eq!(
            quitting.join().expect("an outcome"),
            QuitOutcome::Lingering {
                copy: StandInApps::copy_of(CHATGPT)
            }
        );
        assert_eq!(
            asked.load(Ordering::SeqCst),
            1,
            "within the same time, no more"
        );
        assert!(!apps.is_running(CHATGPT));
    }

    fn open_claude(front: bool) -> Job {
        Job::Open {
            location: StandInApps::copy_of(CLAUDE),
            tool: ProviderId::Desktop,
            front,
        }
    }

    fn opened(answer: Answer) -> bool {
        match answer {
            Answer::Opened { opened, .. } => opened,
            other => panic!("not an opening: {other:?}"),
        }
    }

    #[test]
    fn an_app_is_opened_again_only_where_its_folder_is_whole() {
        // windows: Claude Desktop is macOS only
        if !ProviderId::Desktop.supported_on(pitboard_core::host::OS) {
            return;
        }
        let world = World::new("whole");
        world.desktop_pair();
        let apps = StandInApps::new(&[], true);
        let worker = worker(world.core(), Arc::clone(&apps));
        assert!(opened(worker.work(open_claude(false))));
        apps.set_running(&[]);
        world.desktop_move_waiting();
        assert!(!opened(worker.work(open_claude(false))), "a move waits");
        assert!(!opened(worker.work(open_claude(true))));
        assert_eq!(apps.asked(), [format!("open {CLAUDE}")]);
    }

    #[test]
    fn a_sign_in_with_nothing_parked_opens_claude_in_front() {
        // windows: Claude Desktop is macOS only
        if !ProviderId::Desktop.supported_on(pitboard_core::host::OS) {
            return;
        }
        let world = World::new("logged-out");
        world.desktop_pair();
        let claude = world.claude();
        claude.opens();
        claude.logs_out();
        claude.quits();
        world
            .elsewhere()
            .forget("desktop/work")
            .expect("work signed out in Claude, forgotten");
        let core = world.core();
        assert!(
            !core.whole(ProviderId::Desktop),
            "nobody in use, home parked"
        );
        assert!(!core.moving(ProviderId::Desktop));
        let apps = StandInApps::new(&[], true);
        let worker = worker(core, Arc::clone(&apps));
        assert!(
            !opened(worker.work(open_claude(false))),
            "a folder left with nobody in use stays closed"
        );
        assert!(opened(worker.work(open_claude(true))));
        assert_eq!(apps.asked(), [format!("open-front {CLAUDE}")]);
    }

    #[test]
    fn a_sign_in_while_a_move_waits_opens_nothing() {
        // windows: Claude Desktop is macOS only
        if !ProviderId::Desktop.supported_on(pitboard_core::host::OS) {
            return;
        }
        let world = World::new("move-waits");
        world.desktop_pair();
        world.desktop_move_waiting();
        let apps = StandInApps::new(&[], true);
        let worker = worker(world.core(), Arc::clone(&apps));
        assert!(!opened(worker.work(open_claude(true))));
        assert!(apps.asked().is_empty());
    }

    #[test]
    fn a_codex_in_a_terminal_is_never_waited_for() {
        let quit_chatgpt = |chatgpt_leaves_its_codex: bool| {
            let world = World::new("terminal-codex");
            world
                .host
                .runs_at("codex", &[CHATGPT_CODEX, "/usr/local/bin/codex"]);
            let apps = StandInApps::new(&[CHATGPT], true);
            let host = Arc::clone(&world.host);
            apps.on_quit(move |_| {
                if chatgpt_leaves_its_codex {
                    host.runs_at("codex", &[CHATGPT_CODEX, "/usr/local/bin/codex"]);
                } else {
                    host.runs_at("codex", &["/usr/local/bin/codex"]);
                }
            });
            let worker = worker(world.core(), Arc::clone(&apps));
            match worker.work(Job::Quit {
                question: QuitQuestion {
                    account: Key::new(ProviderId::Codex, "work"),
                    app: mac_app(CHATGPT),
                    name: "ChatGPT".into(),
                },
                then: After::Switch,
            }) {
                Answer::Quit { outcome, .. } => outcome,
                other => panic!("not a quit: {other:?}"),
            }
        };
        let copy = StandInApps::copy_of(CHATGPT);
        assert_eq!(
            quit_chatgpt(false),
            QuitOutcome::Quit { copy: copy.clone() }
        );
        assert_eq!(
            quit_chatgpt(true),
            QuitOutcome::Lingering { copy },
            "the codex inside ChatGPT is waited for"
        );
    }

    /// Snapshots sent while the listener is still being told one are dropped but for the
    /// newest, which names what changed since the one told, a change only a dropped one made
    /// included and one a dropped one made and the newest took back left out: an app shows the
    /// one told, never one dropped.
    #[test]
    fn a_snapshot_told_after_others_were_dropped_names_what_changed_since_the_last_told() {
        let listener = Arc::new(Told::default());
        let (release, held) = channel();
        *listener.hold.lock().expect("a test's own lock") = Some(held);
        let (entered, inside) = channel();
        *listener.entered.lock().expect("a test's own lock") = Some(entered);
        let state = State::new(Front::MacMenuBar, Cadence::APP);
        let first = crate::present::present(&state, 0, &crate::present::testing::Utc);
        let tell = notifier(
            Arc::clone(&listener) as Arc<dyn Listener>,
            first.clone(),
            Arc::default(),
        );

        let reading = Snapshot {
            revision: 1,
            reading: true,
            ..first
        };
        tell.send(reading.clone()).expect("the notifier");
        assert_eq!(inside.recv_timeout(PATIENCE), Ok(1), "told the first");
        let read = Snapshot {
            revision: 2,
            updated_menu: "Updated 14:05".into(),
            sheet: Some(Sheet::Add { tool: None }),
            ..reading.clone()
        };
        let over = Snapshot {
            revision: 3,
            reading: false,
            sheet: None,
            ..read.clone()
        };
        tell.send(read).expect("the notifier");
        tell.send(over).expect("the notifier");
        drop(release);

        let told = listener.until("the newest", |told| told.len() == 2);
        let changed = |snapshot: &Snapshot| (snapshot.revision, snapshot.changed.clone());
        let since = |since, parts| Changed { since, parts };
        assert_eq!(changed(&told[0]), (1, since(0, vec![Part::Reading])));
        assert_eq!(
            changed(&told[1]),
            (3, since(1, vec![Part::Reading, Part::UpdatedMenu]))
        );
    }

    // Antigravity's switch waits for every holder: its app is asked to quit only where nothing
    // else holds the sign-in, and otherwise the core's refusal lists what to close.
    #[test]
    fn antigravity_is_quit_for_a_switch_only_where_it_alone_holds_the_sign_in() {
        let bundle = "com.google.antigravity";
        let ide_bundle = "com.google.antigravity-ide";
        let apps = StandInApps::new(&[bundle, ide_bundle], true);
        let account = Key::new(ProviderId::Agy, "work");
        let app = Holding {
            kind: "antigravity_app".into(),
            phrase: "the Antigravity app".into(),
            pids: vec![7],
            remedy: Remedy::ReopenApp {
                app: AppId::MacBundle { id: bundle.into() },
                name: "Antigravity".into(),
            },
        };
        let ide = Holding {
            kind: "antigravity_ide".into(),
            phrase: "the Antigravity IDE".into(),
            pids: vec![9],
            remedy: Remedy::ReopenApp {
                app: AppId::MacBundle {
                    id: ide_bundle.into(),
                },
                name: "Antigravity IDE".into(),
            },
        };
        let session = Holding {
            kind: "antigravity_program".into(),
            phrase: "1 other Antigravity program, such as `agy`".into(),
            pids: vec![8],
            remedy: Remedy::Restart,
        };
        let alone = holder(std::slice::from_ref(&app), Some(apps.as_ref()), &account);
        assert_eq!(
            alone.map(|question| question.name),
            Some("Antigravity".into())
        );
        let ide_alone = holder(std::slice::from_ref(&ide), Some(apps.as_ref()), &account);
        assert_eq!(
            ide_alone.map(|question| question.name),
            Some("Antigravity IDE".into())
        );
        let both_apps = holder(&[app.clone(), ide], Some(apps.as_ref()), &account);
        assert_eq!(
            both_apps, None,
            "quitting one app while the other still holds the login would refuse the switch"
        );
        let with_more = holder(&[app, session], Some(apps.as_ref()), &account);
        assert_eq!(
            with_more, None,
            "the switch goes to the core, which refuses"
        );
    }
}
