// Parental controls: the applications a parent can allow or block for a
// child account ("Applications validated by a parent"), shared by the app
// (the list to tick), the agent (hides blocked apps from the child's
// launcher) and the service (stops blocked apps and downloaded programs).
//
// An application is a launcher (.desktop file) of the system or of a system
// Flatpak, named by its id (the file name without ".desktop").

// (Each program uses its part)
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Where the launchers of installed applications are, in order of precedence
pub const APP_DIRS: &[&str] = &[
    "/var/lib/flatpak/exports/share/applications",
    "/usr/local/share/applications",
    "/usr/share/applications",
];

/// Launchers never listed: the parental controls themselves (the child asks
/// for more time with them)
const NEVER_LISTED: &[&str] = &[
    "io.github.celenn_os.ParentalControls",
    "io.github.celenn_os.ParentalControls.MoreTime",
    "io.github.celenn_os.ParentalControlsAgent",
];

/// Categories left unticked when a parent turns the option on (the rest of
/// the applications installed then are ticked)
const NOT_TICKED_FIRST: &[&str] = &["TerminalEmulator", "System", "Development", "Network"];
/// ... except these (a browser is in "Network")
const TICKED_FIRST: &[&str] = &["WebBrowser", "Office", "Education", "Graphics", "Game"];

/// Where a child must not run programs from: whatever it can write to
/// (downloads, AppImages, programs it copied or built)
pub const WRITABLE_DIRS: &[&str] = &[
    "/home/",
    "/var/home/",
    "/tmp/",
    "/var/tmp/",
    "/dev/shm/",
    "/run/user/",
    "/run/media/",
    "/media/",
    "/mnt/",
    "/var/mnt/",
];

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    /// Launcher id: org.mozilla.firefox, com.system76.CosmicTerm...
    pub id: String,
    /// Name in the system's language
    pub name: String,
    /// Description, in the system's language (may be empty)
    pub comment: String,
    pub icon: String,
    /// The Flatpak app id, for a Flatpak
    pub flatpak: Option<String>,
    /// The program it starts (full path), for an app of the system
    pub program: Option<PathBuf>,
    pub categories: Vec<String>,
}

impl App {
    /// Whether a window's Wayland app id is this application's: its
    /// launcher id (org.mozilla.firefox), its Flatpak id, or its program's
    /// name (steam), whatever the case
    pub fn matches(&self, app_id: &str) -> bool {
        let app_id = app_id.to_lowercase();
        let id = self.id.to_lowercase();
        id == app_id
            || id.rsplit('.').next() == Some(app_id.as_str())
            || self
                .flatpak
                .as_deref()
                .is_some_and(|f| f.eq_ignore_ascii_case(&app_id))
            || self
                .program
                .as_deref()
                .and_then(|p| p.file_name())
                .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(&app_id))
    }

    /// Ticked by default when a parent turns the option on, or for a new
    /// child account
    pub fn ticked_first(&self) -> bool {
        let has = |list: &[&str]| self.categories.iter().any(|c| list.contains(&c.as_str()));
        has(TICKED_FIRST) || !has(NOT_TICKED_FIRST)
    }

    /// A terminal: the commands typed in it run whatever the rules of the
    /// applications (a parent is warned before ticking one)
    pub fn is_terminal(&self) -> bool {
        self.categories.iter().any(|c| c == "TerminalEmulator")
    }
}

/// The value of a key of the [Desktop Entry] group, in the language asked
/// (fr_CH, then fr, then no language)
fn entry_value(entries: &BTreeMap<String, String>, key: &str, lang: &str) -> Option<String> {
    let base = lang.split(['.', '@']).next().unwrap_or("");
    let short = base.split('_').next().unwrap_or("");
    [
        format!("{key}[{base}]"),
        format!("{key}[{short}]"),
        key.to_owned(),
    ]
    .iter()
    .filter(|k| !k.contains("[]"))
    .find_map(|k| entries.get(k).cloned())
}

/// The [Desktop Entry] group of a launcher
fn read_entry(path: &Path) -> Option<BTreeMap<String, String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut entries = BTreeMap::new();
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            entries
                .entry(key.trim().to_owned())
                .or_insert_with(|| value.trim().to_owned());
        }
    }
    Some(entries)
}

/// The program a launcher's Exec line starts, as a full path
fn program(exec: &str) -> Option<PathBuf> {
    let mut words = exec.split_whitespace().filter(|w| !w.contains('='));
    let mut first = words.next()?.trim_matches('"');
    if first.ends_with("/env") || first == "env" {
        first = words.next()?.trim_matches('"');
    }
    let path = if first.starts_with('/') {
        PathBuf::from(first)
    } else {
        ["/usr/bin", "/usr/sbin", "/usr/local/bin"]
            .iter()
            .map(|dir| Path::new(dir).join(first))
            .find(|p| p.exists())?
    };
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}

