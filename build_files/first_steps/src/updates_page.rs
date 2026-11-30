// Celenn OS Updates: the system version in one window, without jargon.
//
//   - the current version, a "Check now" button (uupd-manual.service, the
//     same update as the daily timer: system, flatpaks, Homebrew), a
//     progress bar while a new version downloads (update_progress.rs, also
//     for the automatic updates), and the version waiting for the next
//     restart, if any;
//   - the previous version, with a button that goes back to it (bootc
//     rollback), then offers to restart;
//   - one switch, "Get new features early": off follows the stable channel
//     (one tested image a week, the default), on follows testing (every
//     day). dev stays a ujust command for testers. Once moved, the switch
//     stays where it was put while the other image downloads, with the
//     progress under it, then says that the change takes effect at the next
//     restart, with a Restart button;
//   - last, in its own quieter row, "An older version": the stable image of
//     a past week (stable-YYYYMMDD tags), which pauses updates until
//     "Resume updates". The previous version above stays the one to go
//     back to.
//
// Changing the version needs root: the app runs
// /usr/libexec/celenn-updates-helper through pkexec, which asks for an
// administrator password (polkit action io.github.celenn_os.updates.manage)
// and only accepts those changes. After going back, that helper records
// the version left behind (/var/lib/celenn/update-hold), so that the
// automatic updates do not install it again (/usr/libexec/celenn-bootc);
// they start again with the next version.
// No notifications: the system updates by itself, this is for when people
// want to look or act.
//
// This is the first page of Celenn OS Tools (tools.rs), which the Updates
// launcher opens directly (`celenn-tools --updates`, and
// /usr/libexec/celenn-updates, a link to it). From the command line:
//   celenn-tools --status   what the page would show, as text (tests)
//   celenn-tools --older    the older stable versions it would list
//
// The look is the tours' (main.rs): same banner, title, rows and buttons.

use crate::common::{ToastAsk, fill, row_title, state_icon, two_lines};
use crate::failure::{self, Card, CardAction, CardMessage, Failed, Outcome};
use crate::i18n::tr;
use crate::update_progress::{self, Progress};
use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{self, settings, text};
use cosmic::{Apply, Element, cosmic_theme, theme};
use std::time::{Duration, Instant};

const HELPER: &str = "/usr/libexec/celenn-updates-helper";
/// The version left behind by the last rollback: "<digest> <version>"
const HOLD: &str = "/var/lib/celenn/update-hold";
const RELEASES: &str = "https://github.com/celenn-os/celenn/releases";
const VENDOR: &str = "ghcr.io/celenn-os/";

/// Every text, for the translation check
pub const TEXTS: &[&str] = &[
    "Updates",
    "Current version: {}",
    "Weekly updates, tested before they come out",
    "Daily updates, sooner but less tested",
    "dev channel: every change, for testers",
    "This system stays on this version: it does not update by itself.",
    "Check now",
    "Checking…",
    "You are up to date.",
    "Ready for the next restart: {}",
    "Downloaded and checked. It takes effect at the next restart.",
    "Restart",
    "Previous version: {}",
    "Something wrong since the last update? Go back to this version. Your files and settings stay as they are.",
    "Go back to it",
    "Back to {} at the next restart",
    "Your files and settings stay as they are. The version you leave will not be installed again: updates start again with the next one.",
    "Version {} is set aside",
    "You went back from it, so it will not be installed again. Updates start again with the next version.",
    "Get new features early",
    "Off (recommended): one tested update a week.\nOn: an update every day, sooner but less tested.",
    "You follow the dev channel, chosen in a terminal. Turn this off to go back to one tested update a week.",
    "Downloading the new version… This can take a few minutes.",
    "Read the system version",
    "Apps from COSMIC Store update by themselves too.",
    "What's new",
    "An older version",
    "Choose the stable version of a past week. The system then stays on it, without updates, until you resume them.",
    "Choose…",
    "Hide",
    "Stable version of {}",
    "Use this one",
    "No older version found.",
    "{y}-{m}-{d}",
    "Updates are paused",
    "This system stays on this version. Resume them to get one tested update a week again.",
    "Resume updates",
    "No previous version",
    "This computer has only ever run this version.",
    "Takes effect at the next restart",
    "Version {} is downloaded and checked. You can restart now or later.",
];

/// --older and --status: Some(exit code) when one of them is given
pub fn command_line(args: &[String]) -> Option<i32> {
    let older = args.iter().any(|arg| arg == "--older");
    if !older && !args.iter().any(|arg| arg == "--status") {
        return None;
    }
    let status = match read_status() {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            return Some(1);
        }
    };
    if older {
        for tag in stable_tags(status.booted.image()).unwrap_or_default() {
            println!("{tag}");
        }
    } else {
        println!("{}", status.summary());
    }
    Some(0)
}

