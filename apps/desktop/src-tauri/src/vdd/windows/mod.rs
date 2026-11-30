//! What calls Windows for VDD (the rest of `vdd` is pure).

pub mod ccd;
pub mod extended;

#[cfg(test)]
mod tests {
    use super::ccd;
    use crate::vdd;

    /// The real pinned release (downloaded): every signed file by the
    /// SignPath Foundation, issued by GlobalSign (CI's Windows job).
    #[tokio::test]
    async fn the_pinned_release_is_signed_as_expected() {
        let http = crate::updates::client().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let checked = std::sync::Mutex::new(Vec::new());
        let bytes = vdd::download(&http, &vdd::Archive::pinned()).await.unwrap();
        vdd::extract_checked(
            &bytes,
            &tmp.path().join("vdd"),
            &|path: &std::path::Path| {
                checked
                    .lock()
                    .unwrap()
                    .push(path.file_name().unwrap().to_string_lossy().into_owned());
                vdd::verify_signature(path)
            },
        )
        .unwrap();
        let mut checked = checked.into_inner().unwrap();
        checked.sort();
        assert_eq!(checked, ["MttVDD.dll", "mttvdd.cat"]);
    }

    /// Windows' display configuration is read; without VDD (CI's runner)
    /// nothing is attached, nothing changes.
    #[test]
    fn the_display_configuration_is_read() {
        let all = ccd::query(true).unwrap();
        let active = ccd::query(false).unwrap();
        eprintln!("all: {:?}\nactive: {:?}", all.views, active.views);
        if !ccd::present() {
            assert_eq!(
                ccd::attach(vdd::display::Side::Right),
                Err(ccd::Failure::Plan(vdd::display::AttachError::NotFound))
            );
            assert_eq!(ccd::detach(), Ok(false));
        }
    }
}
