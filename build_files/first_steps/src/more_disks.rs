// The "Other disks" tool (more.rs, disks.rs): one switch per disk, then
// Apply. Apply asks for the administrator password once (pkexec,
// celenn-tools-helper disks), then says, under the list, what could not
// be done and why.

use super::{Message, Page, refresh};
use crate::common::state_icon;
use crate::disks::{self, Disk, Status};
use crate::i18n::tr;
use cosmic::app::Task;
use cosmic::iced::core::text::Wrapping;
use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, settings, text};
use cosmic::{Element, cosmic_theme, theme};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub enum DisksMessage {
    /// The tool was opened: the switches show what is set now
    Open,
    Switch(String, bool),
    Apply,
    /// The helper's output, and whether everything was done (None: the
    /// password prompt was dismissed)
    Done(Option<(bool, String)>),
}

/// The list: the disks switched on, what Apply said
#[derive(Default)]
pub struct DisksView {
    on: BTreeSet<String>,
    applying: bool,
    notes: Vec<String>,
}

fn switched_on(disks: &[Disk]) -> BTreeSet<String> {
    disks
        .iter()
        .filter(|disk| matches!(disk.status, Status::On { .. }))
        .map(|disk| disk.uuid.clone())
        .collect()
}

/// What Apply asks the helper for: "UUID=on" or "UUID=off" for each disk
/// whose switch (`wanted`: the disks switched on in the list) differs from
/// what is set now. Never a disk the switch cannot change (in /etc/fstab by
/// hand, encrypted, Windows' own).
fn changes(disks: &[Disk], wanted: &BTreeSet<String>) -> Vec<String> {
    let now = switched_on(disks);
    disks
        .iter()
        .filter(|disk| disk.switchable())
        .filter_map(|disk| {
            let on = wanted.contains(&disk.uuid);
            (on != now.contains(&disk.uuid))
                .then(|| format!("{}={}", disk.uuid, if on { "on" } else { "off" }))
        })
        .collect()
}

/// pkexec celenn-tools-helper disks UUID=on|off...
async fn apply(changes: Vec<String>) -> Option<(bool, String)> {
    let output = tokio::process::Command::new("pkexec")
        .arg(disks::HELPER)
        .arg("disks")
        .args(changes)
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .ok()?;
    // pkexec: 126 the prompt dismissed, 127 not authorized
    if matches!(output.status.code(), Some(126 | 127)) {
        return None;
    }
    Some((
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    ))
}

impl Page {
    pub(super) fn disks_update(&mut self, message: DisksMessage) -> Task<Message> {
        let disks = self.state.as_ref().map(|state| state.disks.as_slice());
        match message {
            DisksMessage::Open => {
                if !self.disks.applying {
                    self.disks.notes.clear();
                    self.disks.on = switched_on(disks.unwrap_or_default());
                }
            }
            DisksMessage::Switch(uuid, on) => {
                if on {
                    self.disks.on.insert(uuid);
                } else {
                    self.disks.on.remove(&uuid);
                }
            }
            DisksMessage::Apply => {
                let changes = changes(disks.unwrap_or_default(), &self.disks.on);
                if changes.is_empty() {
                    return Task::none();
                }
                self.disks.applying = true;
                self.disks.notes.clear();
                return Task::perform(apply(changes), |result| {
                    cosmic::Action::App(Message::Disks(DisksMessage::Done(result)))
                });
            }
            DisksMessage::Done(result) => {
                self.disks.applying = false;
                let Some((success, output)) = result else {
                    return Task::none();
                };
                let (notes, windows) = disks::results(&output, disks.unwrap_or_default());
                for uuid in &windows {
                    disks::remember_windows(uuid);
                }
                self.disks.notes = notes;
                let toast = if success && self.disks.notes.is_empty() {
                    self.toast("Done.")
                } else {
                    Task::none()
                };
                // The list then shows the disks as they are now (Page::update,
                // Message::State)
                return Task::batch([toast, refresh()]);
            }
        }
        Task::none()
    }

    /// The disks read again: the switches show what is set now
    pub(super) fn disks_reread(&mut self, disks: &[Disk]) {
        if !self.disks.applying {
            self.disks.on = switched_on(disks);
        }
    }

