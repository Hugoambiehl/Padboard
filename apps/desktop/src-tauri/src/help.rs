//! Pages the app links to (user guides, Google's Platform-Tools). Built here, never taken from
//! the UI: the page only names a topic.

use serde::Deserialize;

/// The user guides, as published in the repository.
const DOCS: &str = "https://github.com/Hugoambiehl/Padboard/blob/main/docs";

/// What the user needs help with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HelpTopic {
    /// An antivirus blocked the installer of an update.
    Antivirus,
    /// `adb devices` does not see the tablet on Windows.
    UsbDriver,
    /// The license of Google's Platform-Tools.
    SdkLicense,
    /// Google's Platform-Tools page (to download them by hand).
    PlatformTools,
    /// Virtual Display Driver's project (the extended screen).
    VddProject,
    /// Its licenses (MIT, parts MS-PL).
    VddLicense,
    /// The extended screen: its rescue when the virtual screen stays active.
    ExtendedScreen,
    /// ViGEmBus's project (the virtual game controller on Windows, #41).
    VigemProject,
    /// Its license (BSD-3-Clause).
    VigemLicense,
    /// The virtual game controller on Windows: its driver, its removal.
    GamepadDriver,
    /// The Discord integration's guide (#92).
    Discord,
    /// Discord's developer portal, where the user creates the application.
    DiscordPortal,
    /// The F1 25 telemetry guide (#40).
    F1,
}

/// Where Discord applications are created.
pub const DISCORD_PORTAL: &str = "https://discord.com/developers/applications";

impl HelpTopic {
    #[cfg(test)]
    const ALL: &[Self] = &[
        Self::Antivirus,
        Self::UsbDriver,
        Self::ExtendedScreen,
        Self::GamepadDriver,
    ];

    /// The page answering it.
    #[must_use]
    pub fn url(self) -> String {
        let page = match self {
            Self::Antivirus => "install-windows.md#if-your-antivirus-blocks-padboard",
            Self::UsbDriver => "install-windows.md#if-adb-does-not-see-the-tablet",
            Self::SdkLicense => return crate::platform_tools::LICENSE_URL.to_owned(),
            Self::PlatformTools => return crate::platform_tools::PAGE_URL.to_owned(),
            Self::VddProject => return crate::vdd::PROJECT_URL.to_owned(),
            Self::VddLicense => return format!("{}/blob/master/LICENSE", crate::vdd::PROJECT_URL),
            Self::ExtendedScreen => "install-windows.md#the-extended-screen",
            Self::VigemProject => return crate::vigem::PROJECT_URL.to_owned(),
            Self::VigemLicense => {
                return format!("{}/blob/master/LICENSE", crate::vigem::PROJECT_URL);
            }
            Self::GamepadDriver => "install-windows.md#the-virtual-game-controller",
            Self::Discord => "discord.md",
            Self::DiscordPortal => return DISCORD_PORTAL.to_owned(),
            Self::F1 => "f1.md",
        };
        format!("{DOCS}/{page}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discord_guide_exists() {
        assert!(include_str!("../../../../docs/discord.md").starts_with("# Discord"));
        assert!(HelpTopic::Discord.url().ends_with("/discord.md"));
        assert!(include_str!("../../../../docs/f1.md").starts_with("# F1 25"));
        assert!(HelpTopic::F1.url().ends_with("/f1.md"));
    }

    /// The anchors are the headings of docs/install-windows.md.
    #[test]
    fn help_pages_exist() {
        let guide = include_str!("../../../../docs/install-windows.md");
        for topic in HelpTopic::ALL {
            let url = topic.url();
            let anchor = url.rsplit_once('#').unwrap().1;
            let found = guide.lines().any(|line| {
                line.strip_prefix("## ").is_some_and(|heading| {
                    heading
                        .to_lowercase()
                        .chars()
                        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
                        .collect::<String>()
                        .replace(' ', "-")
                        == anchor
                })
            });
            assert!(found, "no heading for #{anchor} in install-windows.md");
        }
    }
}
