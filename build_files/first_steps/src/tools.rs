// Celenn OS Tools: what people would otherwise do with commands (`ujust`,
// bootc...), as a toolbox. The first page shows where things stand in one
// line, a search, and the tools as tiles named after what people want to
// do, each saying how things are (overview.rs). A tile opens its tool: a
// short header (its symbol, its name, what it does, a "?" that opens its
// part of the documentation), its rows, then at the bottom the way back to
// the toolbox and, for experienced users, the matching command. The tools
// follow the first steps tour's words: what the tour shows once, the
// toolbox keeps, under the same name.
//
//   Every day              Update, Install apps, Web apps (webapps.rs),
//                          Free up space, Protect your files, Print and
//                          scan
//   My computer            What's inside, Change computers, Spare the
//                          battery, Other disks, Make it yours, NVIDIA
//                          driver, Microsoft fonts
//   When something is wrong  Go back, Repair, Get help
//   For experienced users  (a button under the tiles) the update channel,
//                          an older version, the firmware settings, virtual
//                          machines, FlatPark
//
// The tools come from the pages that hold their code and state:
// updates_page.rs, maintenance.rs, more.rs (more_disks.rs,
// more_transfer.rs), help.rs and overview.rs; a tool may show parts of
// several. The window keeps one toaster for all of them, and shows what
// did not work, whatever the tool, the same way: the failure card, in a
// dialog over the window (failure.rs).
// Each button runs the same program as the matching `ujust` command, so the
// terminal and the window do the same thing. Changes that need root go
// through small helpers run with pkexec (an administrator password).
// No notifications about updates: the system looks after itself, this is
// for when people want to look or act. The one notification is a disk almost
// full (housekeeping.rs), which people have to act on.
//
//   celenn-tools               the window, on the toolbox
//   celenn-tools --tool NAME   the window, on a tool (Tool::name)
//   celenn-tools --updates     the window, on Update (also when run as
//                                   /usr/libexec/celenn-updates)
//   celenn-tools --maintenance / --computer / --software /
//                     --appearance / --help-page   the tools that replace
//                                   the pages of the same names
//   celenn-tools --quick       the quick menu (quick.rs; Super + Alt +
//                                   Space): what people do most, and the
//                                   toolbox one click away
//   celenn-tools --restore     the window, on Change computers,
//                                   choosing a settings file to take back
//                                   (transfer.rs)
//   celenn-tools --housekeeping  empties the old trash, warns when the
//                                   disk is almost full (no window; run by
//                                   celenn-housekeeping.timer)
//   celenn-tools --status / --older   see updates_page.rs (tests)
//   celenn-tools --check       image build test: every text has its
//                                   translations (no window)
//
// Text is in English, translated from the PO files of po/tools/.

use common::{Summary, ToastAsk, dim_caption, fill};
use cosmic::app::{Core, Settings, Task};
use cosmic::iced::core::text::Wrapping;
use cosmic::iced::{Alignment, Length, Limits};
use cosmic::widget::{self, text, toaster::Toasts};
use cosmic::{Application, ApplicationExt, Apply, Element, cosmic_theme, executor, theme};
use failure::{Card, CardAction, CardMessage, Failed};

/// The first steps tour, opened again from the toolbox
const TOUR: &str = "/usr/libexec/celenn-tour";
/// The Parental controls app (its own window: the toolbox's tile opens it)
const PARENTAL: &str = "/usr/libexec/celenn-parental-controls";

mod apps;
mod common;
mod devtools;
mod disks;
mod edition;
mod failure;
mod hardware;
mod help;
mod housekeeping;
mod i18n;
mod layout;
mod maintenance;
mod more;
mod network;
mod overview;
mod process;
mod quick;
mod style;
// What the tour reads from the system; Tools uses the settings folder and
// the first-boot apps (transfer.rs)
#[allow(dead_code)]
mod system;
mod toggle;
mod transfer;
mod units;
mod update_progress;
mod updates_page;
mod webapp_folder;
mod webapp_icons;
mod webapp_launcher;
mod webapp_site;
mod webapps;
use i18n::tr;

pub(crate) const LANGUAGES: &[(&str, &str)] = &[
    ("de", include_str!("../po/tools/de.po")),
    ("es", include_str!("../po/tools/es.po")),
    ("fr", include_str!("../po/tools/fr.po")),
    ("it", include_str!("../po/tools/it.po")),
    ("pt_BR", include_str!("../po/tools/pt_BR.po")),
];
pub(crate) const TEMPLATE: &str = include_str!("../po/tools/celenn-tools.pot");
pub(crate) const PO_DIR: &str = "po/tools";
pub(crate) const TEMPLATE_NAME: &str = "celenn-tools.pot";

