//! `vdd_settings.xml`, written by the elevated install before the device
//! exists, so the driver never starts at its default 800×600.
//!
//! The driver (`MttVDD/Driver.cpp`, `loadSettings`) reads it from
//! `C:\VirtualDisplayDriver`, or from the folder named by the registry
//! value `HKLM\SOFTWARE\MikeTheTech\VirtualDisplayDriver\VDDPATH`. Each
//! `g_refresh_rate` is added to every resolution, so only 60 is listed:
//! one monitor, one mode, which is also the only one Win+P can pick.

/// The virtual monitor's size: the tablet's 1920×1200 picture area in
/// 16:10, the size the stream is encoded at (no scaling, no bars).
pub const WIDTH: u32 = 1728;
pub const HEIGHT: u32 = 1080;
pub const REFRESH: u32 = 60;

/// The default folder of the settings.
pub const DEFAULT_DIR: &str = r"C:\VirtualDisplayDriver";
/// The registry key and value that may move it.
pub const REGISTRY_KEY: &str = r"SOFTWARE\MikeTheTech\VirtualDisplayDriver";
pub const REGISTRY_VALUE: &str = "VDDPATH";
/// The file name.
pub const FILE: &str = "vdd_settings.xml";

/// The whole file: the release's own options (logging off, the hardware
/// cursor on: Desktop Duplication then hands the pointer's shape over,
/// drawn by `screen/picture.rs`), one monitor, one mode.
#[must_use]
pub fn xml() -> String {
    format!(
        "<?xml version='1.0' encoding='utf-8'?>
<!-- Written by Padboard: one monitor at {WIDTH}x{HEIGHT} @ {REFRESH} Hz, the size of the tablet's picture. -->
<vdd_settings>
    <monitors>
        <count>1</count>
    </monitors>
    <gpu>
        <friendlyname>default</friendlyname>
    </gpu>
    <global>
        <g_refresh_rate>{REFRESH}</g_refresh_rate>
    </global>
    <resolutions>
        <resolution>
            <width>{WIDTH}</width>
            <height>{HEIGHT}</height>
            <refresh_rate>{REFRESH}</refresh_rate>
        </resolution>
    </resolutions>
    <options>
        <CustomEdid>false</CustomEdid>
        <PreventSpoof>false</PreventSpoof>
        <EdidCeaOverride>false</EdidCeaOverride>
        <HardwareCursor>true</HardwareCursor>
        <SDR10bit>false</SDR10bit>
        <HDRPlus>false</HDRPlus>
        <logging>false</logging>
        <debuglogging>false</debuglogging>
    </options>
</vdd_settings>
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads the file as the driver does: the text of each element, by
    /// local name, in order.
    fn texts(xml: &str) -> Vec<(String, String)> {
        use quick_xml::events::Event;
        let mut reader = quick_xml::Reader::from_str(xml);
        reader.config_mut().trim_text(true);
        let mut current = String::new();
        let mut out = Vec::new();
        loop {
            match reader.read_event().unwrap() {
                Event::Start(e) => {
                    current =
                        String::from_utf8_lossy(e.local_name().into_inner().as_ref()).into_owned();
                }
                Event::Text(t) => {
                    out.push((current.clone(), t.xml10_content().trim().to_owned()));
                }
                Event::Eof => return out,
                _ => {}
            }
        }
    }

    #[test]
    fn one_monitor_one_mode() {
        let texts = texts(&xml());
        let values = |name: &str| -> Vec<&str> {
            texts
                .iter()
                .filter(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
                .collect()
        };
        assert_eq!(values("count"), ["1"]);
        assert_eq!(values("width"), ["1728"]);
        assert_eq!(values("height"), ["1080"]);
        assert_eq!(values("refresh_rate"), ["60"]);
        // Added to every resolution by the driver: 60 only.
        assert_eq!(values("g_refresh_rate"), ["60"]);
        assert_eq!(values("friendlyname"), ["default"]);
        assert_eq!(values("logging"), ["false"]);
        assert_eq!(values("HardwareCursor"), ["true"]);
    }

    #[test]
    fn the_size_is_the_streams() {
        // 16:10 like the tablet, and even (NV12 and H.264 need it).
        assert_eq!(WIDTH * 10, HEIGHT * 16);
        assert_eq!((WIDTH % 2, HEIGHT % 2), (0, 0));
    }
}
