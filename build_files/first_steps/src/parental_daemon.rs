// Celenn OS parental controls: the service that applies the rules of the
// child accounts (see parental_rules.rs), as root.
//
//   celenn-parental-daemon run
//       the service (celenn-parental-controls.service), every 15 s:
//         - counts the screen time of each child account: the time one of
//           its sessions is the one on screen, not locked; and the same
//           time by application in front, as the session's agent says.
//           A session that says it is locked (logind's LockedHint, which
//           its owner can set) is locked for real once, and again once
//           its lock screen runs again after being stopped; its time still
//           counts while the lock screen does not run;
//         - closes the sessions of an account when its time is up or at
//           bedtime (the session agent warns 10, 5 and 1 minutes before,
//           see `celenn-parental-controls --agent`);
//         - sends the DNS queries of the accounts with a web filter (the
//           family filter, sites blocked or only the allowed ones) to a
//           filter of their own (celenn-family-dns@<uid>.service, see
//           parental_sites.rs): nftables rules for their user ids, and no
//           access to systemd-resolved's own socket, so that the name
//           lookups go through DNS. With "Only allowed sites", the account
//           connects only to the addresses its filter gave, and the sites
//           it refused are kept for the parents for a day.
//       and, for the accounts whose applications are validated by a parent
//       (parental_apps.rs; another thread): stops the applications not
//       allowed, the downloaded programs, the scripts that are not the
//       system's and the programs of containers, as they start (the kernel's
//       exec events, exec_events.rs) and every 2 s, and tells the child why.
//   celenn-parental-daemon login-check
//       the login screen's check (the PAM account module
//       pam_celenn_parental.so, see pam_parental.rs): refuses a login
//       during bedtime or once the day's time is used up, with a message
//       saying when it is possible again. Accounts without rules are
//       always let in.
//   celenn-parental-daemon refusal
//       the login screen's message when the check gives no reason
//   celenn-parental-daemon status
//       what the rules allow now, for each child account (tests)

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod exec_events;
#[allow(dead_code)] // (the translation check is the app's)
mod i18n;
mod parental_apps;
mod parental_rules;
mod parental_sites;
use i18n::tr;
use parental_rules::{Block, Now, Rules, Usage};
use parental_sites::TABLE;

// The texts of the login check are the app's (po/parental)
pub(crate) const LANGUAGES: &[(&str, &str)] = &[
    ("de", include_str!("../po/parental/de.po")),
    ("es", include_str!("../po/parental/es.po")),
    ("fr", include_str!("../po/parental/fr.po")),
    ("it", include_str!("../po/parental/it.po")),
    ("pt_BR", include_str!("../po/parental/pt_BR.po")),
];
#[allow(dead_code)]
pub(crate) const TEMPLATE: &str = include_str!("../po/parental/celenn-parental-controls.pot");
#[allow(dead_code)]
pub(crate) const PO_DIR: &str = "po/parental";
#[allow(dead_code)]
pub(crate) const TEMPLATE_NAME: &str = "celenn-parental-controls.pot";

const TICK: Duration = Duration::from_secs(15);
/// The web filter of a child account (dnsmasq, see
/// celenn-family-dns@.service and parental_sites.rs), on port 53 of an
/// address of its own: systemd-resolved only listens on 127.0.0.53 and
/// 127.0.0.54, and SELinux lets dnsmasq bind the DNS port
const FILTER_UNIT: &str = "celenn-family-dns@";
/// Its options (an environment file the unit reads), and the log of its
/// queries with "Only allowed sites"
const FILTER_DIR: &str = "/run/celenn/parental-dns";
/// The log is read in pieces of this size at most, and emptied past
/// LOG_MAX (dnsmasq appends to it)
const LOG_READ: u64 = 256 * 1024;
const LOG_MAX: u64 = 1024 * 1024;
/// systemd-resolved's socket, used by glibc's name lookups (nss-resolve)
/// before DNS: closed to the filtered accounts, whose lookups then go
/// through DNS (/etc/resolv.conf), which nftables sends to the filter
const RESOLVE_SOCKET: &str = "/run/systemd/resolve/io.systemd.Resolve";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("run") => run(),
        Some("login-check") => std::process::exit(login_check()),
        Some("status") => status(),
        Some("refusal") => {
            // The login screen's message when the check gives no reason
            system_language();
            println!(
                "{}",
                tr("Parental controls do not allow logging in now. Ask a parent.")
            );
        }
        _ => {
            eprintln!("Usage: celenn-parental-daemon run | login-check | refusal | status");
            std::process::exit(2);
        }
    }
}

/// The user id of an account
fn uid(user: &str) -> Option<u32> {
    let output = Command::new("id").args(["-u", user]).output().ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

/// The home folder of an account
fn home(user: &str) -> Option<std::path::PathBuf> {
    let output = Command::new("getent")
        .args(["passwd", user])
        .output()
        .ok()?;
    let line = String::from_utf8_lossy(&output.stdout).into_owned();
    let home = line.trim_end().split(':').nth(5)?;
    home.starts_with('/').then(|| home.into())
}

/// The application in front in a child's session: the app id its agent
/// wrote less than half a minute ago (parental_rules::FOCUS). The file is
/// the child's: opened without following links, without waiting (not a
/// pipe), a few bytes at most, and only an app id is kept from it.
fn focused_app(user: &str) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let path = home(user)?.join(parental_rules::FOCUS);
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc_flags())
        .open(path)
        .ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file()
        || metadata
            .modified()
            .ok()?
            .elapsed()
            .unwrap_or_default()
            .as_secs()
            > parental_rules::FOCUS_FRESH
    {
        return None;
    }
    let mut text = String::new();
    file.take(256).read_to_string(&mut text).ok()?;
    parental_rules::clean_app_id(&text)
}