/// One deployment (a version of the system on the disk), as rpm-ostree
/// lists them
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deployment {
    version: String,
    /// "ostree-image-signed:docker://ghcr.io/celenn-os/celenn:stable"
    reference: String,
    booted: bool,
    staged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Channel {
    Stable,
    Testing,
    Dev,
    /// A date or version tag: no automatic updates
    Pinned,
}

impl Deployment {
    /// The image name with its tag
    fn image(&self) -> &str {
        let image = self
            .reference
            .rsplit_once("docker://")
            .map_or(self.reference.as_str(), |(_, image)| image);
        image
            .strip_prefix("ostree-unverified-registry:")
            .unwrap_or(image)
    }

    /// The image tag ("stable", "stable-20261119"...)
    fn tag(&self) -> Option<&str> {
        self.image().rsplit_once(':').map(|(_, tag)| tag)
    }

    fn channel(&self) -> Option<Channel> {
        let image = self.image();
        if !image.starts_with(VENDOR) || image.contains('@') {
            return None;
        }
        let (_, tag) = image.rsplit_once(':')?;
        Some(match tag {
            "stable" => Channel::Stable,
            "testing" | "latest" => Channel::Testing,
            "dev" => Channel::Dev,
            _ => Channel::Pinned,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    booted: Deployment,
    /// Downloaded update, which starts at the next restart
    staged: Option<Deployment>,
    /// The other version on the disk, one rollback away
    previous: Option<Deployment>,
    /// True when the previous version starts at the next restart (after a
    /// rollback)
    rollback_queued: bool,
    /// Version left behind by the last rollback
    held: Option<String>,
}

impl Status {
    /// The channel the next restart follows (switching channel stages the
    /// image of the new one)
    fn channel(&self) -> Option<Channel> {
        self.staged.as_ref().unwrap_or(&self.booted).channel()
    }

    fn summary(&self) -> String {
        let version = |d: Option<&Deployment>| d.map_or("none".to_owned(), |d| d.version.clone());
        format!(
            "current: {}\nchannel: {}\nstaged: {}\nprevious: {}\nrollback-queued: {}\nheld: {}",
            self.booted.version,
            match self.channel() {
                Some(Channel::Stable) => "stable",
                Some(Channel::Testing) => "testing",
                Some(Channel::Dev) => "dev",
                Some(Channel::Pinned) => "pinned",
                None => "unknown",
            },
            version(self.staged.as_ref()),
            version(self.previous.as_ref()),
            if self.rollback_queued { "yes" } else { "no" },
            self.held.as_deref().unwrap_or("none"),
        )
    }
}

/// What the toolbox's Update tile tells about the system (overview.rs)
#[derive(Clone, Debug)]
pub struct Summary {
    pub version: String,
    /// The downloaded update, which starts at the next restart
    pub staged: Option<String>,
    /// On a version of its own, without updates
    pub paused: bool,
}

/// The status read again when a tool that shows it is opened, once it is
/// older than this: rpm-ostree takes a moment, and a change made from Tools
/// reads it again at once
const STALE: Duration = Duration::from_secs(60);

/// The deployments from `rpm-ostree status --json` (readable without root),
/// or from the file named by CELENN_UPDATES_STATUS_JSON (previews)
fn read_status() -> Result<Status, String> {
    let json = match std::env::var_os("CELENN_UPDATES_STATUS_JSON") {
        Some(path) => std::fs::read_to_string(path).map_err(|error| error.to_string())?,
        None => {
            let output = std::process::Command::new("rpm-ostree")
                .args(["status", "--json"])
                .output()
                .map_err(|error| format!("rpm-ostree: {error}"))?;
            if !output.status.success() {
                return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
            }
            String::from_utf8_lossy(&output.stdout).into_owned()
        }
    };
    parse_status(&json, std::fs::read_to_string(HOLD).ok().as_deref())
}

/// The status from rpm-ostree's JSON and from the note the last rollback
/// left ("<digest of the version left behind> <its version>")
fn parse_status(json: &str, hold: Option<&str>) -> Result<Status, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|error| error.to_string())?;
    let deployments: Vec<Deployment> = value["deployments"]
        .as_array()
        .ok_or("rpm-ostree lists no deployments")?
        .iter()
        .map(|d| Deployment {
            version: d["version"].as_str().unwrap_or("?").to_owned(),
            reference: d["container-image-reference"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            booted: d["booted"].as_bool().unwrap_or(false),
            staged: d["staged"].as_bool().unwrap_or(false),
        })
        .collect();
    let booted = deployments
        .iter()
        .find(|d| d.booted)
        .cloned()
        .ok_or("no booted deployment")?;
    // The first deployment is the one the next restart starts
    let rollback_queued = deployments.first().is_some_and(|d| !d.booted && !d.staged);
    let held = hold.and_then(|hold| hold.split_whitespace().nth(1).map(str::to_owned));
    Ok(Status {
        staged: deployments.iter().find(|d| d.staged).cloned(),
        previous: deployments.iter().find(|d| !d.booted && !d.staged).cloned(),
        booted,
        rollback_queued,
        held,
    })
}

/// What runs in the background, shown instead of the buttons it concerns
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Busy {
    Checking,
    /// To the testing channel (true) or the stable one: the position the
    /// switch shows until the change is made
    Switching(bool),
    RollingBack,
    /// Switching to an older stable version
    Pinning,
}

/// A change asked from the page, which "Try again" runs again when it fails
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Check,
    /// Follow the testing channel (true) or the stable one
    Early(bool),
    Rollback,
    Pin(String),
}

impl Job {
    fn busy(&self) -> Busy {
        match self {
            Job::Check => Busy::Checking,
            Job::Early(early) => Busy::Switching(*early),
            Job::Rollback => Busy::RollingBack,
            Job::Pin(_) => Busy::Pinning,
        }
    }

    /// The button that started it, for the error card
    fn title(&self) -> &'static str {
        match self {
            Job::Check => tr("Check now"),
            Job::Early(_) => tr("Get new features early"),
            Job::Rollback => tr("Go back to it"),
            Job::Pin(_) => tr("Use this one"),
        }
    }

    fn message(&self) -> Message {
        match self {
            Job::Check => Message::CheckNow,
            Job::Early(early) => Message::Early(*early),
            Job::Rollback => Message::Rollback,
            Job::Pin(tag) => Message::Pin(tag.clone()),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    Status(Result<Status, String>),
    CheckNow,
    Rollback,
    Early(bool),
    /// Show or hide the list of older stable versions
    ShowOlder,
    /// The list, or why the registry did not give it
    Older(Result<Vec<String>, String>),
    /// Stay on an older stable version (its tag)
    Pin(String),
    /// End of a background command: what it was, and whether it worked
    /// (None: the password prompt was cancelled)
    Done(Job, Outcome),
    /// The card shown in place of a version that cannot be read
    StatusCard(CardMessage),
    Restart,
    OpenReleases,
    /// A program a button starts did not start
    Failed(Box<Failed<Message>>),
    /// A toast for the window to show (tools.rs)
    Toast(ToastAsk<Message>),
    /// The download progress changed (None: no download, or it ended)
    Progress(Option<Progress>),
    /// After Check now: the status read again, and the update that was
    /// waiting for a restart before it
    Checked(Result<Status, String>, Option<Deployment>),
    /// After a change that worked: the status read again, which ends it (the
    /// page shows the change until the status says it)
    Changed(Result<Status, String>),
}

pub struct Page {
    status: Option<Result<Status, String>>,
    /// When the status was last asked for
    read_at: Instant,
    busy: Option<Busy>,
    /// Tags of the older stable versions, once listed (None: list closed)
    older: Option<Vec<String>>,
    /// Download of a new version under way, by this page or by the
    /// automatic updates
    progress: Option<Progress>,
    /// What did not work, until the window takes it for its dialog
    /// (tools.rs)
    failed: Option<Failed<Message>>,
    /// The version cannot be read: the card that says so, in place of the
    /// rows (its "Try again" reads it again)
    status_card: Option<Card<()>>,
}

/// The parts of the page, each in its own tool (tools.rs): the version and
/// the update waiting for a restart; going back to the previous version;
/// the channel and the older versions, for experienced users
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Main,
    Rollback,
    Advanced,
}

fn refresh() -> Task<Message> {
    read_then(Message::Status)
}

/// Reads the status in the background, then sends it with `message`
fn read_then(
    message: impl Fn(Result<Status, String>) -> Message + Send + 'static,
) -> Task<Message> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(read_status)
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
        },
        move |status| cosmic::Action::App(message(status)),
    )
}