/// The applications a parent can allow or block, by name
pub fn installed(lang: &str) -> Vec<App> {
    let dirs: Vec<PathBuf> = APP_DIRS.iter().map(PathBuf::from).collect();
    installed_in(&dirs, lang)
}

/// The applications of these launcher folders, by name (the first folder
/// with an id wins)
pub fn installed_in(dirs: &[PathBuf], lang: &str) -> Vec<App> {
    launchers_in(dirs, lang, false)
}

/// Every application launcher of the system, also those not in the
/// applications list (NoDisplay, the parental controls themselves): the
/// names and icons of the windows a child had in front
pub fn launchers(lang: &str) -> Vec<App> {
    let dirs: Vec<PathBuf> = APP_DIRS.iter().map(PathBuf::from).collect();
    launchers_in(&dirs, lang, true)
}

/// Whether a window's app id is one of the parental controls' own windows
/// (the child's "more time" request): not an application the child uses
pub fn is_own(app_id: &str) -> bool {
    NEVER_LISTED
        .iter()
        .any(|id| id.eq_ignore_ascii_case(app_id))
}

/// The launchers of these folders, by name (the first folder with an id
/// wins): those of the applications list, or `every` one
fn launchers_in(dirs: &[PathBuf], lang: &str, every: bool) -> Vec<App> {
    let mut apps: BTreeMap<String, App> = BTreeMap::new();
    for dir in dirs {
        let Ok(files) = std::fs::read_dir(dir) else {
            continue;
        };
        for file in files.flatten() {
            let path = file.path();
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".desktop"))
                .map(str::to_owned)
            else {
                continue;
            };
            if apps.contains_key(&id) || (!every && NEVER_LISTED.contains(&id.as_str())) {
                continue;
            }
            let Some(entries) = read_entry(&path) else {
                continue;
            };
            let yes = |key: &str| entries.get(key).is_some_and(|v| v == "true");
            let shown_in_cosmic = entries
                .get("OnlyShowIn")
                .is_none_or(|v| v.split(';').any(|d| d == "COSMIC"))
                && !entries
                    .get("NotShowIn")
                    .is_some_and(|v| v.split(';').any(|d| d == "COSMIC"));
            if entries.get("Type").map(String::as_str) != Some("Application")
                || yes("Hidden")
                || (!every && (yes("NoDisplay") || !shown_in_cosmic))
            {
                continue;
            }
            let Some(name) = entry_value(&entries, "Name", lang) else {
                continue;
            };
            let comment = entry_value(&entries, "Comment", lang)
                .or_else(|| entry_value(&entries, "GenericName", lang))
                .unwrap_or_default();
            let flatpak = entries.get("X-Flatpak").cloned();
            let program = match &flatpak {
                Some(_) => None,
                None => entries.get("Exec").and_then(|exec| program(exec)),
            };
            apps.insert(
                id.clone(),
                App {
                    id,
                    name,
                    comment,
                    icon: entries.get("Icon").cloned().unwrap_or_default(),
                    flatpak,
                    program,
                    categories: entries
                        .get("Categories")
                        .map(|c| {
                            c.split(';')
                                .filter(|c| !c.is_empty())
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                },
            );
        }
    }
    let mut apps: Vec<App> = apps.into_values().collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    apps
}

/// What a child whose applications are validated may run
#[derive(Debug, Default)]
pub struct Policy {
    /// Flatpak app ids of the allowed applications (any other Flatpak is
    /// stopped, even one installed later or for the child alone)
    flatpaks: BTreeSet<String>,
    /// Programs of the system of the applications not allowed (a program
    /// also started by an allowed application stays allowed)
    programs: BTreeSet<PathBuf>,
    /// Application names, by Flatpak app id and by program (for the child's
    /// message)
    names: BTreeMap<String, String>,
}

/// Why a process of a child is stopped
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stop {
    /// An application not allowed: its name
    App(String),
    /// A downloaded program: its file name (or its script's, or the file
    /// name of the program the system's loader was asked to run)
    Downloaded(String),
    /// An interpreter (Python, Perl, Node...) running code that is not a
    /// script of the system: typed in, read from its input, or a module: the
    /// interpreter's name
    Code(String),
}

impl Policy {
    pub fn new(apps: &[App], allowed: &BTreeSet<String>) -> Policy {
        let mut policy = Policy::default();
        let mut kept = BTreeSet::new();
        for app in apps {
            let ok = allowed.contains(&app.id);
            if let Some(id) = &app.flatpak {
                policy.names.insert(id.clone(), app.name.clone());
                if ok {
                    policy.flatpaks.insert(id.clone());
                }
            } else if let Some(program) = &app.program {
                policy
                    .names
                    .insert(program.to_string_lossy().into_owned(), app.name.clone());
                if ok {
                    kept.insert(program.clone());
                } else {
                    policy.programs.insert(program.clone());
                }
            }
        }
        // Never the programs every session needs, even if a launcher starts them
        for essential in ESSENTIAL {
            kept.insert(PathBuf::from(essential));
        }
        policy
            .programs
            .retain(|p| !kept.contains(p) && !ESSENTIAL_DIRS.iter().any(|d| p.starts_with(d)));
        policy
    }