/// O_NOFOLLOW | O_NONBLOCK (Linux's values; no libc crate here)
fn libc_flags() -> i32 {
    const O_NOFOLLOW: i32 = if cfg!(any(target_arch = "aarch64", target_arch = "arm")) {
        0o100_000
    } else {
        0o400_000
    };
    O_NOFOLLOW | 0o4000
}

/// One login session (loginctl)
struct Session {
    id: String,
    /// The session on screen (the active session of its seat), locked or not
    shown: bool,
    /// What the session says (logind's LockedHint): the lock screen sets
    /// it, but so can any program of the session's owner
    locked: bool,
}

/// The lock screen, which runs in each session for the whole session and
/// waits for logind's Lock signal (cosmic-greeter's locker; it sets the
/// LockedHint, see build_files/greeter/user-switch.patch)
const LOCKER: &str = "/usr/bin/cosmic-greeter";

/// Whether a /proc/<pid>/stat line is that of a process that runs: not
/// stopped (SIGSTOP), traced or ended
fn running(stat: &str) -> bool {
    // The state comes after the program name, which is in parentheses and
    // may hold spaces and parentheses itself
    stat.rsplit_once(')')
        .and_then(|(_, rest)| rest.trim_start().chars().next())
        .is_some_and(|state| !matches!(state, 'T' | 't' | 'Z' | 'X' | 'x'))
}

/// Whether the lock screen runs in an account's sessions
fn locker_running(uid: u32) -> bool {
    parental_apps::processes(uid).into_iter().any(|process| {
        process.exe.as_deref() == Some(Path::new(LOCKER))
            && std::fs::read_to_string(format!("/proc/{}/stat", process.pid))
                .is_ok_and(|s| running(&s))
    })
}

/// Whether an account's screen time counts now: one of its sessions is on
/// screen and not locked, or says it is locked while no lock screen runs
/// (a child can set the LockedHint itself, and stop the lock screen)
fn counts(sessions: &[Session], locker: bool) -> bool {
    sessions.iter().any(|s| s.shown && (!s.locked || !locker))
}

/// The login sessions of an account (none when it is not logged in)
fn sessions(user: &str) -> Vec<Session> {
    let Ok(output) = Command::new("loginctl")
        .args(["show-user", user, "-p", "Sessions", "--value"])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter_map(|id| {
            let props = Command::new("loginctl")
                .args([
                    "show-session",
                    id,
                    "-p",
                    "State",
                    "-p",
                    "LockedHint",
                    "-p",
                    "Class",
                ])
                .output()
                .ok()?;
            Some(session(id, &String::from_utf8_lossy(&props.stdout)))
        })
        .collect()
}

/// A session from its State, LockedHint and Class (loginctl show-session):
/// on screen when it is its seat's active session and a user's (not one
/// left open behind another account's, "Switch user", nor the login
/// screen's own), locked or not
fn session(id: &str, props: &str) -> Session {
    let prop = |name: &str| {
        props
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .unwrap_or_default()
    };
    Session {
        id: id.to_owned(),
        shown: prop("State") == "active" && prop("Class").starts_with("user"),
        locked: prop("LockedHint") == "yes",
    }
}