/// Runs a change in the background
fn background(job: Job) -> Task<Message> {
    let helper = |args: &[&str]| {
        let mut all = vec![HELPER.to_owned()];
        all.extend(args.iter().map(|arg| (*arg).to_owned()));
        failure::run("pkexec", all, None)
    };
    let task = job.clone();
    Task::perform(
        async move {
            match &task {
                Job::Check => check().await,
                Job::Early(early) => {
                    helper(&["channel", if *early { "testing" } else { "stable" }]).await
                }
                Job::Rollback => helper(&["rollback"]).await,
                Job::Pin(tag) => helper(&["pin", tag]).await,
            }
        },
        move |result| cosmic::Action::App(Message::Done(job.clone(), result)),
    )
}

/// The same update as the daily timer. Allowed without a password by
/// uupd's own polkit rule. systemctl only says that the service failed: the
/// details are the end of its log (readable by administrators).
async fn check() -> Outcome {
    let outcome = failure::run(
        "systemctl",
        vec!["start".to_owned(), "uupd-manual.service".to_owned()],
        None,
    )
    .await;
    let Some(Err(error)) = outcome else {
        return outcome;
    };
    let log = tokio::process::Command::new("journalctl")
        .args([
            "--unit=uupd-manual.service",
            "--lines=40",
            "--no-pager",
            "--output=cat",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .await
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    Some(Err(failure::failure(&format!("{log}\n{}", error.details))))
}

impl Page {
    fn toast(&mut self, message: &'static str) -> Task<Message> {
        crate::common::toast(tr(message).to_owned(), None, Message::Toast)
    }
}

impl Page {
    fn start(&mut self, job: Job) -> Task<Message> {
        self.busy = Some(job.busy());
        background(job)
    }

    /// The status just read. One that cannot be read shows as a card, kept
    /// while the error stays the same (the person may have opened its
    /// technical details).
    fn set_status(&mut self, status: Result<Status, String>) {
        let same = matches!((&self.status, &status), (Some(Err(old)), Err(new)) if old == new);
        if !same {
            self.status_card = status
                .as_ref()
                .err()
                .map(|error| Card::new(tr("Read the system version"), failure::local(error), ()));
        }
        self.status = Some(status);
    }

    /// What did not work, for the window's dialog (tools.rs)
    pub fn take_failed(&mut self) -> Option<Failed<Message>> {
        self.failed.take()
    }

    pub fn new() -> (Self, Task<Message>) {
        let page = Page {
            status: None,
            read_at: Instant::now(),
            busy: None,
            older: None,
            progress: update_progress::read(),
            failed: None,
            status_card: None,
        };
        (page, refresh())
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Status(status) => self.set_status(status),
            Message::CheckNow => return self.start(Job::Check),
            Message::Rollback => return self.start(Job::Rollback),
            Message::Early(early) => return self.start(Job::Early(early)),
            Message::ShowOlder => {
                if self.older.take().is_none() {
                    let image = self
                        .status
                        .as_ref()
                        .and_then(|status| status.as_ref().ok())
                        .map(|status| status.booted.image().to_owned())
                        .unwrap_or_default();
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || stable_tags(&image))
                                .await
                                .unwrap_or_else(|error| Err(error.to_string()))
                        },
                        |tags| cosmic::Action::App(Message::Older(tags)),
                    );
                }
            }
            // The registry did not answer: the card, with why
            Message::Older(Err(error)) => {
                self.failed = Some(Failed::new(
                    tr("An older version"),
                    failure::failure(&error),
                    Message::ShowOlder,
                ));
            }
            Message::Older(Ok(tags)) => {
                if tags.is_empty() {
                    return self.toast("No older version found.");
                }
                self.older = Some(tags);
            }
            Message::Pin(tag) => {
                self.older = None;
                return self.start(Job::Pin(tag));
            }
            Message::Done(job, result) => {
                let staged_before = self
                    .status
                    .as_ref()
                    .and_then(|status| status.as_ref().ok())
                    .and_then(|status| status.staged.clone());
                match (&job, result) {
                    // Cancelled at the password prompt
                    (_, None) => self.busy = None,
                    (_, Some(Err(failure))) => {
                        self.busy = None;
                        self.failed = Some(Failed::new(job.title(), failure, job.message()));
                    }
                    // Nothing new staged by the check: said once the status
                    // is read again (Checked)
                    (Job::Check, Some(Ok(()))) => {
                        self.busy = None;
                        self.read_at = Instant::now();
                        return read_then(move |status| {
                            Message::Checked(status, staged_before.clone())
                        });
                    }
                    // Busy until the status shows the change, so that the
                    // switch does not go back for a moment
                    (_, Some(Ok(()))) => {
                        self.read_at = Instant::now();
                        return read_then(Message::Changed);
                    }
                }
                return self.refresh();
            }
            Message::Changed(status) => {
                self.busy = None;
                self.set_status(status);
            }
            Message::Checked(status, staged_before) => {
                let same = matches!(&status, Ok(status) if status.staged == staged_before);
                self.set_status(status);
                // (a new version shows as its own row)
                if same {
                    return self.toast("You are up to date.");
                }
            }
            Message::StatusCard(message) => {
                if let Some(card) = &mut self.status_card
                    && let CardAction::Retry(()) = card.update(message)
                {
                    return self.refresh();
                }
            }
            Message::Restart => {
                return failure::launch(
                    "systemctl",
                    &["reboot"],
                    tr("Restart"),
                    Message::Restart,
                    Message::Failed,
                );
            }
            Message::OpenReleases => {
                return failure::launch(
                    "xdg-open",
                    &[RELEASES],
                    tr("What's new"),
                    Message::OpenReleases,
                    Message::Failed,
                );
            }
            Message::Failed(failed) => self.failed = Some(*failed),
            // The window shows it (tools.rs)
            Message::Toast(_) => {}
            Message::Progress(progress) => {
                let was_downloading = self.progress.is_some();
                self.progress = progress;
                // A download just ended: show the version it staged
                if was_downloading && self.progress.is_none() {
                    return self.refresh();
                }
            }
        }
        Task::none()
    }

    /// Reads the status again, in the background
    fn refresh(&mut self) -> Task<Message> {
        self.read_at = Instant::now();
        refresh()
    }

    /// A tool that shows the status was opened (tools.rs): it is read again
    /// when it is old, as the automatic updates may have changed it; the
    /// page hears back only if it did
    pub fn opened(&mut self) -> Task<Message> {
        // (None: still read since the window opened)
        let Some(known) = self.status.clone() else {
            return Task::none();
        };
        if self.read_at.elapsed() < STALE {
            return Task::none();
        }
        self.read_at = Instant::now();
        crate::common::read_if_changed(known, read_status, Message::Status)
    }

    /// Watches the download progress (update_progress.rs), in the
    /// background: the window hears of it only when it changes, every step
    /// while a part that shows the bar is open (`shown`: Update, or the
    /// advanced tools while the switch or an older version downloads), else
    /// only when a download starts or ends
    pub fn subscription(&self, shown: Option<Part>) -> Subscription<Message> {
        let detailed = match shown {
            Some(Part::Main) => true,
            Some(Part::Advanced) => self.downloading(),
            Some(Part::Rollback) | None => false,
        };
        Subscription::run_with(detailed, update_progress::watch).map(Message::Progress)
    }

    /// A change of channel or version under way, started from this page
    fn downloading(&self) -> bool {
        matches!(self.busy, Some(Busy::Switching(_) | Busy::Pinning))
    }

    /// What the toolbox's Update tile says (None: not read yet)
    pub fn system(&self) -> Option<Result<Summary, String>> {
        Some(match self.status.as_ref()? {
            Ok(status) => Ok(Summary {
                paused: status.channel() == Some(Channel::Pinned),
                staged: status.staged.as_ref().map(|d| d.version.clone()),
                version: status.booted.version.clone(),
            }),
            Err(error) => Err(error.clone()),
        })
    }

    /// One part of the page (tools.rs gives it its title and frame)
    pub fn view(&self, part: Part) -> Element<'_, Message> {
        let cosmic_theme::Spacing {
            space_xxs, space_s, ..
        } = theme::spacing();

        let mut content = widget::column::with_capacity(8)
            .spacing(space_s)
            .align_x(Alignment::Center);
        match &self.status {
            None => {}
            // Nothing else to show: the card is the content
            Some(Err(_)) => {
                if let Some(card) = &self.status_card {
                    content = content.push(card.view(Message::StatusCard));
                }
            }
            Some(Ok(status)) => match part {
                Part::Main => {
                    content = content.push(self.versions(status, space_xxs, space_s));
                    if let Some(section) = self.paused_section(status, false, space_xxs, space_s) {
                        content = content.push(section);
                    }
                }
                Part::Rollback => content = content.push(self.rollback(status, space_s)),
                Part::Advanced => {
                    if let Some(section) = self.channel_section(status, space_xxs, space_s) {
                        content = content.push(section);
                    }
                    if let Some(section) = self.older_section(status, space_s) {
                        content = content.push(section);
                    }
                }
            },
        }
        if part == Part::Main {
            content = content.push(
                widget::row::with_capacity(2)
                    .spacing(space_xxs)
                    .align_y(Alignment::Center)
                    .push(text::caption(tr(
                        "Apps from COSMIC Store update by themselves too.",
                    )))
                    .push(
                        widget::button::link(tr("What's new"))
                            .trailing_icon(true)
                            .on_press(Message::OpenReleases),
                    )
                    .apply(widget::container)
                    .center_x(Length::Fill),
            );
        }
        content.into()
    }

    /// The previous version, for the toolbox's tile (tools.rs)
    pub fn previous(&self) -> Option<&str> {
        let status = self.status.as_ref()?.as_ref().ok()?;
        status
            .previous
            .as_ref()
            .map(|previous| previous.version.as_str())
    }
}

