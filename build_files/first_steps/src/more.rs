// Tools of Celenn OS Tools (tools.rs) that turn `ujust` commands into
// buttons. Each button runs the matching command (`ujust <recipe>`, without
// a terminal: the recipes then skip their questions), so the terminal and
// the window do exactly the same thing. Each part is one tool:
//
//   Print       the printers added, Print Settings and Document Scanner
//               (COSMIC Settings has no printer page)
//   Inside      the computer's name, to change (more_name.rs), and what
//               it is made of (hardware.rs)
//   Battery     the battery charge limit (toggle-battery-limit)
//   Disks       the other disks to open at every startup (more_disks.rs,
//               disks.rs)
//   Look        dark or light, the layout, the dock
//   Nvidia      the NVIDIA edition for NVIDIA graphics cards (the Updates
//               helper, as the first steps tour) and, with Secure Boot, its
//               driver key (Tools helper, as `ujust enroll-secure-boot-key`)
//   Fonts       Microsoft fonts
//   Apps        the kinds of apps of the first steps tour, as tiles that
//               open a list to tick (apps.rs)
//   Transfer    settings and apps taken to another computer
//               (more_transfer.rs, transfer.rs)
//   Repair      the Celenn OS look back, every COSMIC setting back to the
//               defaults
//   Advanced    restarting into the firmware settings (reboot-to-bios),
//               virtual machines, the FlatPark app source
//
// Changes that cannot be undone in one click (restart, reset, the NVIDIA
// edition, a license) ask first, in a dialog over the window (a question in
// the row pushed the rows after it down). A change that does not
// work, or a program that does not start, is handed to the window, which
// shows its card in a dialog (failure.rs, tools.rs).

use crate::apps::{self, CATEGORIES, DEVELOPMENT, PASSWORDS};
use crate::common::{Summary, ToastAsk, fill, label, open_title, spawn, state_icon};
use crate::devtools::{self, ToolKind};
use crate::failure::{self, Failed, Outcome};
use crate::hardware::Boot;
use crate::i18n::tr;
use cosmic::app::Task;
use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, settings, text};
use cosmic::{Element, cosmic_theme, theme};
use std::collections::BTreeSet;
use std::path::Path;
use std::process::{Command, Stdio};

#[path = "more_transfer.rs"]
mod transfer_view;
pub use transfer_view::TransferMessage;
#[path = "more_disks.rs"]
mod disks_view;
pub use disks_view::DisksMessage;
#[path = "more_name.rs"]
mod name_view;
pub use name_view::{NameMessage, TEXTS as NAME_TEXTS};
// The tools' pages (Inside, Battery, NVIDIA, Advanced, Apps, Look, Repair)
#[path = "more_views.rs"]
mod views;

const UPDATES_HELPER: &str = "/usr/libexec/celenn-updates-helper";
const TOOLS_HELPER: &str = "/usr/libexec/celenn-tools-helper";
const FONTS_LICENSE: &str = "https://corefonts.sourceforge.net/eula.htm";
const VMS: &str = "org.virt_manager.virt-manager";
const SCANNER: &str = "org.gnome.SimpleScan";
/// Change computers: files to the other computer over Wi-Fi (a first-boot app)
const LOCALSEND: &str = "org.localsend.localsend_app";

pub const TEXTS: &[&str] = &[
    // The Install apps tool
    "Ready in one click. In each list, the apps most used on Linux are already ticked.",
    apps::KEPT_NOTE,
    // Common
    "Install",
    "Remove",
    "Cancel",
    "Working…",
    // Computer
    "Settings",
    "Printers and scanners",
    "No printer added yet. Recent printers on the network or plugged in by USB show up by themselves in the print window.",
    "{} (default)",
    "Printers",
    "Scan",
    "Model",
    "Virtual machine ({})",
    "Unknown",
    "Processor and memory",
    "{} cores",
    "{} GB of memory",
    "Graphics card",
    "{}. The open driver built into Linux works with it: nothing to install.",
    "Startup",
    "UEFI, Secure Boot on",
    "UEFI, Secure Boot off",
    "UEFI",
    "Legacy BIOS",
    "No battery on this computer: nothing to set.",
    "This computer starts in legacy BIOS mode. To open its settings, press the key shown when it powers on, often F2, F10 or Del.",
    "Battery charge limit",
    "Charging stops at 80 %: the battery lasts longer when the laptop stays plugged in.",
    "NVIDIA graphics card",
    "Use the NVIDIA edition of Celenn OS, with NVIDIA's own driver, for games and graphics apps.",
    "You use the NVIDIA edition, with NVIDIA's own driver.",
    "Use it",
    "The NVIDIA edition is downloaded now and starts at the next restart. With Secure Boot on, a blue screen asks for the password celennos once.",
    "Switch",
    "The NVIDIA edition starts at the next restart.",
    "Secure Boot does not let NVIDIA's driver load yet. Allow it once: at the next restart, a blue screen asks for the password celennos.",
    "Allow",
    "At the next restart, a blue screen asks for the password celennos: choose Enroll MOK, Continue, Yes, type celennos, then Reboot. The keyboard may be in QWERTY.",
    "Firmware settings (BIOS/UEFI)",
    "Restart into the computer's own settings: boot order, virtualization, Secure Boot…",
    "Restart",
    "The computer restarts now. Save your work first.",
    "Restart now",
    // Extra software
    "Microsoft fonts",
    "Arial, Times New Roman, Verdana… for documents made on Windows.",
    "Installed. Restart open apps to see them.",
    "Microsoft's license applies to these fonts.",
    "Read it",
    "Accept and install",
    "Virtual machines",
    "virt-manager, to run Windows or another Linux in a window.",
    "FlatPark",
    "More apps in COSMIC Store, from outside Flathub. Less checked.",
    "Tick the ones you want, untick the ones to remove.",
    "Apply",
    "Back to the list",
    // Appearance
    "Dark theme",
    "Light text on dark backgrounds. Off: the light theme.",
    "Light theme",
    "Undo",
    "Layout",
    "Panel and dock: like the Mac. One bar at the bottom: like Windows.",
    "Panel and dock",
    "Bar at the bottom",
    "Panel and dock always visible",
    "Off: they hide when a window covers them.",
    "The panel and dock hide when a window covers them.",
    "Open {}",
    "Document Scanner",
    "More in Settings",
    "Accent color, wallpaper, panel, dock, fonts…",
    "Open",
    "The Celenn OS look",
    "Back to the Celenn OS colors, dark theme, icons, fonts and wallpaper. Panel, dock, keyboard and shortcuts stay.",
    "Restore",
    "All COSMIC settings",
    "Back to the Celenn OS defaults, for every setting. A copy of the current ones is kept.",
    "Reset",
    "Every COSMIC setting goes back to the defaults. A copy is kept in your settings folder.",
    "Log out and back in to finish.",
    "Save",
    "No printer added yet.",
    "Charging stops at 80 %.",
    "Off: charges to 100 %.",
    "None opens at startup yet.",
    "Its driver waits for your OK.",
    "NVIDIA's own driver.",
    "The open Linux driver.",
];