/// The window's own texts and the tools'; each page lists its own
const TEXTS: &[&str] = &[
    "Celenn OS Tools",
    SWITCH_USER_FAILED,
    "Some changes ask for the password of a parent or an administrator.",
    "Toolbox",
    "Every day",
    "My computer",
    "When something is wrong",
    "For experienced users…",
    "First steps again",
    "Help on this tool",
    "In a terminal:",
    "Copy",
    "Update",
    "Celenn OS updates itself in the background. A new version starts at the next restart, without interrupting you.",
    "System, apps and devices",
    "Install apps",
    "Ready in one click. In each list, the apps most used on Linux are already ticked.",
    "Office, games, school…",
    "Web apps",
    "Your favourite sites in their own window, with their icon in your apps and the dock.",
    "WhatsApp, Netflix, Gmail…",
    "Free up space",
    "Remove what nothing uses any more. Your files stay as they are.",
    "Disk space and the trash",
    "Protect your files",
    "A copy of your files on a USB drive or another disk, made by itself every day.",
    "A copy of your files",
    "Print and scan",
    "Printers on the network or plugged in by USB show up by themselves. Add one or set it up here.",
    "Printers and scanners",
    "Change computers",
    "Take your settings, your apps and your files to another Celenn OS computer.",
    "Settings, apps and files",
    "What's inside",
    "Its name, what it is made of, and how it starts.",
    "Name, processor, memory",
    "Spare the battery",
    "Charging stops at 80 %: the battery lasts longer when the laptop stays plugged in.",
    "The battery charge limit",
    "Other disks",
    "Turn on the ones you want open at every startup, without clicking them in Files.",
    "Disks open at startup",
    "Make it yours",
    "Dark or light, and the layout of the desktop.",
    "Theme and layout",
    "NVIDIA driver",
    "Use the NVIDIA edition of Celenn OS, with NVIDIA's own driver, for games and graphics apps.",
    "The graphics card's driver",
    "Microsoft fonts",
    "Arial, Times New Roman, Verdana… for documents made on Windows.",
    "Arial, Times New Roman, Verdana…",
    "Parental controls",
    "Screen time, bedtime, websites and apps, for each child.",
    "Screen time, bedtime, websites",
    "Installed.",
    "Go back",
    "Something wrong since the last update? Go back to the previous version. Your files and settings stay as they are.",
    "To the previous version",
    "Repair",
    "Put back what is missing: the apps that come with Celenn OS, the Celenn OS look, your COSMIC settings.",
    "Apps, look, settings",
    "Get help",
    "Find answers, ask a question, or tell us what goes wrong.",
    "Guide, questions, report a problem",
    "For experienced users",
    "Useful when you know what you are doing. Each one is also a ujust command.",
    "Channel, versions, firmware, virtual machines",
];

/// A tool: a tile on the toolbox, then its own page
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Update,
    Apps,
    WebApps,
    Space,
    Backup,
    Print,
    Transfer,
    Inside,
    Battery,
    Disks,
    Look,
    Nvidia,
    Fonts,
    /// Opens the Parental controls app (no page of its own)
    Parental,
    Rollback,
    Repair,
    Help,
    Advanced,
}

/// The toolbox's groups of tiles, in order (Advanced: a button under them)
pub const GROUPS: &[(&str, &[Tool])] = &[
    (
        "Every day",
        &[
            Tool::Update,
            Tool::Apps,
            Tool::WebApps,
            Tool::Space,
            Tool::Backup,
            Tool::Print,
        ],
    ),
    (
        "My computer",
        &[
            Tool::Inside,
            Tool::Transfer,
            Tool::Battery,
            Tool::Disks,
            Tool::Look,
            Tool::Nvidia,
            Tool::Fonts,
            Tool::Parental,
        ],
    ),
    (
        "When something is wrong",
        &[Tool::Rollback, Tool::Repair, Tool::Help],
    ),
];

impl Tool {
    pub const ALL: [Tool; 18] = [
        Tool::Update,
        Tool::Apps,
        Tool::WebApps,
        Tool::Space,
        Tool::Backup,
        Tool::Print,
        Tool::Transfer,
        Tool::Inside,
        Tool::Battery,
        Tool::Disks,
        Tool::Look,
        Tool::Nvidia,
        Tool::Fonts,
        Tool::Parental,
        Tool::Rollback,
        Tool::Repair,
        Tool::Help,
        Tool::Advanced,
    ];