impl Page {
    /// Current version, update waiting for a restart, previous version
    fn versions<'a>(
        &'a self,
        status: &'a Status,
        space_xxs: u16,
        space_s: u16,
    ) -> Element<'a, Message> {
        let idle = self.busy.is_none();
        let mut section = settings::section();

        let channel_text = match status.booted.channel() {
            Some(Channel::Stable) => tr("Weekly updates, tested before they come out"),
            Some(Channel::Testing) => tr("Daily updates, sooner but less tested"),
            Some(Channel::Dev) => tr("dev channel: every change, for testers"),
            Some(Channel::Pinned) | None => {
                tr("This system stays on this version: it does not update by itself.")
            }
        };
        let check: Element<'a, Message> = if self.busy == Some(Busy::Checking) {
            text::body(tr("Checking…")).into()
        } else {
            widget::button::standard(tr("Check now"))
                // Not while a new version downloads (the automatic update)
                .on_press_maybe((idle && self.progress.is_none()).then_some(Message::CheckNow))
                .into()
        };
        section = section.add(
            settings::item_row(vec![
                state_icon("emblem-ok-symbolic", true),
                two_lines(
                    row_title(fill(tr("Current version: {}"), &status.booted.version)).into(),
                    channel_text.to_owned(),
                ),
                check,
            ])
            .spacing(space_s),
        );

        if let Some(row) = self.progress_row(space_xxs, space_s) {
            section = section.add(row);
        }

        if status.rollback_queued {
            if let Some(previous) = &status.previous {
                section = section.add(
                    settings::item_row(vec![
                        state_icon("system-reboot-symbolic", false),
                        two_lines(
                            row_title(fill(tr("Back to {} at the next restart"), &previous.version))
                                .into(),
                            tr("Your files and settings stay as they are. The version you leave will not be installed again: updates start again with the next one.").to_owned(),
                        ),
                        widget::button::suggested(tr("Restart"))
                            .on_press(Message::Restart)
                            .into(),
                    ])
                    .spacing(space_s),
                );
            }
            return section.into();
        }

        if let Some(staged) = &status.staged {
            section = section.add(
                settings::item_row(vec![
                    state_icon("software-update-available-symbolic", false),
                    two_lines(
                        row_title(fill(tr("Ready for the next restart: {}"), &staged.version))
                            .into(),
                        tr("Downloaded and checked. It takes effect at the next restart.")
                            .to_owned(),
                    ),
                    widget::button::suggested(tr("Restart"))
                        .on_press(Message::Restart)
                        .into(),
                ])
                .spacing(space_s),
            );
        }

        section.into()
    }

    /// The download under way, with its progress bar (None: no download)
    fn progress_row<'a>(&'a self, space_xxs: u16, space_s: u16) -> Option<Element<'a, Message>> {
        let progress = self.progress.as_ref()?;
        Some(
            settings::item_row(vec![
                state_icon("folder-download-symbolic", false),
                widget::column::with_capacity(2)
                    .spacing(space_xxs)
                    .width(Length::Fill)
                    .push(text::body(progress.text()))
                    .push(match progress.fraction() {
                        Some(fraction) => widget::progress_bar::determinate_linear(fraction)
                            .width(Length::Fill)
                            .into(),
                        None => Element::from(
                            widget::progress_bar::indeterminate_linear().width(Length::Fill),
                        ),
                    })
                    .into(),
            ])
            .spacing(space_s)
            .into(),
        )
    }

    /// Going back: the version that starts at the next restart, the one
    /// set aside, the previous version and its button
    fn rollback<'a>(&'a self, status: &'a Status, space_s: u16) -> Element<'a, Message> {
        let idle = self.busy.is_none();
        let mut section = settings::section();
        if status.rollback_queued {
            if let Some(previous) = &status.previous {
                section = section.add(
                    settings::item_row(vec![
                        state_icon("system-reboot-symbolic", false),
                        two_lines(
                            row_title(fill(tr("Back to {} at the next restart"), &previous.version))
                                .into(),
                            tr("Your files and settings stay as they are. The version you leave will not be installed again: updates start again with the next one.").to_owned(),
                        ),
                        widget::button::suggested(tr("Restart"))
                            .on_press(Message::Restart)
                            .into(),
                    ])
                    .spacing(space_s),
                );
            }
            return section.into();
        }
        if let Some(held) = &status.held {
            section = section.add(
                settings::item_row(vec![
                    state_icon("media-playback-pause-symbolic", false),
                    two_lines(
                        row_title(fill(tr("Version {} is set aside"), held)).into(),
                        tr("You went back from it, so it will not be installed again. Updates start again with the next version.").to_owned(),
                    ),
                ])
                .spacing(space_s),
            );
        }

        if let Some(previous) = &status.previous {
            let button: Element<'a, Message> = if self.busy == Some(Busy::RollingBack) {
                widget::progress_bar::indeterminate_circular().into()
            } else {
                widget::button::standard(tr("Go back to it"))
                    .on_press_maybe(idle.then_some(Message::Rollback))
                    .into()
            };
            section = section.add(
                settings::item_row(vec![
                    state_icon("edit-undo-symbolic", false),
                    two_lines(
                        row_title(fill(tr("Previous version: {}"), &previous.version)).into(),
                        tr("Something wrong since the last update? Go back to this version. Your files and settings stay as they are.").to_owned(),
                    ),
                    button,
                ])
                .spacing(space_s),
            );
        }
        if status.previous.is_none() && status.held.is_none() {
            section = section.add(
                settings::item_row(vec![
                    state_icon("emblem-ok-symbolic", false),
                    two_lines(
                        row_title(tr("No previous version")).into(),
                        tr("This computer has only ever run this version.").to_owned(),
                    ),
                ])
                .spacing(space_s),
            );
        }
        section.into()
    }

    /// Updates paused on an older version: said with the version, with the
    /// button that resumes them, and the download it starts when
    /// `with_progress` (Update shows it with the versions)
    fn paused_section<'a>(
        &'a self,
        status: &'a Status,
        with_progress: bool,
        space_xxs: u16,
        space_s: u16,
    ) -> Option<Element<'a, Message>> {
        if status.channel()? != Channel::Pinned {
            return None;
        }
        let button: Element<'a, Message> = if self.downloading() {
            widget::progress_bar::indeterminate_circular().into()
        } else {
            widget::button::standard(tr("Resume updates"))
                .on_press_maybe(
                    (self.busy.is_none() && !status.rollback_queued)
                        .then_some(Message::Early(false)),
                )
                .into()
        };
        let mut section = settings::section().add(
            settings::item_row(vec![
                state_icon("media-playback-pause-symbolic", false),
                two_lines(
                    row_title(tr("Updates are paused")).into(),
                    tr("This system stays on this version. Resume them to get one tested update a week again.").to_owned(),
                ),
                button,
            ])
            .spacing(space_s),
        );
        if with_progress
            && self.downloading()
            && let Some(row) = self.progress_row(space_xxs, space_s)
        {
            section = section.add(row);
        }
        Some(section.into())
    }

    /// The "Get new features early" switch (stable or testing), for systems
    /// that follow a channel
    fn channel_section<'a>(
        &'a self,
        status: &'a Status,
        space_xxs: u16,
        space_s: u16,
    ) -> Option<Element<'a, Message>> {
        let channel = status.channel()?;
        if channel == Channel::Pinned {
            return self.paused_section(status, true, space_xxs, space_s);
        }
        let caption = if self.downloading() {
            // With the progress bar under it, once the download starts
            tr("Downloading the new version… This can take a few minutes.")
        } else if channel == Channel::Dev {
            tr(
                "You follow the dev channel, chosen in a terminal. Turn this off to go back to one tested update a week.",
            )
        } else {
            tr(
                "Off (recommended): one tested update a week.\nOn: an update every day, sooner but less tested.",
            )
        };
        // Where it was put, while the change is made
        let on = match self.busy {
            Some(Busy::Switching(early)) => early,
            _ => channel != Channel::Stable,
        };
        let toggler = widget::toggler(on);
        let toggler = if self.busy.is_none() && !status.rollback_queued {
            toggler.on_toggle(Message::Early)
        } else {
            toggler
        };
        let mut section = settings::section().add(
            settings::item_row(vec![
                two_lines(
                    row_title(tr("Get new features early")).into(),
                    caption.to_owned(),
                ),
                toggler.into(),
            ])
            .spacing(space_s),
        );
        if self.downloading() {
            if let Some(row) = self.progress_row(space_xxs, space_s) {
                section = section.add(row);
            }
        } else if let Some(staged) = status.staged.as_ref()
            && !status.rollback_queued
            && staged.channel() != status.booted.channel()
        {
            // The other channel's version, downloaded: the switch shows
            // where the next restart goes
            section = section.add(
                settings::item_row(vec![
                    state_icon("system-reboot-symbolic", false),
                    two_lines(
                        row_title(tr("Takes effect at the next restart")).into(),
                        fill(
                            tr("Version {} is downloaded and checked. You can restart now or later."),
                            &staged.version,
                        ),
                    ),
                    widget::button::suggested(tr("Restart"))
                        .on_press(Message::Restart)
                        .into(),
                ])
                .spacing(space_s),
            );
        }
        Some(section.into())
    }
}

