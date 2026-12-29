//! The help, which is `help.txt` laid out as pages.
//!
//! A line there starts a page (`=`), a heading (`==`), a list item (`-`) or a
//! row with a name (`name | text`). Any other line is a paragraph.

use adw::prelude::*;

const TEXT: &str = include_str!("help.txt");
/// The page that Ctrl+? opens.
pub const SHORTCUTS: &str = "Keyboard Shortcuts";

fn topics() -> impl Iterator<Item = (&'static str, &'static str)> {
    let pages = TEXT.strip_prefix("= ").unwrap_or(TEXT).split("\n= ");
    pages.map(|page| page.split_once('\n').unwrap_or((page, "")))
}

const TITLE: &str = "Play198x Help";

/// Show the help in a window of its own, at `topic` if there is one.
pub fn show(app: &adw::Application, topic: Option<&str>) {
    let open = app
        .windows()
        .into_iter()
        .find(|it| it.title().as_deref() == Some(TITLE));
    if let Some(window) = open {
        window.close();
    }
    let pages = adw::NavigationView::new();
    let list = adw::PreferencesGroup::new();
    for (title, text) in topics() {
        pages.add(&page(title, &body(text)));
        let row = adw::ActionRow::builder()
            .title(title)
            .activatable(true)
            .action_name("navigation.push")
            .action_target(&title.to_variant())
            .build();
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        list.add(&row);
    }
    let contents = page(TITLE, &list);
    pages.replace(&[contents]);
    if let Some(topic) = topic {
        pages.push_by_tag(topic);
    }
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(TITLE)
        .default_width(560)
        .default_height(640)
        .content(&pages)
        .build();
    window.present();
}

fn page(title: &str, content: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let clamp = adw::Clamp::builder()
        .maximum_size(520)
        .margin_top(12)
        .margin_bottom(24)
        .margin_start(18)
        .margin_end(18)
        .child(content)
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&clamp)
        .build();
    let view = adw::ToolbarView::builder().content(&scroller).build();
    view.add_top_bar(&adw::HeaderBar::new());
    adw::NavigationPage::builder()
        .title(title)
        .tag(title)
        .child(&view)
        .build()
}

fn body(text: &str) -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let mut rows: Option<gtk::ListBox> = None;
    for line in text.lines() {
        if let Some((name, text)) = line.split_once(" | ") {
            rows.get_or_insert_with(|| {
                let rows = gtk::ListBox::builder()
                    .selection_mode(gtk::SelectionMode::None)
                    .css_classes(["boxed-list"])
                    .build();
                body.append(&rows);
                rows
            })
            .append(
                &adw::ActionRow::builder()
                    .title(name)
                    .subtitle(text)
                    .use_markup(false)
                    .activatable(false)
                    .build(),
            );
            continue;
        }
        rows = None;
        if let Some(heading) = line.strip_prefix("== ") {
            let label = label(heading, &["heading"]);
            label.set_margin_top(12);
            label.set_accessible_role(gtk::AccessibleRole::Heading);
            body.append(&label);
        } else if let Some(item) = line.strip_prefix("- ") {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.append(
                &gtk::Label::builder()
                    .label("•")
                    .valign(gtk::Align::Start)
                    .build(),
            );
            row.append(&label(item, &[]));
            body.append(&row);
        } else {
            body.append(&label(line, &[]));
        }
    }
    body
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .css_classes(classes.to_vec())
        .build()
}
