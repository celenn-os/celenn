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
// /usr/libexec/celenn-updates, a link to it). The versions on the disk are
// read by updates_status.rs.
//
// The look is the tours' (main.rs): same banner, title, rows and buttons.

use crate::common::{ToastAsk, fill, row_title, state_icon, two_lines};
use crate::failure::{self, Card, CardAction, CardMessage, Failed, Outcome};
use crate::i18n::tr;
use crate::update_progress::{self, Progress};
use crate::updates_status::{
    Channel, Deployment, Status, Summary, read_status, shown_version, stable_tags,
};
use cosmic::app::Task;
use cosmic::iced::{Alignment, Length, Subscription};
use cosmic::widget::{self, settings, text};
use cosmic::{Apply, Element, cosmic_theme, theme};
use std::time::{Duration, Instant};

const HELPER: &str = "/usr/libexec/celenn-updates-helper";
const RELEASES: &str = "https://github.com/celenn-os/celenn/releases";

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

/// The status read again when a tool that shows it is opened, once it is
/// older than this: rpm-ostree takes a moment, and a change made from Tools
/// reads it again at once
const STALE: Duration = Duration::from_secs(60);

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
                    row_title(fill(
                        tr("Current version: {}"),
                        &status.booted.shown_version(),
                    ))
                    .into(),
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
                            row_title(fill(
                                tr("Back to {} at the next restart"),
                                &previous.shown_version(),
                            ))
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
                        row_title(fill(
                            tr("Ready for the next restart: {}"),
                            &staged.shown_version(),
                        ))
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
                            row_title(fill(
                                tr("Back to {} at the next restart"),
                                &previous.shown_version(),
                            ))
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
                        row_title(fill(tr("Version {} is set aside"), &shown_version(held))).into(),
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
                        row_title(fill(tr("Previous version: {}"), &previous.shown_version())).into(),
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
                            &staged.shown_version(),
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