/// Writes a file readable by everyone, all at once
fn write_file(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

fn run_quiet(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Public resolvers that answer DNS over HTTPS (port 443): a browser set to
/// use one of them would skip the family filter. CleanBrowsing, the filter
/// itself, is not in the list.
const DOH_V4: &str = "1.1.1.1, 1.0.0.1, 1.1.1.2, 1.0.0.2, 1.1.1.3, 1.0.0.3, \
    8.8.8.8, 8.8.4.4, 9.9.9.9, 149.112.112.112, 9.9.9.10, 149.112.112.10, \
    9.9.9.11, 149.112.112.11, 94.140.14.14, 94.140.15.15, 94.140.14.140, \
    94.140.14.141, 208.67.222.222, 208.67.220.220, 208.67.222.123, \
    208.67.220.123, 45.90.28.0/24, 45.90.30.0/24, 76.76.2.0/24, 76.76.10.0/24, \
    194.242.2.0/24, 101.101.101.101, 223.5.5.5, 223.6.6.6";
const DOH_V6: &str = "2606:4700:4700::1111, 2606:4700:4700::1001, \
    2606:4700:4700::1112, 2606:4700:4700::1002, 2606:4700:4700::1113, \
    2606:4700:4700::1003, 2001:4860:4860::8888, 2001:4860:4860::8844, \
    2620:fe::fe, 2620:fe::9, 2620:fe::10, 2620:fe::fe:10, 2620:fe::11, \
    2620:fe::fe:11, 2a10:50c0::ad1:ff, 2a10:50c0::ad2:ff, 2620:119:35::35, \
    2620:119:53::53, 2a07:a8c0::/32, 2a07:e340::/32";
/// Ports of the usual VPN protocols (WireGuard, OpenVPN, IPsec, L2TP,
/// PPTP), refused to the filtered accounts' own programs. Connections made
/// by NetworkManager run as root: polkit keeps children from adding them
/// (10-celenn-parental.rules).
const VPN_UDP: &str = "51820, 1194, 500, 4500, 1701";
const VPN_TCP: &str = "1194, 1723";

/// The nftables rules for the accounts with a web filter (user id -> "Only
/// allowed sites"): their DNS queries to systemd-resolved's stub go to
/// their filter, and DNS straight to other servers, DNS over TLS, DNS over
/// HTTPS to the public resolvers and the usual VPN ports are refused. With
/// "Only allowed sites", every connection but to the addresses the filter
/// put in the account's sets is refused too (direct IP addresses, Tor, VPN).
fn filter_rules(filters: &BTreeMap<u32, bool>) -> String {
    let set = filters
        .keys()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let (mut sets, mut nat, mut only) = (String::new(), String::new(), String::new());
    for (uid, only_allowed) in filters {
        let address = parental_sites::address(*uid);
        nat += &format!(
            "        meta skuid {uid} ip daddr {{ 127.0.0.53, 127.0.0.54 }} meta l4proto {{ tcp, udp }} th dport 53 dnat ip to {address}:53\n"
        );
        if *only_allowed {
            let (v4, v6) = parental_sites::address_sets(*uid);
            sets += &format!(
                "    set {v4} {{\n        type ipv4_addr\n    }}\n    set {v6} {{\n        type ipv6_addr\n    }}\n"
            );
            only += &format!(
                "        meta skuid {uid} ip daddr != 127.0.0.0/8 ip daddr != @{v4} reject\n        meta skuid {uid} ip6 daddr != ::1 ip6 daddr != @{v6} reject\n"
            );
        }
    }
    format!(
        "table inet {TABLE}
delete table inet {TABLE}
table inet {TABLE} {{
{sets}    chain dns_nat {{
        type nat hook output priority dstnat; policy accept;
{nat}    }}
    chain dns_filter {{
        type filter hook output priority filter; policy accept;
        meta skuid {{ {set} }} ip daddr != 127.0.0.0/8 meta l4proto {{ tcp, udp }} th dport {{ 53, 853 }} reject
        meta skuid {{ {set} }} ip6 daddr != ::1 meta l4proto {{ tcp, udp }} th dport {{ 53, 853 }} reject
        meta skuid {{ {set} }} ip daddr {{ {DOH_V4} }} meta l4proto {{ tcp, udp }} th dport 443 reject
        meta skuid {{ {set} }} ip6 daddr {{ {DOH_V6} }} meta l4proto {{ tcp, udp }} th dport 443 reject
        meta skuid {{ {set} }} udp dport {{ {VPN_UDP} }} reject
        meta skuid {{ {set} }} tcp dport {{ {VPN_TCP} }} reject
{only}    }}
}}
"
    )
}

/// The children with a web filter: user id -> account, rules
type Filtered = BTreeMap<u32, (String, Rules)>;

fn log_path(uid: u32) -> String {
    format!("{FILTER_DIR}/{uid}.log")
}

/// Writes a file readable by root and the parents (group wheel) only
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let wheel = Command::new("getent")
        .args(["group", "wheel"])
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8_lossy(&out.stdout)
                .split(':')
                .nth(2)?
                .parse()
                .ok()
        });
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o640)
        .open(&tmp)?
        .write_all(text.as_bytes())?;
    std::os::unix::fs::chown(&tmp, Some(0), wheel)?;
    std::fs::rename(tmp, path)
}

/// What the service last applied, to change only what changed
#[derive(Default)]
struct Applied {
    filtered: Option<BTreeSet<u32>>,
    /// The nftables rules, and each child's filter options
    nft: Option<String>,
    filters: BTreeMap<u32, String>,
    /// How far each "Only allowed sites" filter's log was read
    logs: BTreeMap<u32, u64>,
    /// Whether each child account was on screen at the last tick (logged
    /// when it changes)
    on_screen: std::collections::BTreeMap<String, bool>,
    /// The sessions on screen that said they were locked, and were locked
    /// for real once since (until they say they are unlocked)
    lock_checked: BTreeSet<String>,
}

impl Applied {
    /// The sessions to lock for real: those on screen that say they are
    /// locked, once per lock while the lock screen runs (a no-op for a
    /// session the lock screen locked, the lock screen for one whose owner
    /// only set the LockedHint). While it does not run (stopped), they are
    /// not marked: once it runs again, they are locked for real.
    fn sessions_to_lock(&mut self, sessions: &[Session], locker: bool) -> Vec<String> {
        let mut ids = Vec::new();
        for session in sessions.iter().filter(|s| s.shown && s.locked) {
            if !locker {
                self.lock_checked.remove(&session.id);
            } else if self.lock_checked.insert(session.id.clone()) {
                ids.push(session.id.clone());
            }
        }
        ids
    }

    /// Forgets the sessions no longer locked, or gone
    fn forget_locks(&mut self, locked: &BTreeSet<String>) {
        self.lock_checked.retain(|id| locked.contains(id));
    }
}