impl Page {
    /// "An older version": the stable versions of past weeks, listed once
    /// "Choose…" is clicked (the previous version above is the one put
    /// forward)
    fn older_section<'a>(
        &'a self,
        status: &'a Status,
        space_s: u16,
    ) -> Option<Element<'a, Message>> {
        status.channel()?;
        let available = self.busy.is_none() && !status.rollback_queued;
        let current = status.staged.as_ref().unwrap_or(&status.booted).tag();
        let mut section = settings::section().add(
            settings::item_row(vec![
                two_lines(
                    row_title(tr("An older version")).into(),
                    tr("Choose the stable version of a past week. The system then stays on it, without updates, until you resume them.").to_owned(),
                ),
                widget::button::standard(tr(if self.older.is_some() { "Hide" } else { "Choose…" }))
                    .on_press_maybe(available.then_some(Message::ShowOlder))
                    .into(),
            ])
            .spacing(space_s),
        );
        let tags = self.older.as_deref().unwrap_or_default();
        for tag in tags.iter().filter(|tag| Some(tag.as_str()) != current) {
            section = section.add(
                settings::item_row(vec![
                    text::body(fill(tr("Stable version of {}"), &date(tag)))
                        .width(Length::Fill)
                        .into(),
                    widget::button::standard(tr("Use this one"))
                        .on_press_maybe(available.then(|| Message::Pin(tag.clone())))
                        .into(),
                ])
                .spacing(space_s),
            );
        }
        Some(section.into())
    }
}

