// Celenn OS Tools, the toolbox (overview.rs): its search, through every tool,
// every setting inside the tools and every kind of apps, in the window's
// language or in English, without minding accents.

use super::*;

/// Every setting inside the tools that the search finds, besides the
/// tools themselves: its title, words that also find it (its caption), its
/// tool. Texts of the pages themselves, so they are already translated.
/// The kinds of apps come from apps.rs, found by their apps' names too.
const SETTINGS: &[(&str, &str, Tool)] = &[
    ("Check now", "", Tool::Update),
    ("What's new", "", Tool::Update),
    (
        "Device updates",
        "New versions of the BIOS, SSD, dock… from their makers.",
        Tool::Update,
    ),
    ("Get new features early", "", Tool::Advanced),
    ("An older version", "", Tool::Advanced),
    ("Another site", "WhatsApp, Netflix, Gmail…", Tool::WebApps),
    ("Disk space", "", Tool::Space),
    ("Trash", "", Tool::Space),
    (
        "Delete files that stayed in the trash for more than 30 days",
        "",
        Tool::Space,
    ),
    ("Warn when the disk is almost full", "", Tool::Space),
    ("Backups", "Déjà Dup", Tool::Backup),
    ("Printers and scanners", "", Tool::Print),
    ("Name", "Rename", Tool::Inside),
    ("Battery charge limit", "", Tool::Battery),
    ("NVIDIA graphics card", "", Tool::Nvidia),
    (
        "Firmware settings (BIOS/UEFI)",
        "Restart into the computer's own settings: boot order, virtualization, Secure Boot…",
        Tool::Advanced,
    ),
    (
        "Virtual machines",
        "virt-manager, to run Windows or another Linux in a window.",
        Tool::Advanced,
    ),
    (
        "FlatPark",
        "More apps in COSMIC Store, from outside Flathub. Less checked.",
        Tool::Advanced,
    ),
    (
        "Dark theme",
        "Light text on dark backgrounds. Off: the light theme.",
        Tool::Look,
    ),
    (
        "Layout",
        "Panel and dock: like the Mac. One bar at the bottom: like Windows.",
        Tool::Look,
    ),
    ("Panel and dock always visible", "", Tool::Look),
    (
        "More in Settings",
        "Accent color, wallpaper, panel, dock, fonts…",
        Tool::Look,
    ),
    ("The Celenn OS look", "", Tool::Repair),
    ("All desktop settings", "COSMIC", Tool::Repair),
    ("Apps that come with Celenn OS", "", Tool::Repair),
    ("Documentation", "", Tool::Help),
    ("Ask a question", "", Tool::Help),
    ("Report a problem", "", Tool::Help),
];

/// At most this many results, so that the page does not scroll
const RESULTS: usize = 8;

/// Lower case, without accents, so that "theme" finds "Thème"
pub(crate) fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ß' => 's',
            c => c,
        })
        .collect()
}

/// The tools and settings whose title or caption hold every word of the
/// query, in the window's language or in English
pub(super) fn search(query: &str) -> Vec<(&'static str, Tool)> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_owned).collect();
    // (Parental controls: for the parents, as its tile)
    let tools = Tool::ALL
        .into_iter()
        .filter(|tool| *tool != Tool::Parental || crate::system::is_admin())
        .map(|tool| {
            let (title, lead, _) = tool.texts();
            (title, lead, String::new(), tool)
        });
    let categories = crate::apps::CATEGORIES.iter().map(|category| {
        let names: Vec<&str> = category.tools().map(|tool| tool.name).collect();
        (
            category.title,
            category.caption,
            names.join(" "),
            Tool::Apps,
        )
    });
    tools
        .chain(
            SETTINGS
                .iter()
                .map(|(title, caption, tool)| (*title, *caption, String::new(), *tool)),
        )
        .chain(categories)
        .filter(|(title, caption, names, _)| {
            let mut haystack = fold(&format!("{} {} {title} {names}", tr(title), tr(caption)));
            if !caption.is_empty() {
                haystack.push(' ');
                haystack.push_str(&fold(caption));
            }
            words.iter().all(|word| haystack.contains(word.as_str()))
        })
        .map(|(title, _, _, tool)| (title, tool))
        .take(RESULTS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_accents() {
        assert_eq!(fold("Thème Sombre"), "theme sombre");
    }

    #[test]
    fn finds_settings() {
        let pages = |query| {
            search(query)
                .into_iter()
                .map(|(_, page)| page)
                .collect::<Vec<_>>()
        };
        assert_eq!(pages("steam"), [Tool::Apps]);
        assert!(pages("dark").contains(&Tool::Look));
        assert!(pages("BIOS").contains(&Tool::Advanced));
        assert!(pages("backup").contains(&Tool::Backup));
        assert_eq!(pages("rename"), [Tool::Inside]);
        assert!(pages("nothing like this").is_empty());
        // Every word counts
        assert_eq!(search("battery limit").len(), 1);
    }
}