    /// Whether a process must stop. `place` tells where a file one of its
    /// arguments names is, as the process sees it (see [`Process::place`]).
    pub fn check(&self, process: &Process, place: &dyn Fn(&str) -> Place) -> Option<Stop> {
        // A Flatpak's processes (games of Steam included, whatever their
        // files) go with the Flatpak
        if let Some(id) = flatpak_of(&process.cgroup) {
            if self.flatpaks.contains(&id) {
                return None;
            }
            return Some(Stop::App(self.names.get(&id).cloned().unwrap_or(id)));
        }
        let exe = process.exe.as_deref()?;
        // In a folder the child can write to, or a file of its own wherever
        // it is: the programs of a container (Toolbox, Distrobox, Podman)
        // look like the system's (/usr/bin/...) but are the child's files
        if is_downloaded(exe) || process.exe_owner.is_some_and(|owner| owner != 0) {
            return Some(Stop::Downloaded(file_name(exe)));
        }
        if self.programs.contains(exe) {
            let key = exe.to_string_lossy().into_owned();
            return Some(Stop::App(self.names.get(&key).cloned().unwrap_or(key)));
        }
        // What an interpreter or the system's loader runs
        let kind = interpreter(exe)?;
        match (kind, script(exe, &process.args)) {
            (_, Script::File(file)) => match place(file) {
                Place::Theirs => Some(Stop::Downloaded(file_name(Path::new(file)))),
                Place::System => None,
                // Not a file: a class name (Java), a module of its own
                Place::Missing if kind == Interpreter::Code => Some(Stop::Code(file_name(exe))),
                Place::Missing => None,
            },
            // Code typed in, read from the input, a module (which Python
            // also looks for in the current folder), or an interactive
            // interpreter
            (Interpreter::Code, _) => Some(Stop::Code(file_name(exe))),
            // A shell's own commands: each program they start is checked
            (Interpreter::Shell | Interpreter::Loader, _) => None,
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Where a file named on a command line is, as its process sees it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In a folder the child can write to, or a file of its own
    Theirs,
    /// A file of the system (root's, elsewhere)
    System,
    /// No such file
    Missing,
}

/// The programs that run other code
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpreter {
    /// A shell: its scripts from the child's folders are stopped, not its
    /// own commands (every session needs it, xdg-open is a script)
    Shell,
    /// Python, Perl, Node...: only the system's own scripts run
    Code,
    /// The system's loader (ld-linux), which can start a program that is
    /// not executable, or not where the kernel would look
    Loader,
}

const SHELLS: &[&str] = &[
    "sh", "bash", "dash", "ash", "zsh", "ksh", "mksh", "fish", "tcsh", "csh",
];
const CODE: &[&str] = &[
    "python", "perl", "ruby", "node", "nodejs", "lua", "luajit", "php", "tclsh", "wish", "java",
    "gjs", "guile", "julia", "Rscript",
];

/// A program's file name without its version (python3.14, perl5.40.2 and
/// lua5.4 are python, perl and lua)
fn base_name(program: &Path) -> Option<&str> {
    let name = program.file_name()?.to_str()?;
    Some(name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'))
}

/// The kind of interpreter a program is, by its file name
pub fn interpreter(program: &Path) -> Option<Interpreter> {
    let name = program.file_name()?.to_str()?;
    if name.starts_with("ld-linux")
        || (name.starts_with("ld-") && name.contains(".so"))
        || name == "ld.so"
    {
        return Some(Interpreter::Loader);
    }
    let base = base_name(program)?;
    if SHELLS.contains(&base) {
        Some(Interpreter::Shell)
    } else if CODE.contains(&base) {
        Some(Interpreter::Code)
    } else {
        None
    }
}

/// What an interpreter's command line runs
#[derive(Debug, PartialEq, Eq)]
pub enum Script<'a> {
    /// A file (a script, a Java archive, the loader's program)
    File(&'a str),
    /// Code given on the command line (-c, -e), or a module (-m)
    Inline,
    /// Its input, or nothing: an interactive interpreter
    Input,
}

/// How an interpreter reads its options, enough to find its script
struct Options {
    /// Followed by a value (the next argument)
    with_value: &'static [&'static str],
    /// Followed by code, or a module: alone (node -e), or as a letter in a
    /// group of short options (bash -ec, python3 -Sc)
    inline: &'static [&'static str],
    inline_letters: &'static [char],
    /// Followed by the file it runs
    file: &'static [&'static str],
}

