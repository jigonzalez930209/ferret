//! The pictures of the video of the web page (`scripts/tour.sh`). It does nothing unless
//! `FERRET_TOUR` names the folder where to leave them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;
use ferret_core::settings::ViewMode;

fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..80 {
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run(h: &mut Harness<'_, App>, command: Command) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, command);
    settle(h);
}

fn shot(h: &mut Harness<'_, App>, out: &Path, name: &str) {
    // Nothing under the pointer, that would say what it is.
    if !name.ends_with("menu") {
        h.input_mut().events.push(egui::Event::PointerGone);
    }
    settle(h);
    h.render().unwrap().save(out.join(format!("{name}.png"))).unwrap();
}

/// A home with things that are nobody's.
fn home(work: &Path) {
    for dir in ["Documents", "Music", "Pictures", "Projects/website", "Projects/notes"] {
        fs::create_dir_all(work.join(dir)).unwrap();
    }
    let text = "# Trip to the mountains\n\n- Tickets\n- Boots\n- A map\n\nWe leave on Friday.\n";
    fs::write(work.join("Trip.md"), text).unwrap();
    fs::write(work.join("Budget.csv"), "item,price\ntrain,42\nhostel,60\n").unwrap();
    fs::write(work.join("Documents/Letter.txt"), "Dear neighbour,\n").unwrap();
    fs::write(work.join("Projects/website/index.html"), "<h1>Hello</h1>\n").unwrap();
    for (dir, size) in [("Music", 900_000), ("Projects/notes", 120_000), ("Documents", 300_000)] {
        fs::write(work.join(dir).join("archive.bin"), vec![0u8; size]).unwrap();
    }
    let colors: [[u8; 3]; 6] = [
        [46, 134, 193],
        [39, 174, 96],
        [211, 84, 0],
        [142, 68, 173],
        [241, 196, 15],
        [192, 57, 43],
    ];
    for (n, [r, g, b]) in colors.into_iter().enumerate() {
        let picture = image::RgbImage::from_fn(640, 480, |x, y| {
            let shade = |c: u8| (u32::from(c) * (480 + x / 2) / (480 + y)).min(255) as u8;
            image::Rgb([shade(r), shade(g), shade(b)])
        });
        picture
            .save(work.join("Pictures").join(format!("Holiday {}.png", n + 1)))
            .unwrap();
    }
}

#[test]
fn the_pictures_of_the_video() {
    let Ok(out) = std::env::var("FERRET_TOUR").map(PathBuf::from) else {
        return;
    };
    fs::create_dir_all(&out).unwrap();
    let tmp = PathBuf::from(std::env::var("HOME").unwrap());
    home(&tmp);
    let (work, config) = (tmp.clone(), tmp.join(".config/ferret-rs"));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .build_eframe(move |cc| {
            let mut app = App::with_config_dir(&cc.egui_ctx, Some(work), Some(config));
            app.settings.discover_servers = false;
            app.settings.show_preview = true;
            app.settings.welcomed = true;
            // The drives of whoever makes it are not shown.
            app.settings.sidebar_sections.devices = false;
            app
        });
    settle(&mut h);
    h.get_by_label("Trip.md").click();
    shot(&mut h, &out, "1-preview");
    run(
        &mut h,
        Command::Go(ferret_app::tab::Location::Dir(tmp.join("Pictures"))),
    );
    run(&mut h, Command::SetView(ViewMode::Grid));
    h.get_by_label("Holiday 2.png").click();
    shot(&mut h, &out, "2-grid");
    run(&mut h, Command::Go(ferret_app::tab::Location::Dir(tmp.clone())));
    run(&mut h, Command::SetView(ViewMode::Columns));
    shot(&mut h, &out, "3-columns");
    run(&mut h, Command::SetView(ViewMode::Map));
    shot(&mut h, &out, "4-map");
    run(&mut h, Command::SetView(ViewMode::List));
    h.get_by_label("Budget.csv").click_secondary();
    shot(&mut h, &out, "5-menu");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    run(&mut h, Command::CommandPalette);
    shot(&mut h, &out, "6-palette");
}