/// Older stable versions of the image (newest first, at most 8): its
/// stable-YYYYMMDD tags, listed anonymously from the registry. The newest
/// is the current stable, which the "Get new features early" switch covers.
/// The error: what the registry (or curl) said, when the list could not be
/// read. An image that is not from the registry has no older versions.
fn stable_tags(image: &str) -> Result<Vec<String>, String> {
    let Some(path) = image
        .strip_prefix("ghcr.io/")
        .and_then(|rest| rest.rsplit_once(':'))
        .map(|(path, _)| path.to_owned())
    else {
        return Ok(Vec::new());
    };
    let curl = |args: &[&str]| -> Result<serde_json::Value, String> {
        let output = std::process::Command::new("curl")
            .args(["-fsSL", "--max-time", "20"])
            .args(args)
            .output()
            .map_err(|error| format!("curl: {error}"))?;
        if !output.status.success() {
            let error = format!(
                "{}\ncurl: {}",
                String::from_utf8_lossy(&output.stderr).trim(),
                output.status
            );
            eprintln!("{error}");
            return Err(error);
        }
        serde_json::from_slice(&output.stdout).map_err(|error| format!("ghcr.io: {error}"))
    };
    let token = curl(&[&format!(
        "https://ghcr.io/token?scope=repository:{path}:pull"
    )])?;
    let token = token["token"]
        .as_str()
        .ok_or("ghcr.io: no token in the answer")?;
    let list = curl(&[
        "-H",
        &format!("Authorization: Bearer {token}"),
        &format!("https://ghcr.io/v2/{path}/tags/list?n=10000"),
    ])?;
    Ok(older_stable(
        list["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|tag| tag.as_str()),
    ))
}

/// The stable-YYYYMMDD tags among an image's, newest first, without the
/// newest (the current stable) and at most 8
fn older_stable<'a>(tags: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut tags: Vec<String> = tags
        .filter(|tag| is_stable_tag(tag))
        .map(str::to_owned)
        .collect();
    tags.sort_unstable_by(|a, b| b.cmp(a));
    tags.into_iter().skip(1).take(8).collect()
}