fn options(kind: Interpreter, base: &str) -> Options {
    let none = Options {
        with_value: &[],
        inline: &[],
        inline_letters: &[],
        file: &[],
    };
    match (kind, base) {
        (Interpreter::Shell, _) => Options {
            with_value: &["-o", "+o", "-O", "+O", "--rcfile", "--init-file"],
            inline_letters: &['c'],
            ..none
        },
        (Interpreter::Loader, _) => Options {
            with_value: &[
                "--library-path",
                "--inhibit-rpath",
                "--audit",
                "--preload",
                "--argv0",
                "--glibc-hwcaps-prepend",
                "--glibc-hwcaps-mask",
            ],
            ..none
        },
        (_, "python") => Options {
            with_value: &["-X", "-W", "-Q", "--check-hash-based-pycs"],
            inline_letters: &['c', 'm'],
            ..none
        },
        (_, "perl") => Options {
            inline_letters: &['e', 'E'],
            ..none
        },
        (_, "ruby") => Options {
            with_value: &["-I", "-r", "-C"],
            inline_letters: &['e'],
            ..none
        },
        (_, "node" | "nodejs") => Options {
            with_value: &[
                "-r",
                "--require",
                "--import",
                "--loader",
                "-C",
                "--conditions",
            ],
            inline: &["-e", "--eval", "-p", "--print"],
            ..none
        },
        (_, "lua" | "luajit") => Options {
            with_value: &["-l"],
            inline_letters: &['e'],
            ..none
        },
        (_, "php") => Options {
            with_value: &["-c", "-d", "-z"],
            inline: &["-r", "-B", "-R", "-E"],
            file: &["-f"],
            ..none
        },
        (_, "java") => Options {
            with_value: &[
                "-cp",
                "-classpath",
                "--class-path",
                "-p",
                "--module-path",
                "--add-modules",
            ],
            inline: &["-m", "--module"],
            file: &["-jar"],
            ..none
        },
        (_, "gjs") => Options {
            with_value: &[
                "-I",
                "--include-path",
                "--coverage-prefix",
                "--coverage-output",
            ],
            inline: &["-c", "--command"],
            file: &["-m", "--module"],
            ..none
        },
        (_, "guile") => Options {
            with_value: &["-L", "-C", "-x", "-l", "-e"],
            inline: &["-c"],
            file: &["-s"],
            ..none
        },
        (_, "julia" | "Rscript") => Options {
            inline: &["-e", "--eval", "-E", "--print"],
            ..none
        },
        _ => none,
    }
}

/// The script an interpreter runs, from its command line (the program's
/// own name first): its first argument that is not an option
pub fn script<'a>(program: &Path, args: &'a [String]) -> Script<'a> {
    let Some(kind) = interpreter(program) else {
        return Script::Input;
    };
    let options = options(kind, base_name(program).unwrap_or_default());
    let mut words = args.iter().skip(1).map(String::as_str);
    while let Some(word) = words.next() {
        if word == "--" || options.file.contains(&word) {
            return words.next().map_or(Script::Input, Script::File);
        }
        if word == "-" || (kind == Interpreter::Shell && word == "-s") {
            return Script::Input;
        }
        if options.inline.contains(&word) {
            return Script::Inline;
        }
        if options.with_value.contains(&word) {
            words.next();
            continue;
        }
        if let Some(letters) = word.strip_prefix('-').or_else(|| word.strip_prefix('+')) {
            // (a long option, --version, is not a group of letters)
            if !letters.starts_with('-')
                && letters.chars().any(|c| options.inline_letters.contains(&c))
            {
                return Script::Inline;
            }
            continue;
        }
        return Script::File(word);
    }
    Script::Input
}

/// Programs never stopped: what every session needs, even if a launcher
/// starts them
const ESSENTIAL: &[&str] = &[
    "/usr/bin/bash",
    "/usr/bin/sh",
    "/usr/bin/env",
    "/usr/bin/flatpak",
    "/usr/bin/xdg-open",
    "/usr/bin/bwrap",
];
/// ... nor the session's own (COSMIC's settings, panel, files' helpers)
const ESSENTIAL_DIRS: &[&str] = &["/usr/libexec/"];

/// A process of a child account, read from /proc
#[derive(Debug, Default)]
pub struct Process {
    pub pid: u32,
    /// Its program, as the process sees it (in its own mount namespace)
    pub exe: Option<PathBuf>,
    /// The owner of its program's file
    pub exe_owner: Option<u32>,
    pub cgroup: String,
    /// Its command line, its program's name first
    pub args: Vec<String>,
}

