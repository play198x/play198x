//! Shows a picture as large as fits, with its pixels sharp and even.

use std::cell::RefCell;

use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, prelude::*};
use play198x_linux::fit::fit;

/// A picture's size, and the shape of one of its pixels.
#[derive(Clone, Copy)]
pub struct Shape {
    pub size: (u32, u32),
    pub aspect: (u32, u32),
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Canvas {
        pub shown: RefCell<Option<(gdk::MemoryTexture, Shape)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Canvas {
        const NAME: &'static str = "Play198xCanvas";
        type Type = super::Canvas;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Canvas {}

    impl WidgetImpl for Canvas {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let shown = self.shown.borrow();
            let Some((texture, shape)) = &*shown else {
                return;
            };
            // Work in the screen's own pixels, or edges blur.
            let surface = widget.native().and_then(|it| it.surface());
            let scale = surface.map_or(1.0, |it| it.scale());
            let space = (
                f64::from(widget.width()) * scale,
                f64::from(widget.height()) * scale,
            );
            let ((width, height), is_exact) = fit(shape.size, shape.aspect, space);
            let place = |value: f64| (value / scale) as f32;
            let bounds = graphene::Rect::new(
                place(((space.0 - width) / 2.0).floor()),
                place(((space.1 - height) / 2.0).floor()),
                place(width),
                place(height),
            );
            let filter = if is_exact {
                gsk::ScalingFilter::Nearest
            } else {
                gsk::ScalingFilter::Trilinear
            };
            snapshot.append_scaled_texture(texture, filter, &bounds);
        }
    }
}

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    /// `name` is what a screen reader calls the picture.
    pub fn new(name: &str) -> Self {
        let canvas: Self = glib::Object::builder()
            .property("hexpand", true)
            .property("vexpand", true)
            .property("accessible-role", gtk::AccessibleRole::Img)
            .build();
        canvas.update_property(&[gtk::accessible::Property::Label(name)]);
        canvas
    }

    /// Show `rgba`, four bytes a pixel in rows from the top.
    pub fn show(&self, rgba: &[u8], shape: Shape) {
        let (width, height) = shape.size;
        let texture = gdk::MemoryTexture::new(
            width as i32,
            height as i32,
            gdk::MemoryFormat::R8g8b8x8,
            &glib::Bytes::from(rgba),
            width as usize * 4,
        );
        self.imp().shown.replace(Some((texture, shape)));
        self.queue_draw();
    }
}