fn is_stable_tag(tag: &str) -> bool {
    tag.strip_prefix("stable-")
        .is_some_and(|date| date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()))
}

/// "stable-20261119" as a date in the session language
fn date(tag: &str) -> String {
    let digits = tag.trim_start_matches("stable-");
    if digits.len() != 8 {
        return tag.to_owned();
    }
    tr("{y}-{m}-{d}")
        .replace("{y}", &digits[..4])
        .replace("{m}", &digits[4..6])
        .replace("{d}", &digits[6..])
}

#[cfg(test)]
mod tests {
    use super::*;

    const IMAGE: &str = "ostree-image-signed:docker://ghcr.io/celenn-os/celenn";

    /// rpm-ostree status --json, with only what the page reads: (version,
    /// image reference, booted, staged) in the order of the next restarts
    fn json(deployments: &[(&str, &str, bool, bool)]) -> String {
        let deployments: Vec<serde_json::Value> = deployments
            .iter()
            .map(|(version, reference, booted, staged)| {
                serde_json::json!({
                    "version": version,
                    "container-image-reference": reference,
                    "booted": booted,
                    "staged": staged,
                })
            })
            .collect();
        serde_json::json!({ "deployments": deployments }).to_string()
    }

    fn deployment(reference: &str) -> Deployment {
        Deployment {
            reference: reference.to_owned(),
            ..Deployment::default()
        }
    }

    #[test]
    fn reads_the_versions_on_the_disk() {
        let stable = format!("{IMAGE}:stable");
        // Up to date, with the version before it to go back to
        let status = parse_status(
            &json(&[
                ("45.20261128.1", &stable, true, false),
                ("45.20261126", &stable, false, false),
            ]),
            None,
        )
        .unwrap();
        assert_eq!(status.booted.version, "45.20261128.1");
        assert_eq!(status.staged, None);
        assert_eq!(status.previous.as_ref().unwrap().version, "45.20261126");
        assert!(!status.rollback_queued);
        assert_eq!(status.held, None);

        // An update is downloaded: it starts at the next restart, and the
        // version to go back to is still the one before
        let status = parse_status(
            &json(&[
                ("45.20261130", &stable, false, true),
                ("45.20261128.1", &stable, true, false),
                ("45.20261126", &stable, false, false),
            ]),
            None,
        )
        .unwrap();
        assert_eq!(status.staged.as_ref().unwrap().version, "45.20261130");
        assert_eq!(status.previous.as_ref().unwrap().version, "45.20261126");
        assert!(!status.rollback_queued);

        // After "Go back to it": the previous version is first, and the
        // helper noted the version left behind
        let status = parse_status(
            &json(&[
                ("45.20261126", &stable, false, false),
                ("45.20261128.1", &stable, true, false),
            ]),
            Some("sha256:1234 45.20261128.1\n"),
        )
        .unwrap();
        assert!(status.rollback_queued);
        assert_eq!(status.held.as_deref(), Some("45.20261128.1"));

        // A first installation: nothing to go back to
        let status = parse_status(&json(&[("45.20261128.1", &stable, true, false)]), None).unwrap();
        assert_eq!(status.previous, None);
        assert!(!status.rollback_queued);
    }