    /// Its name on the command line (--tool NAME)
    pub fn name(self) -> &'static str {
        match self {
            Tool::Update => "update",
            Tool::Apps => "apps",
            Tool::WebApps => "web-apps",
            Tool::Space => "space",
            Tool::Backup => "backup",
            Tool::Print => "print",
            Tool::Transfer => "transfer",
            Tool::Inside => "inside",
            Tool::Battery => "battery",
            Tool::Disks => "disks",
            Tool::Look => "look",
            Tool::Nvidia => "nvidia",
            Tool::Fonts => "fonts",
            Tool::Parental => "parental-controls",
            Tool::Rollback => "rollback",
            Tool::Repair => "repair",
            Tool::Help => "help",
            Tool::Advanced => "advanced",
        }
    }

    /// Its title, what it does (under the title), and its tile's caption
    /// until its state is known. The first steps tour's titles where it
    /// shows the same thing (Protect your files, Make it yours).
    pub fn texts(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Tool::Update => (
                "Update",
                "Celenn OS updates itself in the background. A new version starts at the next restart, without interrupting you.",
                "System, apps and devices",
            ),
            Tool::Apps => (
                "Install apps",
                "Ready in one click. In each list, the apps most used on Linux are already ticked.",
                "Office, games, school…",
            ),
            Tool::WebApps => (
                "Web apps",
                "Your favourite sites in their own window, with their icon in your apps and the dock.",
                "WhatsApp, Netflix, Gmail…",
            ),
            Tool::Space => (
                "Free up space",
                "Remove what nothing uses any more. Your files stay as they are.",
                "Disk space and the trash",
            ),
            Tool::Backup => (
                "Protect your files",
                "A copy of your files on a USB drive or another disk, made by itself every day.",
                "A copy of your files",
            ),
            Tool::Print => (
                "Print and scan",
                "Printers on the network or plugged in by USB show up by themselves. Add one or set it up here.",
                "Printers and scanners",
            ),
            Tool::Transfer => (
                "Change computers",
                "Take your settings, your apps and your files to another Celenn OS computer.",
                "Settings, apps and files",
            ),
            Tool::Inside => (
                "What's inside",
                "Its name, what it is made of, and how it starts.",
                "Name, processor, memory",
            ),
            Tool::Battery => (
                "Spare the battery",
                "Charging stops at 80 %: the battery lasts longer when the laptop stays plugged in.",
                "The battery charge limit",
            ),
            Tool::Disks => (
                "Other disks",
                "Turn on the ones you want open at every startup, without clicking them in Files.",
                "Disks open at startup",
            ),
            Tool::Look => (
                "Make it yours",
                "Dark or light, and the layout of the desktop.",
                "Theme and layout",
            ),
            Tool::Nvidia => (
                "NVIDIA driver",
                "Use the NVIDIA edition of Celenn OS, with NVIDIA's own driver, for games and graphics apps.",
                "The graphics card's driver",
            ),
            Tool::Fonts => (
                "Microsoft fonts",
                "Arial, Times New Roman, Verdana… for documents made on Windows.",
                "Arial, Times New Roman, Verdana…",
            ),
            Tool::Parental => (
                "Parental controls",
                "Screen time, bedtime, websites and apps, for each child.",
                "Screen time, bedtime, websites",
            ),
            Tool::Rollback => (
                "Go back",
                "Something wrong since the last update? Go back to the previous version. Your files and settings stay as they are.",
                "To the previous version",
            ),
            Tool::Repair => (
                "Repair",
                "Put back what is missing: the apps that come with Celenn OS, the Celenn OS look, your COSMIC settings.",
                "Apps, look, settings",
            ),
            Tool::Help => (
                "Get help",
                "Find answers, ask a question, or tell us what goes wrong.",
                "Guide, questions, report a problem",
            ),
            Tool::Advanced => (
                "For experienced users",
                "Useful when you know what you are doing. Each one is also a ujust command.",
                "Channel, versions, firmware, virtual machines",
            ),
        }
    }

    pub fn title(self) -> &'static str {
        self.texts().0
    }

    /// Its symbol, on its tile and at the top of its page
    pub fn icon(self) -> &'static str {
        match self {
            Tool::Update => "software-update-available-symbolic",
            Tool::Apps => "system-software-install-symbolic",
            Tool::WebApps => "web-browser-symbolic",
            Tool::Space => "edit-clear-all-symbolic",
            Tool::Backup => "document-save-symbolic",
            Tool::Print => "printer-symbolic",
            // Drawn for Celenn OS (branding/icons/build.py)
            Tool::Transfer => "celenn-tools-transfer-symbolic",
            Tool::Inside => "computer-symbolic",
            Tool::Battery => "battery-symbolic",
            Tool::Disks => "drive-multidisk-symbolic",
            Tool::Look => "preferences-appearance-symbolic",
            Tool::Nvidia => "video-display-symbolic",
            Tool::Fonts => "font-symbolic",
            Tool::Parental => "preferences-system-parental-controls-symbolic",
            Tool::Rollback => "edit-undo-symbolic",
            Tool::Repair => "emblem-system-symbolic",
            Tool::Help => "help-browser-symbolic",
            Tool::Advanced => "preferences-other-symbolic",
        }
    }

    /// Its part of the documentation on the site (the "?" button)
    pub fn docs(self) -> &'static str {
        match self {
            Tool::Update => "docs/#updates",
            Tool::Rollback => "docs/troubleshooting/#bad-update",
            Tool::Apps | Tool::WebApps | Tool::Fonts => "docs/#apps",
            Tool::Space => "docs/#tools",
            Tool::Repair => "docs/troubleshooting/#settings",
            Tool::Backup | Tool::Transfer => "docs/#data",
            Tool::Inside => "docs/#computer-name",
            Tool::Print | Tool::Battery | Tool::Disks | Tool::Nvidia => "docs/#hardware",
            Tool::Look => "docs/#look",
            Tool::Parental => "docs/#parental",
            Tool::Help => "docs/#help",
            Tool::Advanced => "docs/#ujust",
        }
    }

    /// The command that does the same, for experienced users
    pub fn command(self) -> Option<&'static str> {
        match self {
            Tool::Space => Some("ujust clean-system"),
            Tool::Battery => Some("ujust toggle-battery-limit"),
            Tool::Look => Some("ujust toggle-dark-mode"),
            // Its name and what it is made of; `hostnamectl hostname NAME`
            // renames it
            Tool::Inside => Some("hostnamectl"),
            Tool::Fonts => Some("ujust install-microsoft-fonts"),
            Tool::Nvidia => Some("ujust enroll-secure-boot-key"),
            Tool::Rollback => Some("sudo bootc rollback"),
            Tool::Repair => Some("ujust reset-cosmic-theme"),
            Tool::Help => Some("ujust report-bug"),
            Tool::Advanced => Some("ujust"),
            _ => None,
        }
    }
}

/// What `celenn-switch-user` says when it cannot lock the screen
const SWITCH_USER_FAILED: &str = "Could not switch user: the screen could not be locked.";

/// `celenn-tools --switch-user-failed`, run by /usr/libexec/celenn-switch-user
/// when the screen could not be locked: says so in the session's language, in
/// a notification and on the error output. The script has no translations of
/// its own: the text is in the catalog, checked like every other one.
fn switch_user_failed() -> i32 {
    let message = i18n::tr(SWITCH_USER_FAILED);
    eprintln!("{message}");
    let sent = std::process::Command::new("notify-send")
        .args([
            "--app-name=COSMIC",
            "--icon=dialog-warning-symbolic",
            message,
        ])
        .stdin(std::process::Stdio::null())
        .status();
    if let Err(error) = sent {
        eprintln!("notify-send: {error}");
    }
    1
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let options = &args[1..];
    if options.iter().any(|arg| arg == "--check") {
        let texts: Vec<&str> = [
            TEXTS,
            updates_page::TEXTS,
            update_progress::TEXTS,
            units::TEXTS,
            maintenance::TEXTS,
            more::TEXTS,
            more::NAME_TEXTS,
            help::TEXTS,
            housekeeping::TEXTS,
            failure::TEXTS,
            overview::TEXTS,
            transfer::TEXTS,
            disks::TEXTS,
            webapps::TEXTS,
            quick::TEXTS,
        ]
        .concat();
        let mut sorted = texts.clone();
        sorted.extend(apps::texts());
        sorted.sort_unstable();
        sorted.dedup();
        std::process::exit(if i18n::check(&sorted) { 0 } else { 1 });
    }
    if options.iter().any(|arg| arg == "--quick") {
        return quick::run();
    }
    if options.iter().any(|arg| arg == "--housekeeping") {
        std::process::exit(housekeeping::run());
    }
    if options.iter().any(|arg| arg == "--switch-user-failed") {
        std::process::exit(switch_user_failed());
    }
    if let Some(code) = updates_page::command_line(options) {
        std::process::exit(code);
    }
    // (web apps made by an older version, without opening their page)
    webapps::update_older();
    let settings = Settings::default()
        .size(cosmic::iced::Size::new(1000.0, 760.0))
        .size_limits(Limits::NONE.min_width(520.0).min_height(480.0));
    cosmic::app::run::<App>(settings, first_tool(&args))?;
    Ok(())
}