impl Applied {
    fn web_filter(&mut self, children: Filtered, now: &Now) {
        let uids: BTreeSet<u32> = children.keys().copied().collect();
        // Re-applied every time: systemd-resolved makes a new socket when it
        // restarts, and the rules must survive a firewall reload
        let first = self.filtered.is_none();
        let previous = self.filtered.take().unwrap_or_default();
        for uid in previous.difference(&uids) {
            run_quiet("setfacl", &["-x", &format!("u:{uid}"), RESOLVE_SOCKET]);
        }
        let gone: Vec<u32> = self
            .filters
            .keys()
            .filter(|uid| !uids.contains(uid))
            .copied()
            .collect();
        for uid in gone {
            run_quiet(
                "systemctl",
                &["stop", &format!("{FILTER_UNIT}{uid}.service")],
            );
            let _ = std::fs::remove_file(format!("{FILTER_DIR}/{uid}.env"));
            let _ = std::fs::remove_file(log_path(uid));
            self.filters.remove(&uid);
            self.logs.remove(&uid);
        }
        if uids.is_empty() {
            if !previous.is_empty() || first {
                run_quiet("nft", &["delete", "table", "inet", TABLE]);
            }
            self.nft = None;
            self.filtered = Some(uids);
            return;
        }
        // nftables first: the sets exist before the filters fill them
        let modes = children
            .iter()
            .map(|(uid, (_, rules))| (*uid, rules.only_allowed))
            .collect();
        let rules = filter_rules(&modes);
        let present = run_quiet("nft", &["list", "table", "inet", TABLE]);
        let mut renewed = false;
        if self.nft.as_deref() != Some(rules.as_str()) || !present {
            if apply_nft(&rules) {
                self.nft = Some(rules);
                renewed = true;
            } else {
                eprintln!("Could not apply the web filter rules");
                self.nft = None;
            }
        }
        for (uid, (user, rules)) in &children {
            self.child_filter(*uid, user, rules, renewed);
            if rules.only_allowed {
                self.refused_sites(*uid, user, rules, now);
            } else {
                let _ = std::fs::remove_file(parental_sites::attempts_path(user));
            }
        }
        for uid in &uids {
            run_quiet("setfacl", &["-m", &format!("u:{uid}:---"), RESOLVE_SOCKET]);
        }
        self.filtered = Some(uids);
    }

    /// Starts a child's filter, or starts it again with new options. Its
    /// sets emptied (new nftables rules), a filter with "Only allowed
    /// sites" starts again: the names it keeps would not fill them.
    fn child_filter(&mut self, uid: u32, user: &str, rules: &Rules, renewed: bool) {
        let unit = format!("{FILTER_UNIT}{uid}.service");
        let log = log_path(uid);
        let args = parental_sites::dnsmasq_args(rules, uid, &log).join(" ");
        let changed = self.filters.get(&uid) != Some(&args);
        if !changed
            && !(renewed && rules.only_allowed)
            && run_quiet("systemctl", &["is-active", "--quiet", &unit])
        {
            return;
        }
        if changed {
            println!(
                "{user}: web filter {}, {} site(s) blocked{}, {} allowed{}",
                if rules.web_filter { "on" } else { "off" },
                rules.blocked_sites.len(),
                if rules.block_social {
                    " and social networks"
                } else {
                    ""
                },
                rules.allowed_sites.len(),
                if rules.only_allowed {
                    ", only those"
                } else {
                    ""
                },
            );
        }
        let env = Path::new(FILTER_DIR).join(format!("{uid}.env"));
        if let Err(error) = write_file(&env, &format!("DNSMASQ_ARGS={args}\n")) {
            eprintln!("{user}: could not write the web filter's options: {error}");
            return;
        }
        let _ = std::fs::remove_file(&log);
        self.logs.insert(uid, 0);
        if run_quiet("systemctl", &["restart", &unit]) {
            self.filters.insert(uid, args);
        } else {
            eprintln!("{user}: could not start the web filter ({unit})");
            self.filters.remove(&uid);
        }
    }

    /// "Only allowed sites": the sites the child's filter refused since the
    /// last time, from its log, kept for a day for "Recently blocked"
    fn refused_sites(&mut self, uid: u32, user: &str, rules: &Rules, now: &Now) {
        use std::io::{Read, Seek, SeekFrom};
        let path = log_path(uid);
        let Ok(mut file) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
        else {
            return;
        };
        let size = file.metadata().map_or(0, |m| m.len());
        let mut offset = self.logs.get(&uid).copied().unwrap_or(0);
        if offset > size {
            offset = 0;
        }
        let mut bytes = Vec::new();
        if offset < size
            && file.seek(SeekFrom::Start(offset)).is_ok()
            && (&mut file).take(LOG_READ).read_to_end(&mut bytes).is_ok()
        {
            // Whole lines only: the rest is read next time
            let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            bytes.truncate(whole);
            offset += whole as u64;
        }
        if offset >= LOG_MAX && file.set_len(0).is_ok() {
            offset = 0;
        }
        self.logs.insert(uid, offset);
        let reachable = parental_sites::reachable(rules);
        let refused: BTreeSet<String> =
            parental_sites::queried_names(&String::from_utf8_lossy(&bytes))
                .iter()
                .filter_map(|name| parental_sites::refused_site(name, &reachable))
                .collect();
        let mut attempts = parental_sites::load_attempts(user);
        if parental_sites::record(
            &mut attempts,
            &refused,
            &reachable,
            u64::try_from(now.unix).unwrap_or(0),
        ) && let Err(error) = write_private(
            &parental_sites::attempts_path(user),
            &parental_sites::attempts_json(&attempts),
        ) {
            eprintln!("{user}: could not keep the sites refused: {error}");
        }
    }
}

fn apply_nft(rules: &str) -> bool {
    Command::new("nft")
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            child.stdin.take().unwrap().write_all(rules.as_bytes())?;
            child.wait()
        })
        .is_ok_and(|status| status.success())
}

fn run() {
    // Before the second thread starts: the environment is only safe to
    // change while nothing else reads it
    system_language();
    std::thread::spawn(watch_apps);
    let mut applied = Applied::default();
    let mut last = Instant::now();
    loop {
        let elapsed = last.elapsed().as_secs().min(60);
        last = Instant::now();
        match Now::read() {
            Some(now) => tick(&now, elapsed, &mut applied),
            None => eprintln!("Could not read the time: no rules applied"),
        }
        std::thread::sleep(TICK);
    }
}

