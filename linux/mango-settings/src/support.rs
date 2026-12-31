//! The Support page, the same as in the Windows edition: the ways to fund the project (with a UPI code), other ways to
//! help, and the people who have contributed. The funding links and contributors come from the project's GitHub
//! repository, so they stay current without a new release; they are cached and have fallbacks when offline.

use std::{path::PathBuf, process::Command};

use gtk4::{self as gtk, cairo, gio, glib, prelude::*};

const REPO: &str = "https://github.com/guruswarupa/MangoUI";
const FUNDING_URL: &str = "https://raw.githubusercontent.com/guruswarupa/MangoUI/main/.github/FUNDING.yml";
const CONTRIBUTORS_URL: &str = "https://api.github.com/repos/guruswarupa/MangoUI/contributors?per_page=100";
const UPI_ID: &str = "msgswarupa@oksbi";
const UPI_PAYLOAD: &str = "upi://pay?pa=msgswarupa@oksbi&pn=Guru%20Swarupa&cu=INR";

struct Contributor {
    login: String,
    profile: String,
    avatar: Option<PathBuf>,
    contributions: u64,
}

fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("mango")
        .join("support")
}

/// Downloads `url` into the cache and returns the file; offline, the copy saved last time.
fn fetch(name: &str, url: &str) -> Option<PathBuf> {
    let dir = cache_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join(name);
    let part = dir.join(format!("{name}.part"));
    let fetched = Command::new("curl").args(["-fsSL", "--max-time", "12", "-A", "Mango OS", "-o"]).arg(&part).arg(url).status().is_ok_and(|s| s.success());
    if fetched {
        let _ = std::fs::rename(&part, &file);
    } else {
        let _ = std::fs::remove_file(&part);
    }
    file.is_file().then_some(file)
}

/// The "platform: name" lines of a FUNDING.yml, as (title, address).
fn parse_funding(yaml: &str) -> Vec<(String, String)> {
    const PLATFORMS: [(&str, &str, &str); 6] = [
        ("github", "GitHub Sponsors", "https://github.com/sponsors/"),
        ("buy_me_a_coffee", "Buy Me a Coffee", "https://buymeacoffee.com/"),
        ("ko_fi", "Ko-fi", "https://ko-fi.com/"),
        ("patreon", "Patreon", "https://www.patreon.com/"),
        ("open_collective", "Open Collective", "https://opencollective.com/"),
        ("liberapay", "Liberapay", "https://liberapay.com/"),
    ];
    let mut links = Vec::new();
    for line in yaml.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let Some((_, title, base)) = PLATFORMS.iter().find(|(k, _, _)| *k == key.trim()) else { continue };
        let value = value.split(" #").next().unwrap_or("");
        for name in value.trim().trim_matches(['[', ']']).split(',') {
            let name = name.trim().trim_matches(['"', '\'']);
            if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)) {
                links.push((title.to_string(), format!("{base}{name}")));
            }
        }
    }
    links
}

fn funding() -> Vec<(String, String)> {
    let links = fetch("funding.yml", FUNDING_URL).and_then(|f| std::fs::read_to_string(f).ok()).map(|t| parse_funding(&t)).unwrap_or_default();
    if links.is_empty() { parse_funding("github: guruswarupa\nbuy_me_a_coffee: guruswarupa") } else { links }
}

/// (login, profile, avatar address, contributions) of the people in GitHub's answer, most active first, bots left out.
fn parse_contributors(json: &str) -> Vec<(String, String, String, u64)> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str(json) else { return Vec::new() };
    let mut people: Vec<_> = list
        .iter()
        .filter(|c| c["type"].as_str() != Some("Bot"))
        .filter_map(|c| {
            let login = c["login"].as_str()?.to_string();
            let profile = c["html_url"].as_str()?.to_string();
            Some((login, profile, c["avatar_url"].as_str().unwrap_or("").to_string(), c["contributions"].as_u64().unwrap_or(0)))
        })
        .collect();
    people.sort_by_key(|p| std::cmp::Reverse(p.3));
    people
}