/// The tool the window opens on (None: the toolbox), from its options
fn first_tool(args: &[String]) -> Option<Tool> {
    // Run as /usr/libexec/celenn-updates (a link): Update
    if args
        .first()
        .is_some_and(|name| name.ends_with("celenn-updates"))
    {
        return Some(Tool::Update);
    }
    let options = &args[1..];
    if let Some(name) = options
        .iter()
        .position(|arg| arg == "--tool")
        .and_then(|at| options.get(at + 1))
    {
        // (Parental controls is an app of its own, not a page)
        return Tool::ALL
            .into_iter()
            .find(|tool| tool.name() == name && *tool != Tool::Parental);
    }
    // The options of the pages before the toolbox
    options.iter().find_map(|arg| match arg.as_str() {
        "--updates" => Some(Tool::Update),
        "--maintenance" => Some(Tool::Space),
        "--computer" => Some(Tool::Inside),
        "--software" => Some(Tool::Apps),
        "--appearance" => Some(Tool::Look),
        "--restore" => Some(Tool::Transfer),
        "--help-page" => Some(Tool::Help),
        _ => None,
    })
}

#[derive(Clone, Debug)]
pub enum Message {
    Overview(overview::Message),
    Updates(updates_page::Message),
    Maintenance(maintenance::Message),
    More(more::Message),
    Help(help::Message),
    WebApps(webapps::Message),
    /// A tool, or the toolbox (None)
    Open(Option<Tool>),
    /// The documentation of a tool, or of the toolbox (None)
    Docs(Option<Tool>),
    /// A tool's command, to the clipboard
    CopyCommand(&'static str),
    CloseToast(widget::ToastId),
    /// A toast's button: closes it, then sends its message
    ToastAction(widget::ToastId, Box<Message>),
    /// A program the window starts did not start
    Failed(Box<Failed<Message>>),
    /// The dialog of what did not work
    Card(CardMessage),
}

struct App {
    core: Core,
    /// The tool shown; None: the toolbox
    tool: Option<Tool>,
    overview: overview::Page,
    updates: updates_page::Page,
    maintenance: maintenance::Page,
    more: more::Page,
    help: help::Page,
    webapps: webapps::Page,
    toasts: Toasts<Message>,
    /// What did not work, of every tool: the first one shows in a dialog
    /// over the window until it is answered, then the next
    cards: Vec<Card<Message>>,
    /// What the tiles said when the toolbox was last read in full (kept in
    /// the cache folder, overview.rs): what they show until what they say
    /// now is read
    kept: Vec<(Tool, Summary)>,
}

impl App {
    /// A tool or the toolbox was opened (coming from `from`): what it
    /// shows is read again, in the background, so that it shows at once
    /// with what was known, then what changed
    fn shown(&mut self, from: Option<Tool>) -> Task<Message> {
        let updates = |page: &mut updates_page::Page| {
            page.opened().map(|action| action.map(Message::Updates))
        };
        let opened = match self.tool {
            None => Task::batch([
                self.overview
                    .shown(from == Some(Tool::Update))
                    .map(|action| action.map(Message::Overview)),
                // (Update's tile)
                updates(&mut self.updates),
            ]),
            Some(Tool::Update | Tool::Rollback | Tool::Advanced) => updates(&mut self.updates),
            Some(Tool::Disks) => self
                .more
                .opened(more::Part::Disks)
                .map(|action| action.map(Message::More)),
            Some(Tool::Apps) => self
                .more
                .opened(more::Part::Apps)
                .map(|action| action.map(Message::More)),
            Some(Tool::Inside) => self
                .more
                .opened(more::Part::Inside)
                .map(|action| action.map(Message::More)),
            Some(Tool::WebApps) => self
                .webapps
                .opened()
                .map(|action| action.map(Message::WebApps)),
            Some(_) => Task::none(),
        };
        // From the top
        let id = cosmic::iced::widget::Id::new(SCROLL);
        Task::batch([
            opened,
            cosmic::iced::widget::scrollable::snap_to(
                id,
                cosmic::iced::widget::scrollable::RelativeOffset {
                    x: Some(0.0),
                    y: Some(0.0),
                },
            ),
        ])
    }

    /// A toast a page asked for, its button sending the page's message
    fn toast<M: Clone + Send + 'static>(
        &mut self,
        ask: ToastAsk<M>,
        wrap: fn(M) -> Message,
    ) -> Task<Message> {
        let mut toast = widget::toaster::Toast::new(ask.text);
        if let Some((label, message)) = ask.action {
            toast = toast.action(label, move |id| {
                Message::ToastAction(id, Box::new(wrap((*message).clone())))
            });
        }
        self.toasts.push(toast).map(cosmic::Action::App)
    }