fn tick(now: &Now, elapsed: u64, applied: &mut Applied) {
    let mut filtered = Filtered::new();
    let mut locked = BTreeSet::new();
    for user in parental_rules::children() {
        let Some(rules) = Rules::load(&user) else {
            continue;
        };
        let Some(uid) = uid(&user) else {
            continue;
        };
        if rules.filters_web() {
            filtered.insert(uid, (user.clone(), rules.clone()));
        }
        let mine = sessions(&user);
        let locker = mine.iter().any(|s| s.shown && s.locked) && locker_running(uid);
        for id in applied.sessions_to_lock(&mine, locker) {
            println!("{user}: session {id} says it is locked: locking it");
            if !run_quiet("loginctl", &["lock-session", &id]) {
                eprintln!("{user}: could not lock the session {id}");
            }
        }
        locked.extend(
            mine.iter()
                .filter(|s| s.shown && s.locked)
                .map(|s| s.id.clone()),
        );
        let on_screen = counts(&mine, locker);
        if applied.on_screen.get(&user) != Some(&on_screen) {
            println!(
                "{user}: {} session(s), {}",
                mine.len(),
                match (on_screen, locker) {
                    (true, _) if mine.iter().any(|s| s.shown && s.locked) =>
                        "says it is locked, but no lock screen runs: counting",
                    (true, _) => "on screen: counting",
                    (false, true) => "locked",
                    (false, false) => "not on screen",
                }
            );
            applied.on_screen.insert(user.clone(), on_screen);
        }

        let mut usage = Usage::load(&user);
        let mut changed = usage.roll(now);
        if on_screen && elapsed > 0 {
            usage.today.seconds += elapsed;
            // The same time for the application in front, as the child's
            // session says (only its name comes from the child)
            if let Some(app) = focused_app(&user) {
                *usage.today.apps.entry(app).or_default() += elapsed;
            }
            changed = true;
        }
        if changed
            && let Err(error) = write_file(&parental_rules::usage_path(&user), &usage.to_json())
        {
            eprintln!("{user}: could not save the time used: {error}");
        }

        let extra = parental_rules::load_extra(&user);
        let verdict = parental_rules::verdict(&rules, usage.today.seconds, &extra, now);
        if let Some(block) = verdict.blocked
            && !mine.is_empty()
        {
            println!(
                "{user}: {}, closing the sessions {}",
                match block {
                    Block::Limit => "screen time used up",
                    Block::Bedtime => "bedtime",
                },
                mine.iter()
                    .map(|s| s.id.as_str())
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            if !run_quiet("loginctl", &["terminate-user", &user]) {
                eprintln!("{user}: could not close the sessions");
            }
        }
    }
    applied.forget_locks(&locked);
    applied.web_filter(filtered, now);
    sync_group(&parental_rules::children());
}

/// The group of the child accounts, which polkit and D-Bus rules use: no
/// network connections of their own (VPN), no time zone change, no direct
/// systemd-resolved lookups. Its members are the accounts with rules (the
/// helper adds a new child at once; this also removes former ones).
const GROUP: &str = "celenn-children";

fn sync_group(children: &[String]) {
    let Ok(output) = Command::new("getent").args(["group", GROUP]).output() else {
        return;
    };
    if !output.status.success() {
        eprintln!("No {GROUP} group (systemd-sysusers)");
        return;
    }
    let line = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let members: BTreeSet<&str> = line
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .split(',')
        .filter(|member| !member.is_empty())
        .collect();
    for child in children {
        if !members.contains(child.as_str())
            && uid(child).is_some()
            && run_quiet("gpasswd", &["-a", child, GROUP])
        {
            println!("{child}: added to {GROUP}");
        }
    }
    for member in members {
        if !children.iter().any(|child| child == member)
            && run_quiet("gpasswd", &["-d", member, GROUP])
        {
            println!("{member}: removed from {GROUP}");
        }
    }
}

/// The language of the system (/etc/locale.conf), for the login check: PAM
/// modules do not get the greeter's
fn system_language() {
    if std::env::var_os("LANG").is_some() {
        return;
    }
    let lang = std::fs::read_to_string("/etc/locale.conf")
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            line.strip_prefix("LANG=")
                .map(|value| value.trim_matches('"').to_owned())
        });
    if let Some(lang) = lang {
        // Every caller is still single-threaded (run() calls this before
        // it starts the applications thread), and no translation was read
        unsafe { std::env::set_var("LANG", lang) };
    }
}

/// The message shown on the login screen, when the rules refuse the login
fn refusal(user: &str) -> Option<String> {
    let rules = Rules::load(user)?;
    let now = Now::read()?;
    let usage = Usage::load(user);
    let extra = parental_rules::load_extra(user);
    let verdict = parental_rules::verdict(&rules, usage.used_today(&now), &extra, &now);
    let block = verdict.blocked?;
    Some(refusal_message(block, verdict.back_at.unwrap_or(0)))
}

