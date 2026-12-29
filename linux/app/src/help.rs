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

const LICENCES: &str = "Licences";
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
        list.add(&link(title));
    }
    if let Some(text) = licences() {
        pages.add(&page_of(LICENCES, &text));
        list.add(&link(LICENCES));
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

/// A row that goes to another page.
fn link(title: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .activatable(true)
        .action_name("navigation.push")
        .action_target(&title.to_variant())
        .build();
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row
}

/// The licences of what is inside the app, which are installed beside it.
fn licences() -> Option<String> {
    let program = std::env::current_exe().ok()?;
    let file = program.parent()?.join("../share/play198x/licences.txt");
    std::fs::read_to_string(file).ok()
}

/// A long text, which a page of labels would be slow to lay out.
fn page_of(title: &str, text: &str) -> adw::NavigationPage {
    let view = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(12)
        .bottom_margin(24)
        .left_margin(18)
        .right_margin(18)
        .build();
    view.buffer().set_text(text);
    let scroller = gtk::ScrolledWindow::builder().child(&view).build();
    framed(title, &scroller)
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
    framed(title, &scroller)
}

fn framed(title: &str, content: &gtk::ScrolledWindow) -> adw::NavigationPage {
    let view = adw::ToolbarView::builder().content(content).build();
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