    /// A short message of the window itself
    fn say(&mut self, text: &str) -> Task<Message> {
        self.toasts
            .push(widget::toaster::Toast::new(text.to_owned()))
            .map(cosmic::Action::App)
    }

    /// What a page says did not work, if anything, goes to the dialog
    fn failed<M>(&mut self, failed: Option<Failed<M>>, wrap: fn(M) -> Message) {
        if let Some(failed) = failed {
            self.cards.push(failed.map(wrap).into());
        }
    }

    /// A message of the window or of a page: what the page says did not
    /// work is taken for the dialog at once
    fn handle(&mut self, message: Message) -> Task<Message> {
        let task = self.route(message);
        let failed = self.overview.take_failed();
        self.failed(failed, Message::Overview);
        let failed = self.updates.take_failed();
        self.failed(failed, Message::Updates);
        let failed = self.maintenance.take_failed();
        self.failed(failed, Message::Maintenance);
        let failed = self.more.take_failed();
        self.failed(failed, Message::More);
        let failed = self.help.take_failed();
        self.failed(failed, Message::Help);
        let failed = self.webapps.take_failed();
        self.failed(failed, Message::WebApps);
        task
    }

    fn route(&mut self, message: Message) -> Task<Message> {
        match message {
            // An app of its own: the window stays where it is
            Message::Open(Some(Tool::Parental)) => failure::launch(
                PARENTAL,
                &[],
                common::open_title(tr("Parental controls")),
                Message::Open(Some(Tool::Parental)),
                Message::Failed,
            ),
            Message::Open(tool) => {
                let from = std::mem::replace(&mut self.tool, tool);
                self.shown(from)
            }
            Message::Overview(overview::Message::Go(tool)) => self.route(Message::Open(Some(tool))),
            Message::Docs(tool) => {
                let path = tool.map_or("docs/", Tool::docs);
                failure::launch(
                    "xdg-open",
                    &[&common::site_url(path)],
                    tr("Help on this tool"),
                    Message::Docs(tool),
                    Message::Failed,
                )
            }
            Message::CopyCommand(command) => Task::batch([
                cosmic::iced::clipboard::write(command.to_owned()),
                self.say(tr("Copied.")),
            ]),
            Message::CloseToast(id) => {
                self.toasts.remove(id);
                Task::none()
            }
            Message::ToastAction(id, message) => {
                self.toasts.remove(id);
                self.route(*message)
            }
            Message::Failed(failed) => {
                self.cards.push((*failed).into());
                Task::none()
            }
            Message::Card(message) => {
                let Some(card) = self.cards.first_mut() else {
                    return Task::none();
                };
                match card.update(message) {
                    CardAction::None => Task::none(),
                    CardAction::Close => {
                        self.cards.remove(0);
                        Task::none()
                    }
                    CardAction::Retry(message) => {
                        self.cards.remove(0);
                        self.route(message)
                    }
                }
            }
            Message::Updates(updates_page::Message::Toast(ask)) => {
                self.toast(ask, Message::Updates)
            }
            Message::Maintenance(maintenance::Message::Toast(ask)) => {
                self.toast(ask, Message::Maintenance)
            }
            Message::More(more::Message::Toast(ask)) => self.toast(ask, Message::More),
            // Install apps' web apps tile
            Message::More(more::Message::WebApps) => self.route(Message::Open(Some(Tool::WebApps))),
            Message::WebApps(webapps::Message::Toast(ask)) => self.toast(ask, Message::WebApps),
            Message::Help(help::Message::Toast(ask)) => self.toast(ask, Message::Help),
            Message::WebApps(message) => self
                .webapps
                .update(message)
                .map(|action| action.map(Message::WebApps)),
            Message::Overview(message) => self
                .overview
                .update(message)
                .map(|action| action.map(Message::Overview)),
            Message::Updates(message) => self
                .updates
                .update(message)
                .map(|action| action.map(Message::Updates)),
            Message::Maintenance(message) => self
                .maintenance
                .update(message)
                .map(|action| action.map(Message::Maintenance)),
            Message::More(message) => self
                .more
                .update(message)
                .map(|action| action.map(Message::More)),
            Message::Help(message) => self
                .help
                .update(message)
                .map(|action| action.map(Message::Help)),
        }
    }

    /// Whether what a tool's tile says was read since the window opened
    fn tile_read(&self, tool: Tool) -> bool {
        match tool {
            Tool::Update => self.updates.system().is_some() && self.overview.firmware_read(),
            Tool::Backup | Tool::Space => self.overview.is_read(),
            Tool::Rollback => self.updates.system().is_some(),
            Tool::Repair => self.maintenance.is_read(),
            // (the same words, whatever is read, or read before the first
            // frame)
            Tool::Apps
            | Tool::Transfer
            | Tool::WebApps
            | Tool::Parental
            | Tool::Help
            | Tool::Advanced => true,
            _ => self.more.is_read(),
        }
    }

    /// What a tool's tile shows as the window opens: what it says once
    /// read, until then what it said last time (overview.rs)
    fn tile(&self, tool: Tool) -> Summary {
        let kept = self.kept.iter().find(|(kept, _)| *kept == tool);
        overview::tile_shown(
            self.summary(tool),
            self.tile_read(tool),
            kept.map(|(_, summary)| summary),
        )
    }

    /// Once every tile was read, what they say is kept for the next window
    /// (only when it changed)
    fn keep_tiles(&mut self) {
        let tools = || GROUPS.iter().flat_map(|(_, tools)| tools.iter().copied());
        if !tools().all(|tool| self.tile_read(tool)) {
            return;
        }
        let tiles: Vec<(Tool, Summary)> = tools().map(|tool| (tool, self.summary(tool))).collect();
        if tiles != self.kept {
            overview::keep_tiles(&tiles);
            self.kept = tiles;
        }
    }