/// Why the login is refused, and when the child can log in again (`back`,
/// in minutes after midnight; 0 after a day's limit: any time tomorrow)
fn refusal_message(block: Block, back: u32) -> String {
    match block {
        Block::Bedtime => format!(
            "{}\n{}",
            tr("It is bedtime."),
            tr("You can log in again at {}.").replacen("{}", &parental_rules::clock(back), 1)
        ),
        Block::Limit if back == 0 => format!(
            "{}\n{}",
            tr("Screen time is over for today."),
            tr("You can log in again tomorrow.")
        ),
        Block::Limit => format!(
            "{}\n{}",
            tr("Screen time is over for today."),
            tr("You can log in again tomorrow at {}.").replacen(
                "{}",
                &parental_rules::clock(back),
                1
            )
        ),
    }
}

fn login_check() -> i32 {
    let Ok(user) = std::env::var("PAM_USER") else {
        return 0;
    };
    system_language();
    // stderr goes to the journal of the login screen
    match refusal(&user) {
        Some(message) => {
            eprintln!("celenn-parental-daemon: login refused for {user}");
            println!("{message}");
            1
        }
        None => {
            if Rules::load(&user).is_some() {
                eprintln!("celenn-parental-daemon: login allowed for {user}");
            }
            0
        }
    }
}

fn status() {
    let Some(now) = Now::read() else {
        eprintln!("Could not read the time");
        std::process::exit(1);
    };
    for user in parental_rules::children() {
        let Some(rules) = Rules::load(&user) else {
            continue;
        };
        let usage = Usage::load(&user);
        let extra = parental_rules::load_extra(&user);
        let verdict = parental_rules::verdict(&rules, usage.used_today(&now), &extra, &now);
        println!(
            "{user}: used {}s, allowed {}, remaining {}, blocked {}, web filter {}",
            usage.used_today(&now),
            verdict
                .allowed_today
                .map_or("unlimited".to_owned(), |s| format!("{s}s")),
            verdict
                .remaining
                .map_or("unlimited".to_owned(), |s| format!("{s}s")),
            match verdict.blocked {
                Some(Block::Limit) => "limit",
                Some(Block::Bedtime) => "bedtime",
                None => "no",
            },
            if rules.web_filter { "on" } else { "off" },
        );
        if rules.filters_web() {
            println!(
                "{user}: sites: {} blocked, social networks {}, {} allowed, only allowed sites {}",
                rules.blocked_sites.len(),
                if rules.block_social {
                    "blocked"
                } else {
                    "not blocked"
                },
                rules.allowed_sites.len(),
                if rules.only_allowed { "on" } else { "off" },
            );
        }
        if rules.apps_enabled {
            println!(
                "{user}: applications validated by a parent: {}",
                rules.allowed_apps.len()
            );
        }
    }
}

/// Applications validated by a parent: stops what the children with that
/// option may not run (see parental_apps.rs), as it starts (the kernel's
/// exec events, exec_events.rs) and every 2 s
fn watch_apps() {
    const EVERY: Duration = Duration::from_secs(2);
    /// The installed applications are read again after this (new ones)
    const APPS_AGAIN: Duration = Duration::from_secs(60);
    // (the system language was set by run(), before this thread started)
    let lang = std::env::var("LANG").unwrap_or_default();
    let (events, started) = std::sync::mpsc::channel();
    std::thread::spawn(move || exec_events::forward(events));
    let mut started = Some(started);
    let mut apps: Option<(Instant, Vec<parental_apps::App>)> = None;
    let mut watcher = Watcher::default();
    loop {
        // The programs started meanwhile, at once
        let next = Instant::now() + EVERY;
        while let Some(events) = &started {
            match events.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(pid) => watcher.started(pid),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => started = None,
            }
        }
        std::thread::sleep(next.saturating_duration_since(Instant::now()));

        let children: Vec<(String, u32, Rules)> = parental_rules::children()
            .into_iter()
            .filter_map(|user| {
                let rules = Rules::load(&user).filter(|rules| rules.apps_enabled)?;
                Some((user.clone(), uid(&user)?, rules))
            })
            .collect();
        if children.is_empty() {
            watcher.children.clear();
            continue;
        }
        if apps
            .as_ref()
            .is_none_or(|(read, _)| read.elapsed() > APPS_AGAIN)
        {
            apps = Some((Instant::now(), parental_apps::installed(&lang)));
        }
        let Some((_, list)) = &apps else {
            continue;
        };
        watcher.children = children
            .into_iter()
            .map(|(user, uid, rules)| {
                (
                    uid,
                    (user, parental_apps::Policy::new(list, &rules.allowed_apps)),
                )
            })
            .collect();
        watcher.scan();
    }
}

/// What the children whose applications are validated may run, and what
/// they were told
#[derive(Default)]
struct Watcher {
    /// By user id: the account's name and what it may run
    children: std::collections::BTreeMap<u32, (String, parental_apps::Policy)>,
    /// Last message per child and reason, not to repeat it every 2 s
    told: std::collections::BTreeMap<(u32, parental_apps::Stop), Instant>,
}

impl Watcher {
    /// A process that just started a program
    fn started(&mut self, pid: u32) {
        use std::os::unix::fs::MetadataExt;
        let Some(uid) = std::fs::metadata(format!("/proc/{pid}"))
            .ok()
            .map(|m| m.uid())
            .filter(|uid| self.children.contains_key(uid))
        else {
            return;
        };
        if let Some(process) = parental_apps::Process::read(pid, uid) {
            self.check(uid, &process, true);
        }
    }

    /// Every process of the children
    fn scan(&mut self) {
        let uids: Vec<u32> = self.children.keys().copied().collect();
        for uid in uids {
            for process in parental_apps::processes(uid) {
                self.check(uid, &process, false);
            }
        }
        self.told
            .retain(|_, at| at.elapsed() < Duration::from_secs(60));
    }

