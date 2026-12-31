//! The official plugins that do things with files, in the real app and in their sandbox:
//! from the menu to the new file. Run by `scripts/test-official-plugins.sh`; with
//! `FERRET_SHOTS=folder` it also saves pictures.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crisol::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ferret_app::App;
use ferret_app::commands::Command;

fn wait(h: &mut Harness<'_, App>, what: &str, done: impl Fn(&App) -> bool) {
    for _ in 0..3000 {
        h.step();
        if done(h.state()) {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let shown: Vec<_> = h
        .state()
        .plugin_windows
        .iter()
        .map(|w| (&w.title, &w.text, format!("{:?}", w.blocks)))
        .collect();
    panic!("waiting for {what}: {shown:?}");
}

fn shot(h: &mut Harness<'_, App>, name: &str) {
    if let Some(out) = std::env::var_os("FERRET_SHOTS") {
        h.run_steps(20);
        let file = Path::new(&out).join(format!("{name}.png"));
        h.render().unwrap().save(file).unwrap();
    }
}

/// The list is read in the background, and a busy computer takes its time.
fn wait_for(h: &mut Harness<'_, App>, label: &str) {
    for _ in 0..3000 {
        h.step();
        if h.query_all_by_label(label).next().is_some() {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{label} is not in the window");
}

/// The row of a file. The previewer, to its right, has the name too.
fn row<'a>(h: &'a Harness<'_, App>, file: &'a str) -> egui_kittest::Node<'a> {
    h.get_all_by_label(file).find(|n| n.rect().left() < 1000.0).unwrap()
}

/// Selects the files and clicks an entry of their menu.
fn choose(h: &mut Harness<'_, App>, files: &[&str], entry: &str) {
    for (n, file) in files.iter().enumerate() {
        wait_for(h, file);
        let label = row(h, file);
        if n == 0 {
            label.click();
        } else {
            label.click_modifiers(egui::Modifiers::COMMAND);
        }
        h.run_steps(5);
    }
    row(h, files[0]).click_secondary();
    h.run_steps(10);
    shot(h, &format!("menu-{}", files[0]));
    // A long menu keeps what a plugin offers at its side: the search of the menu finds it.
    if h.query_by_label(entry).is_none() {
        h.event(egui::Event::Text(entry.to_owned()));
        h.run_steps(5);
    }
    h.get_by_label(entry).click();
    h.run_steps(5);
    // The first time, a plugin that writes asks for it.
    if h.query_by_label("Allow").is_some() {
        h.get_by_label("Allow").click();
        h.run_steps(5);
    }
}

fn close(h: &mut Harness<'_, App>) {
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert!(h.state().plugin_windows.is_empty());
}

#[test]
#[ignore = "needs the official plugins: scripts/test-official-plugins.sh"]
fn from_the_menu_to_the_new_file() {
    let folder = |var: &str| PathBuf::from(std::env::var_os(var).expect("run scripts/test-official-plugins.sh"));
    let stage = folder("FERRET_OFFICIAL_STAGE");
    let fixtures = folder("FERRET_OFFICIAL_FIXTURES");
    // In the temporary folder, which a sandboxed plugin only sees when it is asked.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("files");
    fs::create_dir_all(&root).unwrap();
    fs::copy(fixtures.join("ticket.png"), root.join("ticket.png")).unwrap();
    fs::copy(fixtures.join("bill.xsig"), root.join("bill-1.xsig")).unwrap();
    fs::copy(fixtures.join("bill.xsig"), root.join("bill-2.xsig")).unwrap();
    fs::copy(fixtures.join("signed.jpg"), root.join("signed.jpg")).unwrap();
    fs::copy(fixtures.join("sample.mp4"), root.join("film.mp4")).unwrap();
    fs::write(root.join("one.txt"), "apple\nkiwi\n").unwrap();
    fs::write(root.join("two.txt"), "apple\nkiwi and pear\n").unwrap();
    let (cfg, start) = (tmp.path().join("cfg"), root.clone());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_eframe(move |cc| App::with_config_dir(&cc.egui_ctx, Some(start), Some(cfg)));
    let (plugins, errors) = ferret_plugins::discover(std::slice::from_ref(&stage));
    assert!(errors.is_empty(), "{errors:?}");
    let app = h.state_mut();
    app.settings.enabled_plugins = plugins.iter().map(|p| p.manifest.id.clone()).collect();
    app.plugins = plugins;
    app.apply_plugin_policies();
    h.run_steps(20);
    let ctx = h.ctx.clone();

    // The text of a picture, marked on it, and a file with it.
    choose(&mut h, &["ticket.png"], "Read the Text");
    wait(&mut h, "the text", |a| {
        a.preview.lightbox_open && a.lightbox.texts.text().contains("TOTAL")
    });
    shot(&mut h, "ocr");
    h.get_by_label("Save as a Text File").click();
    let text = root.join("ticket.txt");
    wait(&mut h, "the text file", |_| text.is_file());
    assert!(fs::read_to_string(&text).unwrap().contains("TOTAL"));
    shot(&mut h, "ocr-saved");
    h.key_press(egui::Key::Escape);
    h.run_steps(30);
    assert!(!h.state().preview.lightbox_open);

    // A PDF with the picture, twice, and one with both.
    for name in ["ticket.pdf", "ticket (2).pdf"] {
        choose(&mut h, &["ticket.png"], "Create PDF from Images");
        wait(&mut h, name, |_| root.join(name).is_file());
        h.run_steps(30);
    }
    h.state_mut().handle(&ctx, Command::Refresh);
    h.run_steps(60);
    let before = fs::read_dir(&root).unwrap().count();
    choose(&mut h, &["ticket.pdf", "ticket (2).pdf"], "PDF Tools…");
    wait(&mut h, "the tools", |a| !a.plugin_windows.is_empty());
    shot(&mut h, "pdf-tools-two");
    h.get_by_label("Merge").click();
    wait(&mut h, "the merged PDF", |_| {
        fs::read_dir(&root).unwrap().count() > before
    });
    shot(&mut h, "pdf-merged");
    h.key_press(egui::Key::Escape);
    h.run_steps(5);

    // With one, all its tools; the pages are asked for.
    h.state_mut().handle(&ctx, Command::Refresh);
    h.run_steps(60);
    let before = fs::read_dir(&root).unwrap().count();
    choose(&mut h, &["ticket.pdf"], "PDF Tools…");
    wait(&mut h, "the tools", |a| !a.plugin_windows.is_empty());
    shot(&mut h, "pdf-tools");
    h.get_by_label("Extract Pages…").click();
    h.run_steps(5);
    shot(&mut h, "pdf-ask");
    h.state_mut().plugin_ask.as_mut().unwrap().1 = "1".into();
    h.run_steps(3);
    h.get_by_label("Accept").click();
    wait(&mut h, "the extracted page", |_| {
        fs::read_dir(&root).unwrap().count() > before
    });
    h.key_press(egui::Key::Escape);
    h.run_steps(5);

    // Two invoices as a table.
    h.state_mut().handle(&ctx, Command::Refresh);
    h.run_steps(60);
    choose(&mut h, &["bill-1.xsig", "bill-2.xsig"], "Electronic Invoices…");
    wait(&mut h, "the invoices", |a| !a.plugin_windows.is_empty());
    shot(&mut h, "bills");
    h.get_by_label("Save as an Excel Table").click();
    let book = root.join("Invoices.xlsx");
    wait(&mut h, "the workbook", |_| book.is_file());
    assert!(fs::read(&book).unwrap().starts_with(b"PK"));
    close(&mut h);

    // What changes between two files.
    h.state_mut().handle(&ctx, Command::Refresh);
    h.run_steps(60);
    choose(&mut h, &["one.txt", "two.txt"], "Compare These Two Files");
    wait(&mut h, "the changes", |a| {
        a.plugin_windows
            .last()
            .is_some_and(|w| format!("{:?}", w.blocks).contains("pear"))
    });
    shot(&mut h, "compare");
    close(&mut h);

    // Who signed a picture.
    choose(&mut h, &["signed.jpg"], "Where Does It Come From?");
    wait(&mut h, "the origin", |a| {
        a.plugin_windows
            .last()
            .is_some_and(|w| format!("{:?}", w.blocks).contains("C2PA Test Signing Cert"))
    });
    shot(&mut h, "origin");
    close(&mut h);

    // A file under a password.
    choose(&mut h, &["one.txt"], "Encrypt with a Password…");
    h.state_mut().plugin_ask.as_mut().unwrap().1 = "a long password".into();
    h.run_steps(3);
    shot(&mut h, "encrypt-ask");
    h.get_by_label("Accept").click();
    let locked = root.join("one.txt.age");
    wait(&mut h, "the encrypted file", |_| locked.is_file());
    assert!(fs::read(&locked).unwrap().starts_with(b"age-encryption.org/v1"));
    h.run_steps(30);
    h.key_press(egui::Key::Escape);
    h.run_steps(5);

    // A model of the computer, or how to get one. In a hurry: a real one takes its time.
    choose(&mut h, &["two.txt"], "Summarize");
    wait(&mut h, "the assistant", |a| !a.plugin_windows.is_empty());
    shot(&mut h, "assistant");
    close(&mut h);

    // The sound of a video.
    if std::process::Command::new("ffmpeg").arg("-version").output().is_err() {
        return;
    }
    h.state_mut().handle(&ctx, Command::Refresh);
    h.run_steps(60);
    choose(&mut h, &["film.mp4"], "Video and Audio Tools…");
    wait(&mut h, "the video tools", |a| !a.plugin_windows.is_empty());
    shot(&mut h, "media");
    h.get_by_label("Save the Sound (MP3)").click();
    let sound = root.join("film.mp3");
    wait(&mut h, "the sound", |_| sound.is_file());
    h.run_steps(30);
    h.key_press(egui::Key::Escape);
    h.run_steps(5);

    // The first time, with which model it listens. None is downloaded here.
    h.state_mut().handle(&ctx, Command::Refresh);
    h.run_steps(60);
    choose(&mut h, &["film.mp4"], "Make Subtitles");
    wait(&mut h, "the models", |a| !a.plugin_windows.is_empty());
    h.get_by_label("Balanced");
    assert_eq!(h.query_all_by_label("Use It").count(), 4);
    shot(&mut h, "transcribe");
    close(&mut h);
}