impl Process {
    /// A process of that account, if it is one
    pub fn read(pid: u32, uid: u32) -> Option<Process> {
        use std::os::unix::fs::MetadataExt;
        let dir = PathBuf::from(format!("/proc/{pid}"));
        if std::fs::metadata(&dir).ok()?.uid() != uid {
            return None;
        }
        let exe = std::fs::read_link(dir.join("exe")).ok().map(|exe| {
            // A program removed or replaced while running
            let text = exe.to_string_lossy();
            match text.strip_suffix(" (deleted)") {
                Some(path) => PathBuf::from(path),
                None => exe,
            }
        });
        // (through the link: the file itself, in the process's own mount
        // namespace)
        let exe_owner = std::fs::metadata(dir.join("exe")).ok().map(|m| m.uid());
        let cgroup = std::fs::read_to_string(dir.join("cgroup")).unwrap_or_default();
        let args = std::fs::read(dir.join("cmdline"))
            .map(|bytes| {
                bytes
                    .split(|b| *b == 0)
                    .filter(|arg| !arg.is_empty())
                    .map(|arg| String::from_utf8_lossy(arg).into_owned())
                    .collect()
            })
            .unwrap_or_default();
        Some(Process {
            pid,
            exe,
            exe_owner,
            cgroup,
            args,
        })
    }

    /// Where a file one of its arguments names is, as the process sees it
    /// (relative to its current folder, in its own mount namespace)
    pub fn place(&self, file: &str) -> Place {
        use std::os::unix::fs::MetadataExt;
        let dir = PathBuf::from(format!("/proc/{}", self.pid));
        let (seen, real) = match file.strip_prefix('/') {
            Some(inside) => (PathBuf::from(file), dir.join("root").join(inside)),
            None => match std::fs::read_link(dir.join("cwd")) {
                Ok(cwd) => (cwd.join(file), dir.join("cwd").join(file)),
                Err(_) => return Place::Missing,
            },
        };
        if is_downloaded(&seen) {
            return Place::Theirs;
        }
        match std::fs::metadata(real) {
            Ok(metadata) if metadata.uid() != 0 => Place::Theirs,
            Ok(_) => Place::System,
            Err(_) => Place::Missing,
        }
    }
}

/// The processes of an account
pub fn processes(uid: u32) -> Vec<Process> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| Process::read(entry.file_name().to_str()?.parse().ok()?, uid))
        .collect()
}

/// The line that marks the launchers hiding an application from a child
const MARK: &str = "X-Celenn-Parental=true";
/// The same line, written before the project was renamed
const MARK_BEFORE_RENAME: &str = "X-CosmicBlue-Parental=true";

/// Hides from a child's launcher the applications not allowed (None: all
/// shown), with launchers of the same id in its own applications
/// (~/.local/share/applications), which take precedence
pub fn hide(dir: &Path, apps: &[App], allowed: Option<&BTreeSet<String>>) {
    let hidden: BTreeSet<&str> = match allowed {
        Some(allowed) => apps
            .iter()
            .filter(|app| !allowed.contains(&app.id))
            .map(|app| app.id.as_str())
            .collect(),
        None => BTreeSet::new(),
    };
    // Ours no longer needed
    if let Ok(files) = std::fs::read_dir(dir) {
        for file in files.flatten() {
            let path = file.path();
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".desktop"))
            else {
                continue;
            };
            if !hidden.contains(id) && is_ours(&path) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    if hidden.is_empty() {
        return;
    }
    let _ = std::fs::create_dir_all(dir);
    for app in apps.iter().filter(|app| hidden.contains(app.id.as_str())) {
        let path = dir.join(format!("{}.desktop", app.id));
        // The child's own launcher of that id is left as it is (the
        // service stops the application anyway)
        if path.exists() {
            continue;
        }
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName={}\nHidden=true\n{MARK}\n",
            app.name
        );
        if let Err(error) = std::fs::write(&path, entry) {
            eprintln!("{}: {error}", path.display());
        }
    }
}

fn is_ours(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| {
        text.lines()
            .any(|line| matches!(line.trim(), MARK | MARK_BEFORE_RENAME))
    })
}

/// True for a program a child must not run: one in a place it can write to
pub fn is_downloaded(program: &Path) -> bool {
    let path = program.to_string_lossy();
    WRITABLE_DIRS.iter().any(|dir| path.starts_with(dir))
}