    /// What a tool's tile says: the parts of the pages that know
    fn summary(&self, tool: Tool) -> Summary {
        match tool {
            Tool::Update => self.overview.update_summary(self.updates.system()),
            Tool::Backup | Tool::Space => self.overview.summary(tool),
            Tool::Rollback => match self.updates.previous() {
                Some(version) => Summary::Says(fill(tr("Version {}"), version)),
                None => Summary::Unknown,
            },
            Tool::Repair => match self.maintenance.missing() {
                0 => Summary::Unknown,
                1 => Summary::Warns(tr("One of them was removed. Put it back?").to_owned()),
                count => Summary::Warns(fill(
                    tr("{} of them were removed. Put them back?"),
                    &count.to_string(),
                )),
            },
            Tool::WebApps => self
                .webapps
                .summary()
                .map_or(Summary::Unknown, Summary::Says),
            Tool::Help | Tool::Advanced => Summary::Unknown,
            // For the parents (administrators), when the app is there
            Tool::Parental => {
                if system::is_admin() && std::path::Path::new(PARENTAL).is_file() {
                    Summary::Unknown
                } else {
                    Summary::Hidden
                }
            }
            _ => self.more.summary(more_part(tool)),
        }
    }

    /// Whether what a tool's page shows above its last part was read (a
    /// page opened as the window starts): until then the page shows its
    /// header only, so that its rows come together rather than a part read
    /// later pushing down the ones under it. (Parts that come at the end,
    /// such as Update's firmware row, move nothing.)
    fn ready(&self, tool: Tool) -> bool {
        match tool {
            Tool::Update | Tool::Rollback => self.updates.system().is_some(),
            Tool::Advanced => self.updates.system().is_some() && self.more.is_read(),
            Tool::Repair => self.maintenance.is_read() && self.more.is_read(),
            _ => true,
        }
    }

    /// A tool's rows: the parts of the pages it shows
    fn tool_view(&self, tool: Tool) -> Element<'_, Message> {
        let space_s = theme::spacing().space_s;
        let more = |part| self.more.view(part).map(Message::More);
        let parts: Vec<Element<'_, Message>> = match tool {
            Tool::Update => {
                let mut parts = vec![
                    self.updates
                        .view(updates_page::Part::Main)
                        .map(Message::Updates),
                ];
                if self.maintenance.has_firmware() {
                    parts.push(
                        self.maintenance
                            .view(maintenance::Part::Firmware)
                            .map(Message::Maintenance),
                    );
                }
                parts
            }
            Tool::Space => vec![
                self.maintenance
                    .view(maintenance::Part::Space)
                    .map(Message::Maintenance),
            ],
            Tool::Backup => vec![self.overview.backup_view().map(Message::Overview)],
            Tool::Rollback => vec![
                self.updates
                    .view(updates_page::Part::Rollback)
                    .map(Message::Updates),
            ],
            Tool::Repair => vec![
                self.maintenance
                    .view(maintenance::Part::Repair)
                    .map(Message::Maintenance),
                more(more::Part::Repair),
            ],
            Tool::Help => vec![self.help.view().map(Message::Help)],
            Tool::WebApps => vec![self.webapps.view().map(Message::WebApps)],
            Tool::Advanced => vec![
                self.updates
                    .view(updates_page::Part::Advanced)
                    .map(Message::Updates),
                more(more::Part::Advanced),
            ],
            _ => vec![more(more_part(tool))],
        };
        parts
            .into_iter()
            .fold(
                widget::column::with_capacity(3).spacing(space_s),
                |column, part| column.push(part),
            )
            .into()
    }

    /// A tool's page: its header, its rows, then the way back and its
    /// command
    fn tool_page(&self, tool: Tool) -> Element<'_, Message> {
        let cosmic_theme::Spacing {
            space_xxs,
            space_s,
            space_m,
            ..
        } = theme::spacing();
        let (title, lead, _) = tool.texts();
        // A child or a standard account: the changes that need root ask for
        // someone else's password, said once under the purpose of the tools
        // that have such changes
        let asks_root = !matches!(
            tool,
            Tool::Backup | Tool::Transfer | Tool::Inside | Tool::Look | Tool::Help | Tool::WebApps
        );
        let lead = if system::is_admin() || !asks_root {
            tr(lead).to_owned()
        } else {
            format!(
                "{}\n{}",
                tr(lead),
                tr("Some changes ask for the password of a parent or an administrator.")
            )
        };
        let help = widget::tooltip(
            widget::button::icon(common::symbol_handle("help-browser-symbolic", 0))
                .name(tr("Help on this tool"))
                .on_press(Message::Docs(Some(tool))),
            text::body(tr("Help on this tool")),
            widget::tooltip::Position::Bottom,
        );
        let header = widget::row::with_capacity(3)
            .spacing(space_s)
            .align_y(Alignment::Center)
            .push(common::tool_icon(tool.icon(), 44))
            .push(
                widget::column::with_capacity(2)
                    .spacing(2)
                    .push(text::title3(tr(title)))
                    .push(dim_caption(lead).wrapping(Wrapping::Word))
                    .width(Length::Fill),
            )
            .push(help);
        // (until what it shows is read: its header only)
        let rows = if self.ready(tool) {
            self.tool_view(tool)
        } else {
            widget::space::vertical().height(Length::Shrink).into()
        };
        let body = widget::column::with_capacity(3)
            .push(header)
            .push(widget::space::vertical().height(space_m))
            .push(rows)
            .push(widget::space::vertical().height(space_m));
        let mut footer = widget::row::with_capacity(5)
            .spacing(space_xxs)
            .align_y(Alignment::Center)
            .push(
                widget::button::standard(tr("Toolbox"))
                    .leading_icon(common::symbol_handle("go-previous-symbolic", 0))
                    .on_press(Message::Open(None)),
            )
            .push(widget::space::horizontal().width(Length::Fill));
        if let Some(command) = tool.command() {
            footer = footer
                .push(dim_caption(tr("In a terminal:")))
                .push(text::monotext(command).size(13))
                .push(
                    widget::button::icon(common::symbol_handle("edit-copy-symbolic", 0))
                        .name(tr("Copy"))
                        .tooltip(tr("Copy"))
                        .on_press(Message::CopyCommand(command)),
                );
        }
        // Web apps: its tiles as wide as the toolbox's
        let width = if tool == Tool::WebApps { WIDE } else { 640.0 };
        frame(body.into(), footer.into(), width)
    }
}

