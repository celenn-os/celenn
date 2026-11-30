// Which Sterenn OS image runs, and whether it suits the computer's graphics
// card: shared by the tour (system.rs) and Tools (more.rs)

use std::path::Path;

const IMAGE_INFO: &str = "/usr/share/ublue-os/image-info.json";

/// The version of Sterenn OS that runs ("45.20261128.1", IMAGE_VERSION of
/// os-release), None when unknown
pub fn image_version() -> Option<String> {
    std::fs::read_to_string("/usr/lib/os-release")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("IMAGE_VERSION="))
        .map(|version| version.trim_matches('"').to_owned())
        .filter(|version| !version.is_empty())
}

/// "sterenn" or "sterenn-nvidia", the image names (empty when unknown)
pub fn image_name() -> String {
    std::fs::read_to_string(IMAGE_INFO)
        .ok()
        .and_then(|info| name_in(&info))
        .unwrap_or_default()
}

/// The image name in the image's own description (image-info.json)
fn name_in(info: &str) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(info)
        .ok()?
        .get("image-name")?
        .as_str()
        .map(str::to_owned)
}

/// An NVIDIA graphics card: Some(whether the NVIDIA edition runs); None
/// without one
pub fn nvidia() -> Option<bool> {
    nvidia_card(Path::new("/sys/bus/pci/devices")).then(|| image_name().ends_with("-nvidia"))
}

/// Whether one of the computer's devices (the folders of /sys/bus/pci/
/// devices) is an NVIDIA graphics card
fn nvidia_card(devices: &Path) -> bool {
    let read = |dir: &Path, name: &str| {
        std::fs::read_to_string(dir.join(name))
            .map(|value| value.trim().to_owned())
            .unwrap_or_default()
    };
    std::fs::read_dir(devices)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let dir = entry.path();
            // Class 0x03xxxx: display controller (VGA, 3D)
            read(&dir, "vendor") == "0x10de" && read(&dir, "class").starts_with("0x03")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_image_name() {
        let info = r#"{"image-name": "sterenn-nvidia", "image-vendor": "sterenn-os", "fedora-version": "45"}"#;
        assert_eq!(name_in(info).as_deref(), Some("sterenn-nvidia"));
        assert_eq!(name_in(r#"{"image-name": 3}"#), None);
        assert_eq!(name_in("{}"), None);
        assert_eq!(name_in("not JSON"), None);
    }

    /// Only a graphics card counts: not the sound of an NVIDIA card (its
    /// HDMI output), not another maker's card
    #[test]
    fn finds_an_nvidia_graphics_card() {
        let base = std::env::temp_dir().join(format!("sterenn-edition-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let device = |computer: &str, address: &str, vendor: &str, class: &str| {
            let dir = base.join(computer).join(address);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("vendor"), format!("{vendor}\n")).unwrap();
            std::fs::write(dir.join("class"), format!("{class}\n")).unwrap();
        };
        device("desktop", "0000:00:1f.3", "0x8086", "0x040300");
        device("desktop", "0000:01:00.0", "0x10de", "0x030000");
        device("desktop", "0000:01:00.1", "0x10de", "0x040300");
        assert!(nvidia_card(&base.join("desktop")));
        // A laptop with two cards: the NVIDIA one is a "3D controller"
        device("laptop", "0000:00:02.0", "0x8086", "0x030000");
        device("laptop", "0000:01:00.0", "0x10de", "0x030200");
        assert!(nvidia_card(&base.join("laptop")));
        device("intel", "0000:00:02.0", "0x8086", "0x030000");
        assert!(!nvidia_card(&base.join("intel")));
        device("amd", "0000:03:00.0", "0x1002", "0x030000");
        // An NVIDIA network or sound device alone
        device("amd", "0000:04:00.0", "0x10de", "0x040300");
        assert!(!nvidia_card(&base.join("amd")));
        assert!(!nvidia_card(&base.join("no such folder")));
        let _ = std::fs::remove_dir_all(&base);
    }
}