fn contributors() -> Option<Vec<Contributor>> {
    let json = std::fs::read_to_string(fetch("contributors.json", CONTRIBUTORS_URL)?).ok()?;
    let people = parse_contributors(&json).into_iter().map(|(login, profile, avatar, contributions)| {
        // Pictures only from GitHub, saved under a name that can't leave the cache folder.
        let trusted = avatar.strip_prefix("https://").and_then(|a| a.split('/').next()).is_some_and(|host| host.ends_with(".githubusercontent.com"));
        let name: String = login.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        let avatar = trusted.then(|| fetch(&format!("{name}.img"), &avatar)).flatten();
        Contributor { login, profile, avatar, contributions }
    });
    Some(people.collect())
}

fn open(uri: &str) {
    if uri.starts_with("https://") {
        if let Err(e) = gio::AppInfo::launch_default_for_uri(uri, None::<&gio::AppLaunchContext>) {
            eprintln!("mango-settings: could not open {uri}: {e}");
        }
    }
}

fn link_button(title: &str, uri: String) -> gtk::Button {
    let b = gtk::Button::with_label(title);
    b.add_css_class("flat-btn");
    b.connect_clicked(move |_| open(&uri));
    b
}

fn flow(max_per_line: u32) -> gtk::FlowBox {
    let f = gtk::FlowBox::new();
    f.set_selection_mode(gtk::SelectionMode::None);
    f.set_column_spacing(6);
    f.set_row_spacing(6);
    f.set_max_children_per_line(max_per_line);
    f.set_halign(gtk::Align::Start);
    f
}

fn section() -> gtk::Box {
    let c = gtk::Box::new(gtk::Orientation::Vertical, 8);
    c.add_css_class("card");
    c.add_css_class("support-card");
    c
}

/// The UPI code, drawn here on this computer so that no outside service sees it.
fn upi_code() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(176).content_height(176).valign(gtk::Align::Start).build();
    let code = qrcode::QrCode::new(UPI_PAYLOAD).ok();
    area.set_draw_func(move |_, cr: &cairo::Context, w, h| {
        let Some(code) = &code else { return };
        let size = w.min(h) as f64;
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(0.0, 0.0, size, size);
        let _ = cr.fill();
        // four blank squares on each side, so that cameras can find the code
        let modules = code.width();
        let cell = size / (modules + 8) as f64;
        cr.set_antialias(cairo::Antialias::None);
        cr.set_source_rgb(0.0, 0.0, 0.0);
        for y in 0..modules {
            for x in 0..modules {
                if code[(x, y)] == qrcode::Color::Dark {
                    cr.rectangle((x + 4) as f64 * cell, (y + 4) as f64 * cell, cell, cell);
                }
            }
        }
        let _ = cr.fill();
    });
    area
}

fn upi_block() -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    line.append(&upi_code());
    let text = gtk::Box::new(gtk::Orientation::Vertical, 6);
    text.set_valign(gtk::Align::Center);
    text.set_hexpand(true);
    text.append(&crate::label("Pay with UPI", "support-heading"));
    text.append(&crate::label("Scan the code with any UPI app (Google Pay, PhonePe, Paytm, BHIM and others) and choose your own amount.", "row-sub"));
    text.append(&crate::label("UPI ID", "row-sub"));
    let id = crate::label(UPI_ID, "row-title");
    id.set_selectable(true);
    text.append(&id);
    let copy = gtk::Button::with_label("Copy UPI ID");
    copy.add_css_class("flat-btn");
    copy.set_halign(gtk::Align::Start);
    copy.connect_clicked(|b| {
        b.clipboard().set_text(UPI_ID);
        b.set_label(&mango_core::loc::tr("Copied"));
    });
    text.append(&copy);
    line.append(&text);
    line
}

fn contributor_tile(c: &Contributor) -> gtk::Button {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 4);
    body.set_size_request(116, -1);
    let picture = match &c.avatar {
        Some(file) => gtk::Image::from_file(file),
        None => gtk::Image::from_icon_name("avatar-default-symbolic"),
    };
    picture.set_pixel_size(56);
    picture.set_halign(gtk::Align::Center);
    picture.set_overflow(gtk::Overflow::Hidden);
    picture.add_css_class("avatar");
    body.append(&picture);
    let name = gtk::Label::new(Some(&c.login));
    name.set_ellipsize(gtk::pango::EllipsizeMode::End);
    name.set_max_width_chars(14);
    body.append(&name);
    let count = if c.contributions == 1 {
        mango_core::loc::tr("1 contribution")
    } else {
        mango_core::loc::tr("{0} contributions").replace("{0}", &c.contributions.to_string())
    };
    let count = gtk::Label::new(Some(&count));
    count.add_css_class("row-sub");
    body.append(&count);
    let tile = gtk::Button::new();
    tile.set_child(Some(&body));
    tile.add_css_class("icon-btn");
    tile.set_tooltip_text(Some(&c.profile));
    let profile = c.profile.clone();
    tile.connect_clicked(move |_| open(&profile));
    tile
}