/// The width of the toolbox (and of the pages with tiles)
const WIDE: f32 = 880.0;

/// The scroll area of the pages (back to the top when one opens)
const SCROLL: &str = "page";

/// A page: its content, which scrolls only when the window is made smaller
/// than its default size, and its footer always at the bottom
fn frame<'a>(
    body: Element<'a, Message>,
    footer: Element<'a, Message>,
    width: f32,
) -> Element<'a, Message> {
    let cosmic_theme::Spacing {
        space_xxs, space_s, ..
    } = theme::spacing();
    let center = |element: Element<'a, Message>| {
        element
            .apply(widget::container)
            .max_width(width)
            .apply(widget::container)
            .center_x(Length::Fill)
    };
    widget::column::with_capacity(2)
        .push(
            center(body)
                .padding([space_xxs, 0])
                .apply(widget::scrollable)
                .id(cosmic::iced::widget::Id::new(SCROLL))
                .height(Length::Fill),
        )
        .push(center(footer).padding([space_s, 0, 0, 0]))
        .padding([0, 0, space_s, 0])
        .into()
}

/// The part of more.rs that is a tool
fn more_part(tool: Tool) -> more::Part {
    match tool {
        Tool::Print => more::Part::Print,
        Tool::Transfer => more::Part::Transfer,
        Tool::Inside => more::Part::Inside,
        Tool::Battery => more::Part::Battery,
        Tool::Disks => more::Part::Disks,
        Tool::Look => more::Part::Look,
        Tool::Nvidia => more::Part::Nvidia,
        Tool::Fonts => more::Part::Fonts,
        Tool::Repair => more::Part::Repair,
        Tool::Advanced => more::Part::Advanced,
        _ => more::Part::Apps,
    }
}