    /// What cannot be read is an error with its cause, which the page
    /// shows: never a made-up status
    #[test]
    fn refuses_a_status_it_does_not_understand() {
        assert!(parse_status("not JSON", None).is_err());
        assert_eq!(
            parse_status("{}", None).unwrap_err(),
            "rpm-ostree lists no deployments"
        );
        let stable = format!("{IMAGE}:stable");
        assert_eq!(
            parse_status(&json(&[("45.20261126", &stable, false, false)]), None).unwrap_err(),
            "no booted deployment"
        );
        // A note cut short holds no version
        let status = parse_status(
            &json(&[("45.20261128.1", &stable, true, false)]),
            Some("sha256:1234"),
        )
        .unwrap();
        assert_eq!(status.held, None);
    }

    #[test]
    fn tells_the_channel_from_the_image() {
        let channel = |reference: &str| deployment(reference).channel();
        assert_eq!(channel(&format!("{IMAGE}:stable")), Some(Channel::Stable));
        assert_eq!(channel(&format!("{IMAGE}:testing")), Some(Channel::Testing));
        // The testing channel's first name
        assert_eq!(channel(&format!("{IMAGE}:latest")), Some(Channel::Testing));
        assert_eq!(channel(&format!("{IMAGE}:dev")), Some(Channel::Dev));
        assert_eq!(
            channel(&format!("{IMAGE}-nvidia:stable")),
            Some(Channel::Stable)
        );
        // An older stable version, or a version by its number: no updates
        assert_eq!(
            channel(&format!("{IMAGE}:stable-20261119")),
            Some(Channel::Pinned)
        );
        assert_eq!(
            channel(&format!("{IMAGE}:45.20261128.1")),
            Some(Channel::Pinned)
        );
        // The other ways rpm-ostree and bootc write the image
        assert_eq!(
            channel("ostree-unverified-registry:ghcr.io/celenn-os/celenn:stable"),
            Some(Channel::Stable)
        );
        assert_eq!(
            channel("ostree-unverified-image:docker://ghcr.io/celenn-os/celenn:testing"),
            Some(Channel::Testing)
        );
        // Not ours, or pinned by digest: the page offers no channel
        assert_eq!(
            channel("ostree-image-signed:docker://ghcr.io/ublue-os/bluefin:stable"),
            None
        );
        assert_eq!(channel(&format!("{IMAGE}@sha256:1234")), None);
        assert_eq!(channel(&format!("{IMAGE}:stable@sha256:1234")), None);
        assert_eq!(channel(""), None);

        let tagged = deployment(&format!("{IMAGE}:stable-20261119"));
        assert_eq!(tagged.image(), "ghcr.io/celenn-os/celenn:stable-20261119");
        assert_eq!(tagged.tag(), Some("stable-20261119"));
    }

    /// The channel is the one of the next restart: switching channel
    /// downloads the image of the new one first
    #[test]
    fn follows_the_channel_of_the_downloaded_version() {
        let status = parse_status(
            &json(&[
                ("45.20261130", &format!("{IMAGE}:testing"), false, true),
                ("45.20261128.1", &format!("{IMAGE}:stable"), true, false),
            ]),
            None,
        )
        .unwrap();
        assert_eq!(status.channel(), Some(Channel::Testing));
        assert_eq!(
            status.summary(),
            "current: 45.20261128.1\nchannel: testing\nstaged: 45.20261130\n\
             previous: none\nrollback-queued: no\nheld: none"
        );
    }

    #[test]
    fn lists_the_older_stable_versions() {
        assert!(is_stable_tag("stable-20261119"));
        for tag in [
            "stable",
            "stable-2026111",
            "stable-202611190",
            "stable-2026111a",
            "testing-20261119",
            "45.20261119",
            "sha256-1234.sig",
        ] {
            assert!(!is_stable_tag(tag), "{tag}");
        }
        // Newest first, without the current stable (the newest)
        let tags = [
            "stable-20261112",
            "testing",
            "stable",
            "stable-20261126",
            "45.20261119",
            "stable-20261119",
        ];
        assert_eq!(
            older_stable(tags.into_iter()),
            ["stable-20261119", "stable-20261112"]
        );
        // At most 8, the most recent ones
        let many: Vec<String> = (1..=12)
            .map(|day| format!("stable-202611{day:02}"))
            .collect();
        let older = older_stable(many.iter().map(String::as_str));
        assert_eq!(older.len(), 8);
        assert_eq!(older[0], "stable-20261111");
        assert_eq!(older[7], "stable-20261104");
        assert!(older_stable(["stable-20261126"].into_iter()).is_empty());
        assert!(older_stable(std::iter::empty()).is_empty());
    }

    /// What is not a date stays as it is (never a cut in the middle of it)
    #[test]
    fn writes_a_tag_as_a_date() {
        if crate::i18n::language().is_none() {
            assert_eq!(date("stable-20261119"), "2026-11-19");
        }
        assert_eq!(date("stable"), "stable");
        assert_eq!(date("stable-2026"), "stable-2026");
    }
}