/// The Flatpak app id of a process, from its control group
/// (".../app-flatpak-org.example.App-1234.scope")
pub fn flatpak_of(cgroup: &str) -> Option<String> {
    let scope = cgroup.lines().find_map(|line| {
        line.rsplit('/')
            .find(|part| part.starts_with("app-flatpak-") && part.ends_with(".scope"))
    })?;
    let rest = scope.strip_prefix("app-flatpak-")?.strip_suffix(".scope")?;
    let (id, number) = rest.rsplit_once('-')?;
    number
        .chars()
        .all(|c| c.is_ascii_digit())
        .then(|| id.replace("\\x2d", "-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatpak_scope() {
        assert_eq!(
            flatpak_of(
                "0::/user.slice/user-1001.slice/user@1001.service/app.slice/app-flatpak-com.discordapp.Discord-12345.scope\n"
            ),
            Some("com.discordapp.Discord".to_owned())
        );
        assert_eq!(
            flatpak_of(
                "0::/user.slice/user-1001.slice/user@1001.service/app.slice/app-flatpak-org.foo\\x2dbar.App-7.scope"
            ),
            Some("org.foo-bar.App".to_owned())
        );
        assert_eq!(
            flatpak_of("0::/user.slice/user-1001.slice/session-3.scope"),
            None
        );
    }

    #[test]
    fn launchers_not_listed() {
        let dir = std::env::temp_dir().join(format!("celenn-launchers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |id: &str, extra: &str| {
            std::fs::write(
                dir.join(format!("{id}.desktop")),
                format!("[Desktop Entry]\nType=Application\nName={id}\nName[fr]={id} fr\nExec=/usr/bin/{id}\n{extra}"),
            )
            .unwrap();
        };
        write("org.example.Shown", "");
        write("org.example.Quiet", "NoDisplay=true\n");
        write("org.example.Gone", "Hidden=true\n");
        write("io.github.celenn_os.ParentalControls", "");
        let ids = |apps: Vec<App>| apps.into_iter().map(|a| a.id).collect::<Vec<_>>();
        let dirs = [dir.clone()];
        assert_eq!(
            ids(installed_in(&dirs, "fr_FR.UTF-8")),
            ["org.example.Shown"]
        );
        let every = launchers_in(&dirs, "fr_FR.UTF-8", true);
        std::fs::remove_dir_all(&dir).unwrap();
        // Named in the language, the deleted one (Hidden) left out
        assert_eq!(
            every.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(),
            [
                "io.github.celenn_os.ParentalControls fr",
                "org.example.Quiet fr",
                "org.example.Shown fr"
            ]
        );
        assert!(is_own("io.github.celenn_os.ParentalControls"));
        assert!(!is_own("org.example.Shown"));
    }

    fn app(id: &str, flatpak: Option<&str>, program: Option<&str>) -> App {
        App {
            id: id.to_owned(),
            name: id.to_uppercase(),
            comment: String::new(),
            icon: String::new(),
            flatpak: flatpak.map(str::to_owned),
            program: program.map(PathBuf::from),
            categories: Vec::new(),
        }
    }

    fn process(exe: Option<&str>, owner: u32, cgroup: &str, args: &[&str]) -> Process {
        Process {
            pid: 1,
            exe: exe.map(PathBuf::from),
            exe_owner: exe.map(|_| owner),
            cgroup: cgroup.to_owned(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    /// Files as the tests see them: the child's under /var/home, the
    /// system's under /usr, nothing else
    fn place(file: &str) -> Place {
        if file.starts_with("/var/home/") || !file.starts_with('/') {
            Place::Theirs
        } else if file.starts_with("/usr/") {
            Place::System
        } else {
            Place::Missing
        }
    }

    #[test]
    fn policy() {
        let apps = [
            app("firefox", Some("org.mozilla.firefox"), None),
            app("discord", Some("com.discordapp.Discord"), None),
            app("term", None, Some("/usr/bin/cosmic-term")),
            app("files", None, Some("/usr/bin/cosmic-files")),
            app("shell", None, Some("/usr/bin/bash")),
        ];
        let allowed: BTreeSet<String> =
            ["firefox", "files"].iter().map(|s| s.to_string()).collect();
        let policy = Policy::new(&apps, &allowed);
        let scope = |id: &str| {
            format!(
                "0::/user.slice/user-1001.slice/user@1001.service/app.slice/app-flatpak-{id}-42.scope\n"
            )
        };
        let session = "0::/user.slice/user-1001.slice/session-3.scope\n";
        let check = |exe: Option<&str>, owner: u32, cgroup: &str, args: &[&str]| {
            policy.check(&process(exe, owner, cgroup, args), &place)
        };
        assert_eq!(
            check(
                Some("/app/lib/firefox/firefox"),
                0,
                &scope("org.mozilla.firefox"),
                &[]
            ),
            None
        );
        assert_eq!(
            check(
                Some("/app/discord/Discord"),
                0,
                &scope("com.discordapp.Discord"),
                &[]
            ),
            Some(Stop::App("DISCORD".to_owned()))
        );
        // Not in the list (installed later, or for the child alone)
        assert_eq!(
            check(None, 0, &scope("org.torproject.torbrowser-launcher"), &[]),
            Some(Stop::App("org.torproject.torbrowser-launcher".to_owned()))
        );
        // A game of an allowed Flatpak, in the child's files, and a script
        // inside an allowed Flatpak
        assert_eq!(
            check(
                Some("/var/home/lea/.var/app/org.mozilla.firefox/x"),
                1001,
                &scope("org.mozilla.firefox"),
                &[]
            ),
            None
        );
        assert_eq!(
            check(
                Some("/usr/bin/python3"),
                0,
                &scope("org.mozilla.firefox"),
                &["python3", "-c", "1"]
            ),
            None
        );
        assert_eq!(
            check(Some("/usr/bin/cosmic-term"), 0, session, &[]),
            Some(Stop::App("TERM".to_owned()))
        );
        assert_eq!(check(Some("/usr/bin/cosmic-files"), 0, session, &[]), None);
        assert_eq!(check(Some("/usr/bin/bash"), 0, session, &["bash"]), None);
        assert_eq!(
            check(
                Some("/var/home/lea/Downloads/tor-browser/Browser/firefox"),
                1001,
                session,
                &[]
            ),
            Some(Stop::Downloaded("firefox".to_owned()))
        );
        assert_eq!(check(None, 0, session, &[]), None);
        // A program of a container: a path of the system, a file of the child
        assert_eq!(
            check(Some("/usr/bin/torbrowser"), 1001, session, &["torbrowser"]),
            Some(Stop::Downloaded("torbrowser".to_owned()))
        );
        assert_eq!(
            check(Some("/usr/bin/bash"), 524288, session, &["bash"]),
            Some(Stop::Downloaded("bash".to_owned()))
        );
    }

    #[test]
    fn scripts() {
        let policy = Policy::default();
        let session = "0::/user.slice/user-1001.slice/session-3.scope\n";
        let check =
            |exe: &str, args: &[&str]| policy.check(&process(Some(exe), 0, session, args), &place);
        let downloaded = |name: &str| Some(Stop::Downloaded(name.to_owned()));
        let code = |name: &str| Some(Stop::Code(name.to_owned()));
        // Scripts of the child: as an argument, or started at once (the
        // kernel gives the script to its interpreter)
        assert_eq!(
            check(
                "/usr/bin/python3.14",
                &["python3", "/var/home/lea/Downloads/jeu.py"]
            ),
            downloaded("jeu.py")
        );
        assert_eq!(
            check("/usr/bin/bash", &["/bin/bash", "./jeu.sh"]),
            downloaded("jeu.sh")
        );
        assert_eq!(
            check(
                "/usr/bin/bash",
                &["bash", "-e", "-o", "pipefail", "/var/home/lea/x.sh"]
            ),
            downloaded("x.sh")
        );
        assert_eq!(
            check("/usr/bin/perl", &["perl", "-w", "/var/home/lea/x.pl"]),
            downloaded("x.pl")
        );
        assert_eq!(
            check(
                "/usr/bin/node",
                &["node", "--require", "/usr/lib/x.js", "/var/home/lea/x.js"]
            ),
            downloaded("x.js")
        );
        assert_eq!(
            check(
                "/usr/bin/java",
                &["java", "-jar", "/var/home/lea/Minecraft.jar"]
            ),
            downloaded("Minecraft.jar")
        );
        // The system's loader starting a downloaded program
        assert_eq!(
            check(
                "/usr/lib64/ld-linux-x86-64.so.2",
                &["/lib64/ld-linux-x86-64.so.2", "/var/home/lea/Downloads/jeu"]
            ),
            downloaded("jeu")
        );
        assert_eq!(
            check(
                "/usr/lib64/ld-linux-x86-64.so.2",
                &[
                    "ld.so",
                    "--library-path",
                    "/var/home/lea/lib",
                    "/usr/bin/true"
                ]
            ),
            None
        );
        // Scripts of the system run, whatever their options (Fedora's
        // shebangs: -sP, -Es)
        assert_eq!(
            check(
                "/usr/bin/python3",
                &[
                    "/usr/bin/python3",
                    "-sP",
                    "/usr/bin/input-remapper-control",
                    "--command",
                    "autoload"
                ]
            ),
            None
        );
        assert_eq!(
            check(
                "/usr/bin/python3",
                &["/usr/bin/python3", "-Es", "/usr/bin/firewall-config"]
            ),
            None
        );
        assert_eq!(
            check("/usr/bin/python3", &["python3", "-I", "/usr/lib/x.py"]),
            None
        );
        assert_eq!(
            check(
                "/usr/bin/sh",
                &["sh", "/usr/bin/xdg-open", "https://example.com"]
            ),
            None
        );
        // A shell's own commands, and an interactive shell
        assert_eq!(
            check(
                "/usr/bin/bash",
                &["bash", "-c", "python3 /var/home/lea/x.py"]
            ),
            None
        );
        assert_eq!(check("/usr/bin/bash", &["bash", "-ec", "true"]), None);
        assert_eq!(check("/usr/bin/bash", &["-bash"]), None);
        assert_eq!(
            check("/usr/bin/bash", &["bash", "-s", "/var/home/lea/x"]),
            None
        );
        // Code that is not a script of the system
        assert_eq!(check("/usr/bin/python3", &["python3"]), code("python3"));
        assert_eq!(
            check("/usr/bin/python3", &["python3", "-c", "import os"]),
            code("python3")
        );
        assert_eq!(
            check("/usr/bin/python3", &["python3", "-Sc", "import os"]),
            code("python3")
        );
        assert_eq!(
            check("/usr/bin/python3", &["python3", "-m", "game"]),
            code("python3")
        );
        assert_eq!(
            check("/usr/bin/python3", &["python3", "-"]),
            code("python3")
        );
        assert_eq!(
            check("/usr/bin/perl", &["perl", "-e", "print 1"]),
            code("perl")
        );
        assert_eq!(check("/usr/bin/node", &["node", "-e", "1"]), code("node"));
        // (a class of its own; here, a name is a file of the child)
        assert!(check("/usr/bin/java", &["java", "-cp", "/var/home/lea", "Game"]).is_some());
        assert_eq!(
            check("/usr/bin/python3", &["python3", "/nonexistent/x.py"]),
            code("python3")
        );
        // Not an interpreter
        assert_eq!(
            check(
                "/usr/bin/cosmic-files",
                &["cosmic-files", "/var/home/lea/x.py"]
            ),
            None
        );
    }

    #[test]
    fn interpreters() {
        let kind = |p: &str| interpreter(Path::new(p));
        assert_eq!(kind("/usr/bin/python3.14"), Some(Interpreter::Code));
        assert_eq!(kind("/usr/bin/perl5.40.2"), Some(Interpreter::Code));
        assert_eq!(kind("/usr/bin/lua5.4"), Some(Interpreter::Code));
        assert_eq!(
            kind("/usr/lib/jvm/java-21/bin/java"),
            Some(Interpreter::Code)
        );
        assert_eq!(kind("/usr/bin/bash"), Some(Interpreter::Shell));
        assert_eq!(kind("/usr/bin/sh"), Some(Interpreter::Shell));
        assert_eq!(
            kind("/usr/lib64/ld-linux-x86-64.so.2"),
            Some(Interpreter::Loader)
        );
        assert_eq!(
            kind("/usr/lib/ld-linux-aarch64.so.1"),
            Some(Interpreter::Loader)
        );
        assert_eq!(kind("/usr/bin/cosmic-term"), None);
        assert_eq!(kind("/usr/bin/pythonista"), None);
        assert_eq!(kind("/usr/bin/shotwell"), None);
    }

    #[test]
    fn hidden_launchers() {
        let dir = std::env::temp_dir().join(format!("parental-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mine.desktop"), "[Desktop Entry]\nName=Mine\n").unwrap();
        let apps = [
            app("a", None, None),
            app("b", None, None),
            app("mine", None, None),
        ];
        let allowed: BTreeSet<String> = ["a".to_owned()].into();
        hide(&dir, &apps, Some(&allowed));
        assert!(!dir.join("a.desktop").exists());
        assert!(is_ours(&dir.join("b.desktop")));
        assert!(!is_ours(&dir.join("mine.desktop")));
        hide(&dir, &apps, None);
        assert!(!dir.join("b.desktop").exists());
        assert!(dir.join("mine.desktop").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn downloaded() {
        assert!(is_downloaded(Path::new(
            "/var/home/lea/Downloads/tor-browser/firefox"
        )));
        assert!(is_downloaded(Path::new("/tmp/.mount_torbrXYZ/AppRun")));
        assert!(!is_downloaded(Path::new("/usr/bin/cosmic-term")));
        assert!(!is_downloaded(Path::new("/app/bin/discord")));
    }

    #[test]
    fn exec_program() {
        assert_eq!(
            program("sh -c 'echo'"),
            Some(std::fs::canonicalize("/bin/sh").unwrap_or("/usr/bin/sh".into()))
        );
        assert_eq!(
            program("/nonexistent/x %U"),
            Some(PathBuf::from("/nonexistent/x"))
        );
        assert_eq!(program("nonexistent-program-xyz"), None);
    }

    #[test]
    fn localized_value() {
        let mut entries = BTreeMap::new();
        entries.insert("Name".to_owned(), "Files".to_owned());
        entries.insert("Name[fr]".to_owned(), "Fichiers".to_owned());
        assert_eq!(
            entry_value(&entries, "Name", "fr_CH.UTF-8"),
            Some("Fichiers".to_owned())
        );
        assert_eq!(
            entry_value(&entries, "Name", "de_DE.UTF-8"),
            Some("Files".to_owned())
        );
    }
}