impl Application for App {
    type Executor = executor::Default;
    type Flags = Option<Tool>;
    type Message = Message;
    const APP_ID: &'static str = "io.github.celenn_os.Tools";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, first: Option<Tool>) -> (Self, Task<Message>) {
        let (overview, overview_task) = overview::Page::new();
        let (updates, updates_task) = updates_page::Page::new();
        let (maintenance, maintenance_task) = maintenance::Page::new();
        let (more, more_task) = more::Page::new();
        let (help, help_task) = help::Page::new();
        // (opened on Web apps: its sites' icons are fetched now)
        let mut webapps = webapps::Page::new();
        let webapps_task = if first == Some(Tool::WebApps) {
            webapps.opened()
        } else {
            Task::none()
        };
        let mut app = App {
            core,
            tool: first,
            overview,
            updates,
            maintenance,
            more,
            help,
            webapps,
            toasts: Toasts::new(Message::CloseToast),
            cards: Vec::new(),
            kept: overview::kept_tiles(),
        };
        let title = match app.core.main_window_id() {
            Some(id) => app.set_window_title(tr("Celenn OS Tools").to_owned(), id),
            None => Task::none(),
        };
        (
            app,
            Task::batch([
                title,
                overview_task.map(|action| action.map(Message::Overview)),
                updates_task.map(|action| action.map(Message::Updates)),
                maintenance_task.map(|action| action.map(Message::Maintenance)),
                more_task.map(|action| action.map(Message::More)),
                help_task.map(|action| action.map(Message::Help)),
                webapps_task.map(|action| action.map(Message::WebApps)),
            ]),
        )
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.keep_tiles();
        task
    }

    /// What did not work, until it is answered; else a tool's own dialog
    /// (Web apps' question, the question before a change, Change computers
    /// taking a settings file back)
    fn dialog(&self) -> Option<Element<'_, Message>> {
        if let Some(card) = self.cards.first() {
            return Some(card.dialog(Message::Card));
        }
        // (Web apps: the question before one is removed)
        if self.tool == Some(Tool::WebApps)
            && let Some(dialog) = self.webapps.dialog()
        {
            return Some(dialog.map(Message::WebApps));
        }
        self.more.dialog().map(|dialog| dialog.map(Message::More))
    }

    /// Escape closes the dialog of what did not work, or takes a question
    /// back (Web apps', a tool's before a change)
    fn on_escape(&mut self) -> Task<Message> {
        if !self.cards.is_empty() {
            self.cards.remove(0);
            Task::none()
        } else if self.tool == Some(Tool::WebApps) {
            self.handle(Message::WebApps(webapps::Message::Keep))
        } else if self.more.asks() {
            self.handle(Message::More(more::Message::Cancel))
        } else {
            Task::none()
        }
    }

    fn subscription(&self) -> cosmic::iced::Subscription<Message> {
        let shown = match self.tool {
            Some(Tool::Update) => Some(updates_page::Part::Main),
            Some(Tool::Advanced) => Some(updates_page::Part::Advanced),
            _ => None,
        };
        self.updates.subscription(shown).map(Message::Updates)
    }

    fn view(&self) -> Element<'_, Message> {
        let page = match self.tool {
            Some(tool) => self.tool_page(tool),
            None => {
                let tiles: Vec<(Tool, Summary)> = GROUPS
                    .iter()
                    .flat_map(|(_, tools)| tools.iter())
                    .map(|&tool| (tool, self.tile(tool)))
                    .collect();
                let (body, footer) = self.overview.view(&tiles);
                frame(
                    body.map(Message::Overview),
                    footer.map(Message::Overview),
                    WIDE,
                )
            }
        };
        widget::toaster(&self.toasts, page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use failure::{Cause, Failure};

    fn failure() -> Failure {
        Failure {
            cause: Cause::Other,
            details: "exit status: 1".to_owned(),
        }
    }

    /// What a screen hands to the window after a message: once, with the
    /// words of what was asked
    fn handed<M>(failed: Option<Failed<M>>, again: Option<Failed<M>>, title: &str) -> M {
        let failed = failed.unwrap_or_else(|| panic!("{title}: nothing for the window"));
        assert_eq!(failed.title, title);
        assert!(again.is_none(), "{title}: handed twice");
        failed.retry
    }

    /// Whatever does not work on a screen reaches the window, which shows it
    /// in its dialog (App::handle): never a toast, never nothing. Each with
    /// the message that tries the same thing again.
    #[test]
    fn every_screen_hands_what_did_not_work_to_the_window() {
        // Take care: a clean-up
        let (mut page, _) = maintenance::Page::new();
        page.take_failed();
        let done = maintenance::Message::Done(maintenance::Busy::Cleaning, Some(Err(failure())));
        let _ = page.update(done);
        let retry = handed(page.take_failed(), page.take_failed(), tr("Clean up"));
        assert!(matches!(retry, maintenance::Message::CleanUp));

        // Update: a check, and the list of older versions
        let (mut page, _) = updates_page::Page::new();
        let done = updates_page::Message::Done(updates_page::Job::Check, Some(Err(failure())));
        let _ = page.update(done);
        let retry = handed(page.take_failed(), page.take_failed(), tr("Check now"));
        assert!(matches!(retry, updates_page::Message::CheckNow));
        let _ = page.update(updates_page::Message::Older(Err("timed out".to_owned())));
        let retry = handed(
            page.take_failed(),
            page.take_failed(),
            tr("An older version"),
        );
        assert!(matches!(retry, updates_page::Message::ShowOlder));

        // The tools of the other screens: a change asked with a password,
        // a list of apps, the computer's name, the settings saved, the
        // disks opened at startup
        let (mut page, _) = more::Page::new();
        let _ = page.update(more::Message::Done(more::Job::Nvidia, Some(Err(failure()))));
        let retry = handed(
            page.take_failed(),
            page.take_failed(),
            tr("NVIDIA graphics card"),
        );
        assert!(matches!(retry, more::Message::Run(more::Job::Nvidia)));
        let _ = page.update(more::Message::ListDone(0, Some(Err(failure()))));
        let title = tr(apps::CATEGORIES[0].title);
        let retry = handed(page.take_failed(), page.take_failed(), title);
        assert!(matches!(retry, more::Message::ListApply(0)));
        let done = more::NameMessage::Done(Some(Err(failure())));
        let _ = page.update(more::Message::Name(done));
        let retry = handed(page.take_failed(), page.take_failed(), tr("Name"));
        assert!(matches!(
            retry,
            more::Message::Name(more::NameMessage::Save)
        ));
        let saved = more::TransferMessage::Saved(Err("backup.json: denied".to_owned()));
        let _ = page.update(more::Message::Transfer(saved));
        let retry = handed(
            page.take_failed(),
            page.take_failed(),
            tr("Save my settings"),
        );
        assert!(matches!(
            retry,
            more::Message::Transfer(more::TransferMessage::Save)
        ));
        let done = more::DisksMessage::Done(Some(Err(failure())));
        let _ = page.update(more::Message::Disks(done));
        let retry = handed(page.take_failed(), page.take_failed(), "");
        assert!(matches!(
            retry,
            more::Message::Disks(more::DisksMessage::Again)
        ));

        // Web apps: a site that could not be added
        let mut page = webapps::Page::new();
        let url = "https://example.org/".to_owned();
        let _ = page.update(webapps::Message::Added(None, url.clone(), Err(failure())));
        let title = fill(tr("Add {}"), "example.org");
        let retry = handed(page.take_failed(), page.take_failed(), &title);
        assert!(matches!(retry, webapps::Message::Add(None, again) if again == url));

        // A program started from a button that did not open (failure::launch
        // answers with the screen's Failed message): the toolbox, Help
        let (mut page, _) = overview::Page::new();
        let failed = Failed::new("Open Backups", failure(), overview::Message::Docs);
        let _ = page.update(overview::Message::Failed(Box::new(failed)));
        handed(page.take_failed(), page.take_failed(), "Open Backups");
        let (mut page, _) = help::Page::new();
        let failed = Failed::new("Ask a question", failure(), help::Message::Questions);
        let _ = page.update(help::Message::Failed(Box::new(failed)));
        handed(page.take_failed(), page.take_failed(), "Ask a question");
    }

    /// A change that cannot be undone in one click asks first, in a dialog
    /// over the window (nothing opens under its row, which pushed the rows
    /// after it down); Cancel, or Escape, takes the question back
    #[test]
    fn asks_before_a_change_in_a_dialog() {
        let (mut page, _) = more::Page::new();
        assert!(page.dialog().is_none());
        for job in [
            more::Job::Nvidia,
            more::Job::Firmware,
            more::Job::Fonts(true),
            more::Job::ResetConfig,
        ] {
            let _ = page.update(more::Message::Ask(job));
            assert!(page.asks(), "{job:?} does not ask");
            assert!(page.dialog().is_some(), "{job:?} has no dialog");
            let _ = page.update(more::Message::Cancel);
            assert!(!page.asks());
            assert!(page.dialog().is_none());
        }
    }
}