    /// The list of disks, each with its switch, then Apply
    pub(super) fn disks_list<'a>(&'a self, disks: &'a [Disk]) -> Element<'a, Message> {
        let cosmic_theme::Spacing {
            space_xxs, space_s, ..
        } = theme::spacing();
        if disks.is_empty() {
            return settings::section()
                .add(
                    settings::item_row(vec![
                        state_icon("drive-harddisk-symbolic", false),
                        crate::common::label(tr("Other disks"), disks::summary(disks)),
                    ])
                    .spacing(space_s),
                )
                .into();
        }
        let idle = !self.disks.applying;
        let section = disks.iter().fold(settings::section(), |section, disk| {
            let icon = match disk.status {
                _ if disk.problem() => "dialog-warning-symbolic",
                Status::Encrypted { .. } => "system-lock-screen-symbolic",
                _ => "drive-harddisk-symbolic",
            };
            let control: Element<'a, Message> = if disk.switchable() {
                let uuid = disk.uuid.clone();
                widget::toggler(self.disks.on.contains(&disk.uuid))
                    .on_toggle_maybe(idle.then_some(move |on| {
                        Message::Disks(DisksMessage::Switch(uuid.clone(), on))
                    }))
                    .into()
            } else if disk.status == Status::ByHand {
                widget::space::horizontal().width(0).into()
            } else {
                text::caption(tr("Not offered")).into()
            };
            section.add(
                settings::item_row(vec![
                    state_icon(icon, disk.problem()),
                    crate::common::two_lines(
                        crate::common::row_title(disk.name.clone()).into(),
                        disk.caption(),
                    ),
                    control,
                ])
                .spacing(space_s),
            )
        });
        let changed = self.disks.on != switched_on(disks);
        let apply: Element<'a, Message> = if self.disks.applying {
            widget::row::with_capacity(2)
                .spacing(space_xxs)
                .align_y(Alignment::Center)
                .push(widget::progress_bar::indeterminate_circular().size(20.0))
                .push(text::body(tr("Working…")))
                .into()
        } else {
            widget::button::suggested(tr("Apply"))
                .on_press_maybe(
                    (changed && self.busy.is_none()).then_some(Message::Disks(DisksMessage::Apply)),
                )
                .into()
        };
        let mut column = widget::column::with_capacity(5)
            .spacing(space_s)
            .push(section);
        for note in &self.disks.notes {
            column = column.push(
                widget::row::with_capacity(2)
                    .spacing(space_xxs)
                    .align_y(Alignment::Center)
                    .push(state_icon("dialog-warning-symbolic", true))
                    .push(
                        text::body(note.as_str())
                            .wrapping(Wrapping::Word)
                            .width(Length::Fill),
                    ),
            );
        }
        column
            .push(
                text::caption(tr(
                    "They open at every startup, even before you log in, and always at the same place: Files, Steam and your apps find them. USB drives are not concerned.",
                ))
                .wrapping(Wrapping::Word)
                .width(Length::Fill),
            )
            .push(
                widget::row::with_capacity(3)
                    .spacing(space_s)
                    .align_y(Alignment::Center)
                    .push(widget::space::horizontal().width(Length::Fill))
                    .push(apply),
            )
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(uuid: &str, status: Status) -> Disk {
        Disk {
            uuid: uuid.to_owned(),
            name: uuid.to_owned(),
            size: 1 << 40,
            ssd: true,
            fstype: "ext4".to_owned(),
            status,
        }
    }

    fn on() -> Status {
        Status::On {
            path: "/var/mnt/data".to_owned(),
            open: true,
        }
    }

    /// The helper runs as root: it is only asked for the switches that
    /// changed, and never for a disk the list does not let change
    #[test]
    fn asks_only_for_the_switches_that_changed() {
        let disks = [
            disk("AAAA-1111", Status::Off),
            disk("bbbb-2222", on()),
            disk("cccc-3333", Status::Off),
            disk("dddd-4444", on()),
            disk("eeee-5555", Status::ByHand),
            disk("ffff-6666", Status::Encrypted { bitlocker: true }),
            disk("gggg-7777", Status::Windows),
        ];
        assert_eq!(
            switched_on(&disks),
            BTreeSet::from(["bbbb-2222".to_owned(), "dddd-4444".to_owned()])
        );
        // Nothing touched: nothing to do
        assert!(changes(&disks, &switched_on(&disks)).is_empty());
        // One switched on, one switched off, the two others left alone;
        // the ones without a switch are never sent, even if "wanted"
        let wanted = BTreeSet::from(
            [
                "AAAA-1111",
                "dddd-4444",
                "eeee-5555",
                "ffff-6666",
                "gggg-7777",
                "unknown",
            ]
            .map(str::to_owned),
        );
        assert_eq!(changes(&disks, &wanted), ["AAAA-1111=on", "bbbb-2222=off"]);
        assert!(changes(&[], &wanted).is_empty());
    }
}