pub fn page() -> gtk::Box {
    let p = crate::page("Support");

    let give = section();
    give.append(&crate::label("Mango OS is free and open source", "support-heading"));
    give.append(&crate::label("It is built in spare time, with no ads and no tracking. If Mango OS makes your desktop nicer, you can help keep it going with a contribution. Every bit helps with development and new features.", "row-sub"));
    let links = flow(6);
    give.append(&links);
    let line = gtk::Separator::new(gtk::Orientation::Horizontal);
    line.set_margin_top(6);
    line.set_margin_bottom(6);
    give.append(&line);
    give.append(&upi_block());
    crate::group(&p, "Support Mango OS", &give);

    let help = section();
    help.append(&crate::label("Money isn't the only way. A star, a bug report or a pull request helps just as much.", "row-sub"));
    let ways = flow(3);
    for (title, path) in [("Star on GitHub", ""), ("Report a Bug or Suggest an Idea", "/issues/new/choose"), ("Contribute Code", "/blob/main/CONTRIBUTING.md")] {
        ways.append(&link_button(title, format!("{REPO}{path}")));
    }
    help.append(&ways);
    crate::group(&p, "Other ways to help", &help);

    let thanks = section();
    thanks.append(&crate::label("Thank you to everyone who has helped build Mango OS.", "row-sub"));
    let people = flow(8);
    thanks.append(&people);
    let status = crate::label("Loading\u{2026}", "row-sub");
    thanks.append(&status);
    let all = link_button("See Everyone on GitHub", format!("{REPO}/graphs/contributors"));
    all.set_halign(gtk::Align::Start);
    thanks.append(&all);
    crate::group(&p, "Contributors", &thanks);

    // Nothing is downloaded until the page is actually opened.
    let loaded = std::cell::Cell::new(false);
    p.connect_map(move |_| {
        if loaded.replace(true) {
            return;
        }
        let (links, people, status) = (links.clone(), people.clone(), status.clone());
        glib::spawn_future_local(async move {
            if let Ok(found) = gio::spawn_blocking(funding).await {
                for (i, (title, uri)) in found.into_iter().enumerate() {
                    let b = link_button(&title, uri);
                    if i == 0 {
                        b.set_label(&format!("\u{2665}  {title}"));
                        b.add_css_class("suggested-action");
                    }
                    links.append(&b);
                }
            }
            match gio::spawn_blocking(contributors).await.ok().flatten() {
                Some(found) => {
                    for c in &found {
                        people.append(&contributor_tile(c));
                    }
                    let none = if found.is_empty() { "No contributors to show yet. Be the first!" } else { "" };
                    status.set_text(&mango_core::loc::tr(none));
                }
                None => status.set_text(&mango_core::loc::tr("Couldn't load the contributors. Check your connection and reopen this page.")),
            }
        });
    });
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn funding_lines_become_links() {
        let links = parse_funding("# comment\ngithub: guruswarupa\nbuy_me_a_coffee: [guruswarupa] # note\nunknown: x\nko_fi: ../../bad/path\n");
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].1, "https://github.com/sponsors/guruswarupa");
        assert_eq!(links[1], ("Buy Me a Coffee".to_string(), "https://buymeacoffee.com/guruswarupa".to_string()));
    }

    #[test]
    fn contributors_are_ordered_and_bots_left_out() {
        let json = r#"[{"login":"a","html_url":"https://github.com/a","contributions":1},
                       {"login":"bot","type":"Bot","html_url":"https://github.com/b","contributions":99},
                       {"login":"c","html_url":"https://github.com/c","contributions":5}]"#;
        let names: Vec<_> = parse_contributors(json).into_iter().map(|p| p.0).collect();
        assert_eq!(names, ["c", "a"]);
        assert!(parse_contributors("not json").is_empty());
    }
}