/// The parts of these pages, each one tool (tools.rs)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Print,
    Inside,
    Battery,
    Disks,
    Look,
    Nvidia,
    Fonts,
    Apps,
    Transfer,
    Repair,
    Advanced,
}

/// What the rows show: read in the background, again after each change
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The computer's name (more_name.rs)
    name: String,
    /// The printers added (CUPS), the default one first
    printers: Vec<Printer>,
    /// The internal data disks (disks.rs)
    disks: Vec<crate::disks::Disk>,
    /// Document Scanner is installed
    scanner: bool,
    /// LocalSend is installed
    localsend: bool,
    /// None: no laptop battery whose charge can be limited
    battery_limit: Option<bool>,
    /// None: no NVIDIA graphics card. Some(true): the NVIDIA edition runs
    nvidia: Option<bool>,
    /// The NVIDIA edition with Secure Boot on: its driver key, when it is
    /// not enrolled yet
    driver_key: Option<DriverKey>,
    efi: bool,
    fonts: bool,
    vms: bool,
    flatpark: bool,
    dark: bool,
    bottom_bar: bool,
    /// The top bar and the dock always visible
    bars_visible: bool,
    /// The apps of each category installed (numbers of Category::tools())
    installed: Vec<BTreeSet<usize>>,
    brew: bool,
}

/// The tools whose tile depends on the computer, known before the first
/// frame from quick reads, so that the toolbox shows the right tiles from
/// the start: a tile that goes (or comes) once the state is read moves the
/// tiles after it, and the size of them all. The state, once read, has the
/// last word.
#[derive(Clone, Copy, Debug, Default)]
struct Present {
    /// A laptop battery whose charge can be limited
    battery: bool,
    /// Other disks (lsblk: a few milliseconds)
    disks: bool,
    nvidia: bool,
}

impl Present {
    fn read() -> Self {
        Present {
            battery: battery_limit_possible(Path::new("/sys/class/power_supply")),
            disks: !crate::disks::read().is_empty(),
            nvidia: crate::edition::nvidia().is_some(),
        }
    }
}

/// What `ujust toggle-battery-limit` finds through UPower, read from sysfs
/// at once: a battery of the computer itself (a mouse's or a headset's has
/// the "Device" scope) whose driver can stop the charge
fn battery_limit_possible(power_supply: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(power_supply) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let dir = entry.path();
        let read = |name: &str| {
            std::fs::read_to_string(dir.join(name))
                .map(|value| value.trim().to_owned())
                .unwrap_or_default()
        };
        read("type") == "Battery"
            && read("scope") != "Device"
            && dir.join("charge_control_end_threshold").exists()
    })
}

/// A printer added to CUPS: its name for people, and whether it is the
/// default one
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printer {
    name: String,
    default: bool,
}

/// The printers in `LC_ALL=C lpstat -l -p -d`: each "printer QUEUE ..."
/// line, its "Description:" (the name people gave it, else the queue's
/// name), and the "system default destination:" line. The default first.
fn parse_printers(lpstat: &str) -> Vec<Printer> {
    let mut queues: Vec<(String, String)> = Vec::new();
    let mut default = None;
    for line in lpstat.lines() {
        if let Some(rest) = line.strip_prefix("printer ") {
            if let Some(queue) = rest.split_whitespace().next() {
                queues.push((queue.to_owned(), queue.replace('_', " ")));
            }
        } else if let Some(description) = line.trim().strip_prefix("Description:") {
            let description = description.trim();
            if let (Some(last), false) = (queues.last_mut(), description.is_empty()) {
                last.1 = description.to_owned();
            }
        } else if let Some(queue) = line.strip_prefix("system default destination:") {
            default = Some(queue.trim().to_owned());
        }
    }
    let mut printers: Vec<Printer> = queues
        .into_iter()
        .map(|(queue, name)| Printer {
            default: default.as_deref() == Some(queue.as_str()),
            name,
        })
        .collect();
    printers.sort_by_key(|printer| !printer.default);
    printers
}