    fn check(&mut self, uid: u32, process: &parental_apps::Process, at_start: bool) {
        let Some((user, policy)) = self.children.get(&uid) else {
            return;
        };
        let Some(stop) = policy.check(process, &|file| process.place(file)) else {
            return;
        };
        // At once, without letting it save: it should not run at all
        stop_process(process.pid);
        let key = (uid, stop.clone());
        if self
            .told
            .get(&key)
            .is_some_and(|at| at.elapsed() < Duration::from_secs(10))
        {
            return;
        }
        println!(
            "{user}: stopped {} ({stop:?}{})",
            process
                .exe
                .as_deref()
                .map(|e| e.display().to_string())
                .unwrap_or_default(),
            if at_start { ", at its start" } else { "" }
        );
        tell_child(user, uid, &stop);
        self.told.insert(key, Instant::now());
    }
}

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// SIGKILL to a process
fn stop_process(pid: u32) {
    const SIGKILL: i32 = 9;
    if let Ok(pid) = i32::try_from(pid) {
        // SAFETY: kill() takes plain integers
        unsafe { kill(pid, SIGKILL) };
    }
}

/// A notification in the child's session saying what was stopped and why
fn tell_child(user: &str, uid: u32, stop: &parental_apps::Stop) {
    let (title, body) = match stop {
        parental_apps::Stop::App(name) => (
            tr("{} is not allowed").replacen("{}", name, 1),
            tr("A parent must allow it first in Parental controls.").to_owned(),
        ),
        parental_apps::Stop::Downloaded(name) => (
            tr("Program blocked").to_owned(),
            tr("«{}» cannot run on this account: downloaded programs are not allowed.")
                .replacen("{}", name, 1),
        ),
        parental_apps::Stop::Code(name) => (
            tr("Program blocked").to_owned(),
            tr("«{}» cannot run on this account: scripts are not allowed.").replacen("{}", name, 1),
        ),
    };
    let bus = format!("DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/{uid}/bus");
    let _ = Command::new("runuser")
        .args([
            "-u",
            user,
            "--",
            "env",
            &bus,
            "notify-send",
            "--app-name",
            tr("Parental controls"),
        ])
        .args(["--icon", "celenn-parental-controls", &title, &body])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .and_then(|mut child| child.wait());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Screen time only counts for the session on screen, not locked by
    /// the lock screen
    #[test]
    fn counts_only_the_session_on_screen() {
        let props = |state: &str, locked: &str, class: &str| {
            format!("State={state}\nLockedHint={locked}\nClass={class}\n")
        };
        let on_screen = |props: &str| counts(&[session("2", props)], true);
        assert!(on_screen(&props("active", "no", "user")));
        // Whatever order loginctl prints them in
        assert!(on_screen("Class=user\nLockedHint=no\nState=active\n"));
        // Locked: the lock screen is up
        assert!(!on_screen(&props("active", "yes", "user")));
        // Behind another account's session ("Switch user"), or ending
        assert!(!on_screen(&props("online", "no", "user")));
        assert!(!on_screen(&props("closing", "no", "user")));
        // The login screen's own session, or a background one
        assert!(!on_screen(&props("active", "no", "greeter")));
        assert!(!on_screen(&props("active", "no", "manager")));
        assert!(!on_screen(&props("active", "no", "background")));
        // Nothing read (the session just ended): not on screen
        assert!(!on_screen(""));
        // A property is found by its whole name
        assert!(!on_screen("StateX=active\nLockedHint=no\nClass=user\n"));
    }

    /// The web filter's rules only ever apply to the filtered accounts:
    /// every rule that redirects or refuses starts with their ids, and each
    /// child's DNS goes to their own filter
    #[test]
    fn filters_only_the_chosen_accounts() {
        let rules = filter_rules(&BTreeMap::from([(1002, false), (1001, false)]));
        let acting: Vec<&str> = rules
            .lines()
            .map(str::trim)
            .filter(|line| line.contains("reject") || line.contains("dnat"))
            .collect();
        assert_eq!(acting.len(), 8, "{rules}");
        for line in &acting {
            assert!(
                [
                    "meta skuid { 1001, 1002 } ",
                    "meta skuid 1001 ",
                    "meta skuid 1002 "
                ]
                .iter()
                .any(|start| line.starts_with(start)),
                "{line}"
            );
        }
        // Everything else goes through
        assert_eq!(rules.matches("policy accept;").count(), 2);
        assert!(!rules.contains("policy drop"));
        // The table is replaced in one go, whether it was there or not
        assert!(rules.starts_with(&format!(
            "table inet {TABLE}\ndelete table inet {TABLE}\ntable inet {TABLE} {{\n"
        )));
        assert_eq!(rules.matches('{').count(), rules.matches('}').count());
        // Each child's DNS goes to their own filter, and nowhere else
        for uid in [1001, 1002] {
            let to = format!("th dport 53 dnat ip to {}:53", parental_sites::address(uid));
            assert!(
                acting
                    .iter()
                    .any(|line| line.starts_with(&format!("meta skuid {uid} "))
                        && line.ends_with(&to)),
                "{rules}"
            );
        }
        assert!(rules.contains("ip daddr != 127.0.0.0/8"));
        assert!(rules.contains("th dport { 53, 853 } reject"));
        // Without "Only allowed sites", no other address is refused
        assert!(!rules.contains("@allowed"));
        // One account
        assert!(filter_rules(&BTreeMap::from([(1001, false)])).contains("meta skuid { 1001 } "));
        // "Only allowed sites" for one of two: only the addresses their
        // filter gave are reachable, for them alone
        let strict = filter_rules(&BTreeMap::from([(1001, false), (1002, true)]));
        assert!(strict.contains("    set allowed4_1002 {\n        type ipv4_addr\n    }\n"));
        assert!(strict.contains("    set allowed6_1002 {\n        type ipv6_addr\n    }\n"));
        assert!(strict.contains(
            "meta skuid 1002 ip daddr != 127.0.0.0/8 ip daddr != @allowed4_1002 reject\n"
        ));
        assert!(
            strict
                .contains("meta skuid 1002 ip6 daddr != ::1 ip6 daddr != @allowed6_1002 reject\n")
        );
        assert!(!strict.contains("_1001"));
        assert_eq!(strict.matches('{').count(), strict.matches('}').count());
    }

    /// The lists of public resolvers and VPN ports are well formed (one
    /// mistake and nftables refuses the whole table: no filter at all), and
    /// the filter itself (CleanBrowsing) is not refused
    #[test]
    fn lists_addresses_nftables_accepts() {
        for address in DOH_V4.split(", ") {
            let (ip, prefix) = address.split_once('/').unwrap_or((address, "32"));
            assert!(ip.parse::<std::net::Ipv4Addr>().is_ok(), "{address}");
            assert!(
                prefix.parse::<u8>().is_ok_and(|bits| bits <= 32),
                "{address}"
            );
            assert!(!ip.starts_with("185.228."), "{address} is the filter's own");
        }
        for address in DOH_V6.split(", ") {
            let (ip, prefix) = address.split_once('/').unwrap_or((address, "128"));
            assert!(ip.parse::<std::net::Ipv6Addr>().is_ok(), "{address}");
            assert!(
                prefix.parse::<u8>().is_ok_and(|bits| bits <= 128),
                "{address}"
            );
            assert!(
                !ip.starts_with("2a0d:2a00:"),
                "{address} is the filter's own"
            );
        }
        for port in VPN_UDP.split(", ").chain(VPN_TCP.split(", ")) {
            assert!(port.parse::<u16>().is_ok_and(|port| port > 0), "{port}");
        }
    }

    /// The login screen always says why a login is refused, and when the
    /// child can come back
    #[test]
    fn says_why_and_until_when_a_login_is_refused() {
        if i18n::language().is_some() {
            return;
        }
        assert_eq!(
            refusal_message(Block::Bedtime, 7 * 60),
            "It is bedtime.\nYou can log in again at 07:00."
        );
        assert_eq!(
            refusal_message(Block::Limit, 0),
            "Screen time is over for today.\nYou can log in again tomorrow."
        );
        // Tomorrow starts in bedtime hours
        assert_eq!(
            refusal_message(Block::Limit, 6 * 60 + 30),
            "Screen time is over for today.\nYou can log in again tomorrow at 06:30."
        );
    }

    /// A session, on screen or not, locked or not
    fn test_session(shown: bool, locked: bool) -> Session {
        Session {
            id: "2".to_owned(),
            shown,
            locked,
        }
    }

    #[test]
    fn process_runs() {
        assert!(running("1234 (cosmic-greeter) S 1 1234 1234 0 -1"));
        assert!(running("1234 (cosmic-greeter) R 1 1234"));
        // Stopped (kill -STOP), traced, ended
        assert!(!running("1234 (cosmic-greeter) T 1 1234"));
        assert!(!running("1234 (cosmic-greeter) t 1 1234"));
        assert!(!running("1234 (cosmic-greeter) Z 1 1234"));
        // A program name with spaces and parentheses
        assert!(!running("99 (a) b) T 1"));
        assert!(running("99 (my (game)) S 1"));
        assert!(!running(""));
    }

    #[test]
    fn screen_time_counts() {
        // On screen, unlocked: counts, whether the lock screen runs or not
        assert!(counts(&[test_session(true, false)], true));
        assert!(counts(&[test_session(true, false)], false));
        // Locked by the lock screen: does not count
        assert!(!counts(&[test_session(true, true)], true));
        // Says it is locked, but no lock screen runs: counts
        assert!(counts(&[test_session(true, true)], false));
        // Not on screen (another console, another account's turn)
        assert!(!counts(&[test_session(false, false)], true));
        assert!(!counts(&[test_session(false, true)], false));
        assert!(!counts(&[], false));
        // One of two sessions on screen
        assert!(counts(
            &[test_session(false, false), test_session(true, false)],
            true
        ));
    }

    /// A session that says it is locked is locked for real once per lock,
    /// and again once its lock screen runs again after being stopped
    #[test]
    fn locks_for_real_while_the_lock_screen_runs() {
        let mut applied = Applied::default();
        let locked = [test_session(true, true)];
        assert_eq!(applied.sessions_to_lock(&locked, true), ["2"]);
        assert!(applied.sessions_to_lock(&locked, true).is_empty());
        // The lock screen stopped, then running again
        assert!(applied.sessions_to_lock(&locked, false).is_empty());
        assert_eq!(applied.sessions_to_lock(&locked, true), ["2"]);
        // Unlocked, then locked again
        applied.forget_locks(&BTreeSet::new());
        assert_eq!(applied.sessions_to_lock(&locked, true), ["2"]);
        // Not on screen, or not locked
        let mut applied = Applied::default();
        let others = [test_session(false, true), test_session(true, false)];
        assert!(applied.sessions_to_lock(&others, true).is_empty());
    }
}
