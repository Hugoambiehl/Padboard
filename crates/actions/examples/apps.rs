//! Lists the installed applications as the editor's picker shows them
//! (#47): `cargo run -p padboard-actions --example apps [-- --icons DIR]`
//! (writes each icon found into DIR).

use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let icons = match (args.next().as_deref(), args.next()) {
        (Some("--icons"), Some(dir)) => Some(PathBuf::from(dir)),
        (None, _) => None,
        _ => {
            eprintln!("usage: apps [--icons DIR]");
            std::process::exit(2);
        }
    };
    let started = std::time::Instant::now();
    let apps = padboard_actions::apps::installed_apps();
    for (i, app) in apps.iter().enumerate() {
        let icon = app.icon.as_ref().map_or_else(
            || "no icon".to_owned(),
            |icon| format!("{}, {} bytes", icon.mime, icon.bytes.len()),
        );
        println!("{}\t{}\t({icon})", app.name, app.target);
        if let (Some(dir), Some(icon)) = (&icons, &app.icon) {
            let ext = if icon.mime == "image/png" {
                "png"
            } else {
                "svg"
            };
            std::fs::create_dir_all(dir).expect("icons folder");
            std::fs::write(dir.join(format!("{i:03}.{ext}")), &icon.bytes).expect("icon");
        }
    }
    let with_icon = apps.iter().filter(|a| a.icon.is_some()).count();
    eprintln!(
        "{} applications, {with_icon} with an icon, in {:?}",
        apps.len(),
        started.elapsed()
    );
}
