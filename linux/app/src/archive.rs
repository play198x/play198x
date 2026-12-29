//! What is inside an archive or disk image, with the chosen file beside the list.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use play198x_app::open::{Archive, Folder, Item};
use play198x_linux::sound::SAMPLE_RATE;

use crate::{keys, window};

/// The list of files, and the space where the chosen one goes.
pub fn page(window: &adw::ApplicationWindow, archive: Archive) -> (gtk::Widget, gtk::Widget) {
    let archive = Arc::new(archive);
    let shown = adw::Bin::builder().hexpand(true).child(&looking()).build();
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Browse)
        .css_classes(["navigation-sidebar"])
        .build();
    list.update_property(&[gtk::accessible::Property::Label("Files")]);
    keys::space_from(
        &list,
        glib::clone!(
            #[weak]
            shown,
            move || {
                if let Some(page) = shown.child().and_then(|it| window::page(&it)) {
                    keys::press_space(&page);
                }
            }
        ),
    );
    let scroller = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&list)
        .build();

    glib::spawn_future_local(glib::clone!(
        #[weak]
        window,
        #[weak]
        shown,
        #[weak]
        list,
        async move {
            let reading = archive.clone();
            let found = gio::spawn_blocking(move || reading.contents()).await;
            let folders = found.unwrap_or_default();
            shown.set_child(Some(&choose()));
            let first = fill(&list, &folders);
            let items: Vec<Item> = folders.into_iter().flat_map(|it| it.items).collect();
            open_chosen(&window, &shown, &list, archive, items);
            if let Some(row) = first {
                list.select_row(Some(&row));
                // Once it has a place, so that the list scrolls to it.
                glib::timeout_future(Duration::from_millis(50)).await;
                row.grab_focus();
            }
        }
    ));
    (shown.upcast(), scroller.upcast())
}

/// Add a row for every file, and return the first that opens.
fn fill(list: &gtk::ListBox, folders: &[Folder]) -> Option<gtk::ListBoxRow> {
    let mut first = None;
    // The path of the folder that starts at each row.
    let mut headings = Vec::new();
    for folder in folders {
        for (index, item) in folder.items.iter().enumerate() {
            let row = row(item);
            list.append(&row);
            headings.push((index == 0 && !folder.path.is_empty()).then(|| folder.path.clone()));
            if item.kind.opens && first.is_none() {
                first = Some(row);
            }
        }
    }
    list.set_header_func(move |row, _| {
        let heading = usize::try_from(row.index())
            .ok()
            .and_then(|it| headings.get(it)?.as_ref());
        let label = heading.map(|path| {
            gtk::Label::builder()
                .label(path)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::Middle)
                .margin_top(12)
                .margin_bottom(4)
                .margin_start(12)
                .margin_end(12)
                .css_classes(["heading", "dim-label"])
                .build()
        });
        row.set_header(label.as_ref());
    });
    first
}

fn row(item: &Item) -> gtk::ListBoxRow {
    let label = |text: &str, classes: &[&str]| {
        gtk::Label::builder()
            .label(text)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .css_classes(classes.to_vec())
            .build()
    };
    let kind = item
        .kind
        .name
        .map_or("Not recognised".into(), |it| it.to_string_lossy());
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(4)
        .margin_bottom(4)
        .opacity(if item.kind.opens { 1.0 } else { 0.5 })
        .build();
    content.append(&label(&item.name, &[]));
    content.append(&label(&kind, &["caption", "dim-label"]));
    gtk::ListBoxRow::builder()
        .child(&content)
        .tooltip_text(&item.name)
        .build()
}

/// Open whichever file is selected, and drop any that is no longer wanted.
fn open_chosen(
    window: &adw::ApplicationWindow,
    shown: &adw::Bin,
    list: &gtk::ListBox,
    archive: Arc<Archive>,
    items: Vec<Item>,
) {
    let choices = Rc::new(Cell::new(0_u32));
    let shows_details = Rc::new(Cell::new(true));
    let items = RefCell::new(items);
    list.connect_row_selected(glib::clone!(
        #[weak]
        window,
        #[weak]
        shown,
        move |_, row| {
            let index = row.and_then(|it| usize::try_from(it.index()).ok());
            let items = items.borrow();
            let Some(item) = index.and_then(|it| items.get(it)) else {
                return;
            };
            choices.set(choices.get().wrapping_add(1));
            let (choice, choices) = (choices.get(), choices.clone());
            let shows_details = shows_details.clone();
            let (archive, id, name) = (archive.clone(), item.id.clone(), item.name.clone());
            glib::spawn_future_local(async move {
                let opened = gio::spawn_blocking(move || archive.open_item(&id, SAMPLE_RATE)).await;
                if choice == choices.get() {
                    let opened = opened.unwrap_or_else(|_| Err(window::WENT_WRONG.to_owned()));
                    let last = shown.child().and_then(|it| window::shows_details(&it));
                    shows_details.set(last.unwrap_or_else(|| shows_details.get()));
                    window::clear(&window);
                    let file = window::file(&window, &name, opened, shows_details.get());
                    shown.set_child(Some(&file));
                }
            });
        }
    ));
}

fn looking() -> adw::StatusPage {
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .height_request(32)
        .build();
    adw::StatusPage::builder()
        .title("Looking Inside…")
        .child(&spinner)
        .build()
}

fn choose() -> adw::StatusPage {
    adw::StatusPage::builder()
        .icon_name("text-x-generic-symbolic")
        .title("Choose a File")
        .build()
}