fn printers() -> Vec<Printer> {
    Command::new("lpstat")
        .args(["-l", "-p", "-d"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|output| parse_printers(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

/// The key that signs NVIDIA's driver, when Secure Boot does not know it yet
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DriverKey {
    Missing,
    /// Queued: the firmware asks for it at the next restart
    Queued,
}

/// Every change a button makes
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    BatteryLimit(bool),
    Nvidia,
    DriverKey,
    Firmware,
    Fonts(bool),
    Vms(bool),
    FlatPark(bool),
    Dark(bool),
    ResetTheme,
    ResetConfig,
}

impl Job {
    /// The program that does it, and its arguments
    fn command(self) -> (&'static str, Vec<&'static str>) {
        let ujust = |args: &[&'static str]| ("ujust", args.to_vec());
        let on_off = |on: bool| if on { "on" } else { "off" };
        match self {
            Job::BatteryLimit(on) => ujust(&["toggle-battery-limit", on_off(on)]),
            Job::Nvidia => ("pkexec", vec![UPDATES_HELPER, "edition", "nvidia"]),
            Job::DriverKey => ("pkexec", vec![TOOLS_HELPER, "driver-key"]),
            Job::Firmware => ("systemctl", vec!["reboot", "--firmware-setup"]),
            Job::Fonts(true) => ujust(&["install-microsoft-fonts", "yes"]),
            Job::Fonts(false) => ujust(&["remove-microsoft-fonts"]),
            Job::Vms(true) => ujust(&["install-vms"]),
            Job::Vms(false) => ujust(&["remove-vms"]),
            Job::FlatPark(on) => ujust(&["toggle-flatpark", on_off(on)]),
            Job::Dark(true) => ujust(&["toggle-dark-mode", "dark"]),
            Job::Dark(false) => ujust(&["toggle-dark-mode", "light"]),
            Job::ResetTheme => ujust(&["reset-cosmic-theme", "yes"]),
            Job::ResetConfig => ujust(&["reset-cosmic-config", "yes"]),
        }
    }

    /// The title of its row, for the card when it does not work
    fn title(self) -> &'static str {
        match self {
            Job::BatteryLimit(_) => "Battery charge limit",
            Job::Nvidia | Job::DriverKey => "NVIDIA graphics card",
            Job::Firmware => "Firmware settings (BIOS/UEFI)",
            Job::Fonts(_) => "Microsoft fonts",
            Job::Vms(_) => "Virtual machines",
            Job::FlatPark(_) => "FlatPark",
            Job::Dark(_) => "Dark theme",
            Job::ResetTheme => "The Celenn OS look",
            Job::ResetConfig => "All COSMIC settings",
        }
    }

    /// Asked first, in a dialog over the window: what happens
    fn question(self) -> Option<&'static str> {
        match self {
            Job::Nvidia => Some(
                "The NVIDIA edition is downloaded now and starts at the next restart. With Secure Boot on, a blue screen asks for the password celennos once.",
            ),
            Job::Firmware => Some("The computer restarts now. Save your work first."),
            Job::Fonts(true) => Some("Microsoft's license applies to these fonts."),
            Job::ResetConfig => Some(
                "Every COSMIC setting goes back to the defaults. A copy is kept in your settings folder.",
            ),
            _ => None,
        }
    }

    /// The button that confirms the question
    fn confirm(self) -> &'static str {
        match self {
            Job::Nvidia => "Switch",
            Job::Firmware => "Restart now",
            Job::Fonts(true) => "Accept and install",
            _ => "Reset",
        }
    }

    /// Said when it worked (the rows show the rest)
    fn done(self) -> Option<&'static str> {
        match self {
            Job::Nvidia => Some("The NVIDIA edition starts at the next restart."),
            Job::Fonts(true) => Some("Installed. Restart open apps to see them."),
            Job::ResetConfig => Some("Log out and back in to finish."),
            Job::ResetTheme => Some("Log out and back in to finish."),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Message {
    State(State),
    /// A button: asks first when the change needs it
    Ask(Job),
    Cancel,
    Run(Job),
    Done(Job, Outcome),
    OpenSettings,
    /// Print Settings (system-config-printer): add or set up a printer
    OpenPrinters,
    /// Document Scanner
    OpenScanner,
    /// One bar at the bottom (true), or the top bar and the dock
    Layout(bool),
    /// The top bar and the dock always visible (true), or hidden when a
    /// window covers them
    BarsVisible(bool),
    FontsLicense,
    /// Open a category's list of apps (a number of CATEGORIES), or go back
    /// to the tiles (None)
    ListOpen(Option<usize>),
    /// The web apps tile: opens the Web apps tool (the window does, tools.rs)
    WebApps,
    Tick(usize, usize, bool),
    ListApply(usize),
    ListDone(usize, Outcome),
    /// A program a button starts did not start
    Failed(Box<Failed<Message>>),
    /// A toast for the window to show (tools.rs); its button (Undo, Show)
    /// sends its message back here
    Toast(ToastAsk<Message>),
    /// Change computers (more_transfer.rs)
    Transfer(TransferMessage),
    /// Other disks (more_disks.rs)
    Disks(DisksMessage),
    /// The computer's name (more_name.rs)
    Name(NameMessage),
}

pub struct Page {
    state: Option<State>,
    /// The tiles to show until the state is read
    present: Present,
    busy: Option<Job>,
    asking: Option<Job>,
    /// The category whose list is shown in place of the tiles, the apps
    /// ticked in each list, the list being applied
    open: Option<usize>,
    /// A list to open once the state is read (screenshot test)
    preview_list: Option<usize>,
    chosen: Vec<BTreeSet<usize>>,
    applying: Option<usize>,
    /// What did not work, until the window takes it for its dialog
    /// (tools.rs)
    failed: Option<Failed<Message>>,
    /// Change computers: the settings file being saved, the dialog that
    /// takes one back and the file it shows
    saving: bool,
    restore: Option<transfer_view::Step>,
    restored: Option<(crate::transfer::Restore, BTreeSet<crate::transfer::Group>)>,
    /// Other disks: the switches and what Apply said
    disks: disks_view::DisksView,
    /// The computer's name: its field while it is open
    name: name_view::NameView,
}

fn output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}

/// Printers and scanners: the printers added, and buttons to Print Settings
/// and Document Scanner (COSMIC Settings has no printer page)
fn printers_row<'a>(state: &State) -> Element<'a, Message> {
    let caption = if state.printers.is_empty() {
        tr("No printer added yet. Recent printers on the network or plugged in by USB show up by themselves in the print window.").to_owned()
    } else {
        state
            .printers
            .iter()
            .map(|printer| {
                if printer.default {
                    fill(tr("{} (default)"), &printer.name)
                } else {
                    printer.name.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut buttons = widget::row::with_capacity(2)
        .spacing(theme::spacing().space_xxs)
        .push(widget::button::standard(tr("Printers")).on_press(Message::OpenPrinters));
    if state.scanner {
        buttons = buttons.push(widget::button::standard(tr("Scan")).on_press(Message::OpenScanner));
    }
    settings::item_row(vec![
        state_icon("printer-symbolic", false),
        label(tr("Printers and scanners"), caption),
        buttons.into(),
    ])
    .spacing(theme::spacing().space_s)
    .into()
}

/// A row that only tells: its symbol, its title, what was found
fn info_row<'a>(icon: &'static str, title: &'static str, value: String) -> Element<'a, Message> {
    settings::item_row(vec![state_icon(icon, false), label(tr(title), value)])
        .spacing(theme::spacing().space_s)
        .into()
}

/// With Secure Boot on, whether the key that signs NVIDIA's driver is
/// enrolled (mokutil reads the firmware's lists, no root needed)
fn driver_key() -> Option<DriverKey> {
    const KEY: &str = "/etc/pki/akmods/certs/akmods-ublue.der";
    if !Path::new(KEY).exists()
        || !output("mokutil", &["--sb-state"]).contains("SecureBoot enabled")
    {
        return None;
    }
    if output("mokutil", &["--test-key", KEY]).contains("already enrolled") {
        return None;
    }
    // Queued for the next restart: listed among the keys to enroll
    let queued = Command::new("mokutil")
        .args(["--list-new"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    Some(if queued {
        DriverKey::Queued
    } else {
        DriverKey::Missing
    })
}

/// The COSMIC dark theme setting: the person's, else the system default
fn dark() -> bool {
    let key = "cosmic/com.system76.CosmicTheme.Mode/v1/is_dark";
    let config = crate::system::xdg("XDG_CONFIG_HOME", ".config");
    std::fs::read_to_string(config.join(key))
        .or_else(|_| std::fs::read_to_string(Path::new("/usr/share").join(key)))
        .map_or(true, |value| value.trim() == "true")
}

pub fn read_state() -> State {
    // What the computer is made of, read once (lspci...): here, in the
    // background, before the toolbox's tile and What's inside need it
    crate::hardware::hardware();
    // `ujust toggle-battery-limit status` says whether the limit is on, or
    // why there is none
    let battery = output("ujust", &["toggle-battery-limit", "status"]);
    let battery_limit = if battery.contains("Battery limit on") {
        Some(true)
    } else if battery.contains("Battery limit off") {
        Some(false)
    } else {
        None
    };
    let apps = output(
        "flatpak",
        &["list", "--system", "--app", "--columns=application"],
    );
    let has = |id: &str| apps.lines().any(|line| line.trim() == id);
    let data = crate::system::xdg("XDG_DATA_HOME", ".local/share");
    let nvidia = crate::edition::nvidia();
    State {
        name: name_view::read(),
        printers: printers(),
        disks: crate::disks::read(),
        scanner: has(SCANNER),
        localsend: has(LOCALSEND),
        battery_limit,
        nvidia,
        driver_key: if nvidia == Some(true) {
            driver_key()
        } else {
            None
        },
        efi: Path::new("/sys/firmware/efi").exists(),
        fonts: data.join("fonts/microsoft-core-fonts").is_dir(),
        vms: has(VMS),
        flatpark: output("flatpak", &["remotes", "--user", "--columns=name"])
            .lines()
            .any(|line| line.trim() == "flatpark"),
        dark: dark(),
        bottom_bar: crate::layout::bottom_bar(),
        bars_visible: crate::layout::bars_always_visible(),
        installed: CATEGORIES
            .iter()
            .enumerate()
            .map(|(n, category)| {
                let mut installed = if n == DEVELOPMENT {
                    devtools::brew_installed()
                } else {
                    BTreeSet::new()
                };
                installed.extend(category.tools().enumerate().filter_map(
                    |(i, tool)| match tool.kind {
                        ToolKind::Flatpak(app) if has(app) => Some(i),
                        _ => None,
                    },
                ));
                installed
            })
            .collect(),
        brew: Path::new(devtools::BREW).exists(),
    }
}

fn refresh() -> Task<Message> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(read_state)
                .await
                .unwrap_or_default()
        },
        |state| cosmic::Action::App(Message::State(state)),
    )
}

impl Page {
    pub fn new() -> (Self, Task<Message>) {
        let page = Page {
            state: None,
            present: Present::read(),
            busy: None,
            asking: None,
            open: None,
            chosen: vec![BTreeSet::new(); CATEGORIES.len()],
            applying: None,
            failed: None,
            preview_list: crate::common::preview("developer-tools").then_some(DEVELOPMENT),
            saving: false,
            restore: None,
            restored: None,
            disks: Default::default(),
            // The field open with a name typed (screenshot test)
            name: if crate::common::preview("rename") {
                name_view::NameView::preview("Léa's laptop")
            } else {
                Default::default()
            },
        };
        // `celenn-tools --restore` (the tour's "Bring your things"):
        // the file chooser at once
        let restore = if std::env::args().any(|arg| arg == "--restore") {
            Task::done(cosmic::Action::App(Message::Transfer(
                TransferMessage::Open,
            )))
        } else {
            Task::none()
        };
        (page, Task::batch([refresh(), restore]))
    }

    /// A change of the desktop's look, said with a button to take it back
    fn undo_toast(&mut self, message: &'static str, undo: Message) -> Task<Message> {
        crate::common::toast(
            tr(message).to_owned(),
            Some((tr("Undo").to_owned(), undo)),
            Message::Toast,
        )
    }

    fn toast(&mut self, message: &'static str) -> Task<Message> {
        crate::common::toast(tr(message).to_owned(), None, Message::Toast)
    }

    /// Starts a program for a button: a card when it does not start
    fn launch(
        &self,
        program: &str,
        args: &[&str],
        title: impl Into<String>,
        retry: Message,
    ) -> Task<Message> {
        failure::launch(program, args, title, retry, Message::Failed)
    }

    /// What did not work, for the window's dialog (tools.rs)
    pub fn take_failed(&mut self) -> Option<Failed<Message>> {
        self.failed.take()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::State(state) => {
                self.disks_reread(&state.disks);
                self.state = Some(state);
                if let Some(list) = self.preview_list.take() {
                    return self.update(Message::ListOpen(Some(list)));
                }
            }
            Message::Ask(job) => {
                if job.question().is_some() {
                    self.asking = Some(job);
                } else {
                    return self.update(Message::Run(job));
                }
            }
            Message::Cancel => self.asking = None,
            Message::Run(job) => {
                self.asking = None;
                self.busy = Some(job);
                // The switch and the theme show the change at once
                if let (Job::Dark(on), Some(state)) = (job, self.state.as_mut()) {
                    state.dark = on;
                }
                let (program, args) = job.command();
                let args = args.into_iter().map(str::to_owned).collect();
                return Task::perform(failure::run(program, args, None), move |result| {
                    cosmic::Action::App(Message::Done(job, result))
                });
            }
            Message::Done(job, result) => {
                self.busy = None;
                let toast = match result {
                    None => Task::none(),
                    Some(Err(failure)) => {
                        self.failed =
                            Some(Failed::new(tr(job.title()), failure, Message::Run(job)));
                        Task::none()
                    }
                    Some(Ok(())) => match (job, job.done()) {
                        (Job::Dark(on), _) => self.undo_toast(
                            if on { "Dark theme" } else { "Light theme" },
                            Message::Run(Job::Dark(!on)),
                        ),
                        (_, Some(text)) => self.toast(text),
                        (_, None) => Task::none(),
                    },
                };
                return Task::batch([toast, refresh()]);
            }
            Message::OpenSettings => {
                return self.launch(
                    "cosmic-settings",
                    &["appearance"],
                    open_title(tr("Settings")),
                    Message::OpenSettings,
                );
            }
            Message::OpenPrinters => {
                return self.launch(
                    "system-config-printer",
                    &[],
                    open_title(tr("Printers")),
                    Message::OpenPrinters,
                );
            }
            Message::OpenScanner => {
                return self.launch(
                    "flatpak",
                    &["run", SCANNER],
                    open_title(tr("Document Scanner")),
                    Message::OpenScanner,
                );
            }
            Message::Layout(bottom) => {
                let name = if bottom {
                    "Bar at the bottom"
                } else {
                    "Panel and dock"
                };
                if let Err(error) = crate::layout::set_bottom_bar(bottom) {
                    self.failed = Some(Failed::new(
                        tr(name),
                        failure::local(&error),
                        Message::Layout(bottom),
                    ));
                    return Task::none();
                }
                if let Some(state) = &mut self.state {
                    state.bottom_bar = bottom;
                }
                return self.undo_toast(name, Message::Layout(!bottom));
            }
            Message::BarsVisible(visible) => {
                if let Err(error) = crate::layout::set_bars_always_visible(visible) {
                    self.failed = Some(Failed::new(
                        tr("Panel and dock always visible"),
                        failure::local(&error),
                        Message::BarsVisible(visible),
                    ));
                    return Task::none();
                }
                if let Some(state) = &mut self.state {
                    state.bars_visible = visible;
                }
                return self.undo_toast(
                    if visible {
                        "Panel and dock always visible"
                    } else {
                        "The panel and dock hide when a window covers them."
                    },
                    Message::BarsVisible(!visible),
                );
            }
            // The window shows them (tools.rs)
            Message::Toast(_) | Message::WebApps => {}
            Message::Failed(failed) => self.failed = Some(*failed),
            Message::FontsLicense => {
                return self.launch(
                    "xdg-open",
                    &[FONTS_LICENSE],
                    tr("Microsoft fonts"),
                    Message::FontsLicense,
                );
            }
            Message::ListOpen(open) => {
                self.open = open;
                if let (Some(n), Some(state)) = (open, &self.state) {
                    self.chosen[n] = state.installed[n].clone();
                    // Nothing installed yet (but what comes with Celenn
                    // OS): the recommended apps ticked
                    if apps::without_kept(&CATEGORIES[n], &self.chosen[n]).is_empty() {
                        self.chosen[n].extend(CATEGORIES[n].recommended());
                    }
                }
            }
            Message::Tick(list, i, on) => {
                let chosen = &mut self.chosen[list];
                if on {
                    chosen.insert(i);
                } else {
                    chosen.remove(&i);
                }
            }
            Message::ListApply(list) => {
                let Some(state) = &self.state else {
                    return Task::none();
                };
                let n = list;
                self.applying = Some(list);
                return Task::perform(
                    apply_list(list, state.installed[n].clone(), self.chosen[n].clone()),
                    move |result| cosmic::Action::App(Message::ListDone(list, result)),
                );
            }
            Message::ListDone(list, result) => {
                self.applying = None;
                let toast = match result {
                    None => Task::none(),
                    Some(Err(failure)) => {
                        self.failed = Some(Failed::new(
                            tr(CATEGORIES[list].title),
                            failure,
                            Message::ListApply(list),
                        ));
                        Task::none()
                    }
                    Some(Ok(())) => {
                        let n = list;
                        self.open = None;
                        // Bitwarden just installed: its Firefox extension
                        // too (devtools.rs)
                        if list == PASSWORDS
                            && let Some(state) = &self.state
                        {
                            let bitwarden = CATEGORIES[n].tools().position(|tool| {
                                tool.kind == ToolKind::Flatpak(devtools::BITWARDEN)
                            });
                            if bitwarden.is_some_and(|i| {
                                self.chosen[n].contains(&i) && !state.installed[n].contains(&i)
                            }) {
                                let command = devtools::BITWARDEN_EXTENSION;
                                spawn(command[0], &command[1..]);
                            }
                        }
                        self.toast(CATEGORIES[n].done)
                    }
                };
                return Task::batch([toast, refresh()]);
            }
            Message::Transfer(message) => return self.transfer_update(message),
            Message::Disks(message) => return self.disks_update(message),
            Message::Name(message) => return self.name_update(message),
        }
        Task::none()
    }

    /// The button of a row: a spinner while its change runs, else the
    /// button (disabled while another change runs)
    fn button<'a>(&self, job: Job, name: &'static str, suggested: bool) -> Element<'a, Message> {
        if self.busy == Some(job) {
            return widget::row::with_capacity(2)
                .spacing(theme::spacing().space_xxs)
                .align_y(Alignment::Center)
                .push(widget::progress_bar::indeterminate_circular().size(20.0))
                .push(text::body(tr("Working…")))
                .into();
        }
        let message = self.busy.is_none().then_some(Message::Ask(job));
        if suggested {
            widget::button::suggested(tr(name))
                .on_press_maybe(message)
                .into()
        } else {
            widget::button::standard(tr(name))
                .on_press_maybe(message)
                .into()
        }
    }

    /// Install or Remove, after what is there
    fn install<'a>(&self, installed: bool, job: fn(bool) -> Job) -> Element<'a, Message> {
        if installed {
            self.button(job(false), "Remove", false)
        } else {
            self.button(job(true), "Install", false)
        }
    }

    fn toggler<'a>(&self, on: bool, job: fn(bool) -> Job) -> Element<'a, Message> {
        let toggler = widget::toggler(on);
        if self.busy.is_none() {
            toggler.on_toggle(move |on| Message::Run(job(on))).into()
        } else {
            toggler.into()
        }
    }

    /// A row: its symbol, its text, its button. While its change waits for
    /// an answer, the question and Cancel / confirm under it
    fn row<'a>(
        &self,
        icon: &'static str,
        title: &'static str,
        caption: &'static str,
        control: Element<'a, Message>,
    ) -> Element<'a, Message> {
        settings::item_row(vec![
            state_icon(icon, false),
            label(tr(title), tr(caption).to_owned()),
            control,
        ])
        .spacing(theme::spacing().space_s)
        .into()
    }

    /// A change that cannot be undone in one click asks first, in a dialog
    /// over the window, named after its row (a question under the row
    /// pushed the rows after it down)
    fn question(&self) -> Option<Element<'_, Message>> {
        let job = self.asking?;
        let confirm = if job == Job::ResetConfig {
            // Settings lost (a copy kept): the warning style
            widget::button::destructive(tr(job.confirm()))
        } else {
            widget::button::suggested(tr(job.confirm()))
        };
        let mut dialog = widget::dialog()
            .title(tr(job.title()))
            .body(tr(job.question()?))
            .primary_action(confirm.on_press(Message::Run(job)))
            .secondary_action(widget::button::standard(tr("Cancel")).on_press(Message::Cancel));
        if job == Job::Fonts(true) {
            dialog = dialog.tertiary_action(
                widget::button::link(tr("Read it"))
                    .trailing_icon(true)
                    .on_press(Message::FontsLicense),
            );
        }
        Some(dialog.into())
    }

    /// The dialog over the window, if any: a question before a change, or
    /// Change computers taking a settings file back
    pub fn dialog(&self) -> Option<Element<'_, Message>> {
        self.question().or_else(|| self.restore_dialog())
    }

    /// A question waits for its answer (Escape takes it back, tools.rs)
    pub fn asks(&self) -> bool {
        self.asking.is_some()
    }

    /// One tool (tools.rs gives it its title and frame)
    pub fn view(&self, part: Part) -> Element<'_, Message> {
        let cosmic_theme::Spacing { space_s, .. } = theme::spacing();
        let content = widget::column::with_capacity(3)
            .spacing(space_s)
            .align_x(Alignment::Center);
        let Some(state) = &self.state else {
            return content.into();
        };
        fn section(row: Element<'_, Message>) -> Element<'_, Message> {
            settings::section().add(row).into()
        }
        content
            .push(match part {
                Part::Print => section(printers_row(state)),
                Part::Inside => self.inside(state),
                Part::Battery => section(self.battery(state)),
                Part::Disks => self.disks_list(&state.disks),
                Part::Look => self.look(state),
                Part::Nvidia => self.nvidia(state),
                Part::Fonts => section(self.row(
                    "font-x-generic-symbolic",
                    "Microsoft fonts",
                    "Arial, Times New Roman, Verdana… for documents made on Windows.",
                    self.install(state.fonts, Job::Fonts),
                )),
                Part::Apps => self.software(state),
                Part::Transfer => self.transfer(state),
                Part::Repair => self.repair(),
                Part::Advanced => self.advanced(state),
            })
            .into()
    }

    /// What the toolbox's tile says about a tool (tools.rs)
    pub fn summary(&self, part: Part) -> Summary {
        let Some(state) = &self.state else {
            let present = match part {
                Part::Battery => self.present.battery,
                Part::Disks => self.present.disks,
                Part::Nvidia => self.present.nvidia,
                _ => true,
            };
            return if present {
                Summary::Unknown
            } else {
                Summary::Hidden
            };
        };
        match part {
            Part::Print => match state.printers.iter().find(|printer| printer.default) {
                _ if state.printers.is_empty() => {
                    Summary::Says(tr("No printer added yet.").to_owned())
                }
                Some(printer) => Summary::Says(printer.name.clone()),
                None => Summary::Says(state.printers[0].name.clone()),
            },
            Part::Inside => {
                let hw = crate::hardware::hardware();
                let model = match (&hw.virtual_machine, hw.model.is_empty()) {
                    (Some(hypervisor), _) => fill(tr("Virtual machine ({})"), hypervisor),
                    (None, false) => hw.model.clone(),
                    (None, true) => tr("Unknown").to_owned(),
                };
                if hw.memory_gb > 0 {
                    // Memory first: a long model name is cut at the end
                    Summary::Says(format!(
                        "{}, {model}",
                        fill(tr("{} GB of memory"), &hw.memory_gb.to_string())
                    ))
                } else {
                    Summary::Says(model)
                }
            }
            Part::Battery => match state.battery_limit {
                None => Summary::Hidden,
                Some(true) => Summary::Says(tr("Charging stops at 80 %.").to_owned()),
                Some(false) => Summary::Says(tr("Off: charges to 100 %.").to_owned()),
            },
            Part::Disks => {
                if state.disks.is_empty() {
                    Summary::Hidden
                } else if state.disks.iter().any(crate::disks::Disk::problem) {
                    Summary::Warns(crate::disks::summary(&state.disks))
                } else if state.disks.iter().any(crate::disks::Disk::at_startup) {
                    Summary::Says(crate::disks::summary(&state.disks))
                } else {
                    Summary::Says(tr("None opens at startup yet.").to_owned())
                }
            }
            Part::Look => Summary::Says(
                tr(if state.dark {
                    "Dark theme"
                } else {
                    "Light theme"
                })
                .to_owned(),
            ),
            Part::Nvidia => match (state.nvidia, state.driver_key) {
                (None, _) => Summary::Hidden,
                (Some(true), Some(DriverKey::Missing)) => {
                    Summary::Warns(tr("Its driver waits for your OK.").to_owned())
                }
                (Some(true), _) => Summary::Says(tr("NVIDIA's own driver.").to_owned()),
                (Some(false), _) => Summary::Says(tr("The open Linux driver.").to_owned()),
            },
            Part::Fonts => Summary::Says(
                tr(if state.fonts {
                    "Installed."
                } else {
                    "Arial, Times New Roman, Verdana…"
                })
                .to_owned(),
            ),
            Part::Apps => Summary::Says(tr("Office, games, school…").to_owned()),
            Part::Transfer => Summary::Says(tr("Settings, apps and files").to_owned()),
            Part::Repair | Part::Advanced => Summary::Unknown,
        }
    }

    /// Whether the state was read (the toolbox's line waits for it)
    pub fn is_read(&self) -> bool {
        self.state.is_some()
    }

    /// The tool opened (tools.rs): lists show what is installed now, the
    /// name its Rename button
    pub fn opened(&mut self, part: Part) -> Task<Message> {
        match part {
            Part::Disks => self.update(Message::Disks(DisksMessage::Open)),
            Part::Apps => self.update(Message::ListOpen(None)),
            Part::Inside => self.update(Message::Name(NameMessage::Cancel)),
            _ => Task::none(),
        }
    }
}

