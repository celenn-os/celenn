// Sterenn OS Tools: what needs attention, in plain words, for the card at
// the top of the toolbox (overview_status.rs): one alert for each tile that
// warns, the most urgent first, each with the button that deals with it.
// The pages that know say it: the toolbox for the backups and the disk
// space, Update for the system and the devices, Repair for the apps. A tile
// that warns from what it said last time, before its page was read, gets
// its own caption as an alert, until its page says more.

use super::*;
use overview::Alert;

pub const TEXTS: &[&str] = &[
    "Your files are not protected yet",
    "A USB drive is enough to keep a copy of them, made again every day.",
    "Your last backup is {} days old",
    "Plug in the drive your copies go to.",
    "The disk is almost full: {} free",
    "Free up space removes what nothing uses any more, without touching your files.",
    "This computer stays on the version you chose, without updates.",
    "Open Update to see why.",
    "An app that comes with Sterenn OS was removed",
    "{} apps that come with Sterenn OS were removed",
    "Repair puts them back in one click.",
    "NVIDIA's driver waits for your OK",
    "Allow it once, then follow the blue screen at the next restart.",
    "A disk did not open at startup",
    "Other disks tells which one, and why.",
];

impl App {
    /// What needs attention, from the tiles shown (the window's view): the
    /// most urgent first
    pub(super) fn alerts(&self, tiles: &[(Tool, Summary)]) -> Vec<Alert> {
        let mut alerts: Vec<(u8, Alert)> = tiles
            .iter()
            .filter_map(|(tool, summary)| match summary {
                Summary::Warns(caption) => Some(self.alert(*tool, caption)),
                _ => None,
            })
            .collect();
        alerts.sort_by_key(|(rank, _)| *rank);
        alerts.into_iter().map(|(_, alert)| alert).collect()
    }

    /// A tile's warning in plain words, and how urgent it is (0: the most)
    fn alert(&self, tool: Tool, caption: &str) -> (u8, Alert) {
        let open = |title: String, caption: &'static str| Alert {
            tool,
            title,
            caption: tr(caption).to_owned(),
            button: "Open",
            action: overview::Message::Go(tool),
        };
        let found = match tool {
            Tool::Backup | Tool::Space => self.overview.own_alert(tool).map(|alert| {
                // (a full disk first, the backups after what is broken)
                (if tool == Tool::Space { 0 } else { 5 }, alert)
            }),
            Tool::Update => match self.updates.system() {
                Some(Err(_)) => Some((
                    1,
                    open(
                        tr("Could not read the version.").to_owned(),
                        "Open Update to see why.",
                    ),
                )),
                Some(Ok(system)) if system.paused => Some((
                    6,
                    open(
                        tr("Updates are paused").to_owned(),
                        "This computer stays on the version you chose, without updates.",
                    ),
                )),
                Some(Ok(_)) => match self.overview.firmware_devices() {
                    Some(1) => Some((
                        6,
                        open(
                            tr("One device has an update.").to_owned(),
                            "New versions of the BIOS, SSD, dock… from their makers.",
                        ),
                    )),
                    Some(devices) if devices > 1 => Some((
                        6,
                        open(
                            fill(tr("{} devices have an update."), &devices.to_string()),
                            "New versions of the BIOS, SSD, dock… from their makers.",
                        ),
                    )),
                    _ => None,
                },
                None => None,
            },
            Tool::Nvidia => Some((
                2,
                open(
                    tr("NVIDIA's driver waits for your OK").to_owned(),
                    "Allow it once, then follow the blue screen at the next restart.",
                ),
            )),
            Tool::Disks => Some((
                3,
                open(
                    tr("A disk did not open at startup").to_owned(),
                    "Other disks tells which one, and why.",
                ),
            )),
            Tool::Repair => match self.maintenance.missing() {
                0 => None,
                count => Some((
                    4,
                    Alert {
                        tool,
                        title: if count == 1 {
                            tr("An app that comes with Sterenn OS was removed").to_owned()
                        } else {
                            fill(
                                tr("{} apps that come with Sterenn OS were removed"),
                                &count.to_string(),
                            )
                        },
                        caption: tr("Repair puts them back in one click.").to_owned(),
                        button: "Repair",
                        action: overview::Message::Go(tool),
                    },
                )),
            },
            _ => None,
        };
        // Not read yet (what the tile said last time), or a warning without
        // words of its own: the tile's caption, and the tool's name
        found.unwrap_or_else(|| (7, open(caption.to_owned(), tool.title())))
    }

    /// A new version waits for the next restart (the card says it when
    /// nothing needs attention)
    pub(super) fn staged(&self) -> bool {
        matches!(
            self.updates.system(),
            Some(Ok(updates_status::Summary {
                staged: Some(_),
                ..
            }))
        )
    }
}