/// Installs the apps ticked and removes the ones unticked, as the first
/// steps tour installs developer tools (devtools.rs): Homebrew for the user,
/// Flathub for everyone. None: the password prompt was dismissed; the
/// last failure otherwise
pub(crate) async fn apply_list(
    list: usize,
    installed: BTreeSet<usize>,
    chosen: BTreeSet<usize>,
) -> Outcome {
    let (mut formulas, mut casks, mut apps) = (Vec::new(), Vec::new(), Vec::new());
    let (mut old_formulas, mut old_casks, mut old_apps) = (Vec::new(), Vec::new(), Vec::new());
    for (i, tool) in CATEGORIES[list].tools().enumerate() {
        let add = chosen.contains(&i) && !installed.contains(&i);
        // (what comes with Celenn OS stays: its box cannot be unticked)
        let remove = !chosen.contains(&i) && installed.contains(&i) && !apps::kept(tool);
        if !add && !remove {
            continue;
        }
        match tool.kind {
            ToolKind::Formula(names) if add => formulas.extend(names),
            ToolKind::Formula(names) => old_formulas.push(names[0]),
            ToolKind::Cask(name, tap) if add => casks.push(devtools::cask_name(name, tap)),
            ToolKind::Cask(name, tap) => old_casks.push(devtools::cask_name(name, tap)),
            ToolKind::Flatpak(app) if add => apps.push(app.to_owned()),
            ToolKind::Flatpak(app) => old_apps.push(app.to_owned()),
        }
    }
    let mut result = Ok(());
    if (!formulas.is_empty() || !casks.is_empty())
        && let Err(error) = devtools::brew_install(formulas, casks).await
    {
        result = Err(failure::failure(&error));
    }
    if (!old_formulas.is_empty() || !old_casks.is_empty())
        && let Err(error) = devtools::brew_remove(old_formulas, old_casks).await
    {
        result = Err(failure::failure(&error));
    }
    for (verb, apps) in [("install", apps), ("uninstall", old_apps)] {
        if apps.is_empty() {
            continue;
        }
        let mut args: Vec<String> = [verb, "--system", "--noninteractive", "-y"]
            .map(str::to_owned)
            .to_vec();
        if verb == "install" {
            args.push("flathub".to_owned());
        }
        args.extend(apps);
        match failure::run("flatpak", args, None).await {
            Some(Ok(())) => {}
            Some(Err(failure)) => result = Err(failure),
            None => return None,
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The battery tile from sysfs: the computer's battery with a charge
    /// threshold, not a mouse's, not one without
    #[test]
    fn battery_limit_from_sysfs() {
        let root = std::env::temp_dir().join(format!("celenn-power-{}", std::process::id()));
        let supply = |name: &str, files: &[(&str, &str)]| {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for (file, value) in files {
                std::fs::write(dir.join(file), format!("{value}\n")).unwrap();
            }
        };
        supply("AC", &[("type", "Mains")]);
        supply(
            "hidpp_battery_0",
            &[("type", "Battery"), ("scope", "Device")],
        );
        supply("BAT0", &[("type", "Battery")]);
        assert!(!battery_limit_possible(&root));
        supply("hidpp_battery_0", &[("charge_control_end_threshold", "80")]);
        assert!(!battery_limit_possible(&root));
        supply("BAT0", &[("charge_control_end_threshold", "100")]);
        assert!(battery_limit_possible(&root));
        assert!(!battery_limit_possible(&root.join("missing")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn printers() {
        assert!(parse_printers("").is_empty());
        assert!(parse_printers("no system default destination\n").is_empty());
        let lpstat = "printer Brother_HL_L2350DW is idle.  enabled since Wed 25 Nov 2026\n\
            \tForm mounts:\n\
            \tDescription: Brother HL-L2350DW\n\
            \tLocation: Office\n\
            printer HP_LaserJet_M110w is idle.  enabled since Wed 25 Nov 2026\n\
            \tDescription: HP LaserJet M110w\n\
            printer Label is idle.  enabled since Wed 25 Nov 2026\n\
            \tDescription:\n\
            system default destination: HP_LaserJet_M110w\n";
        assert_eq!(
            parse_printers(lpstat),
            vec![
                Printer {
                    name: "HP LaserJet M110w".into(),
                    default: true
                },
                Printer {
                    name: "Brother HL-L2350DW".into(),
                    default: false
                },
                Printer {
                    name: "Label".into(),
                    default: false
                },
            ]
        );
    }
}
