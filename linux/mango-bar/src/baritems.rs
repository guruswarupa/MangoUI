//! The status icons' order and which of them are hidden, as on the Windows bar: right-click an icon to move or hide it;
//! the hidden ones are listed behind an arrow, from where they can be shown again.

use std::{cell::RefCell, rc::Rc};

use gtk4::{self as gtk, prelude::*};
use mango_core::Config;
use mango_ui::{g, menu_row};

pub struct BarItems {
    right: gtk::Box,
    /// The icons go after this one (the background apps arrow).
    first: gtk::Button,
    hidden_button: gtk::Button,
    icons: Vec<(&'static str, gtk::Button)>,
    /// What is on the bar now: the saved order and the hidden icons.
    applied: RefCell<(Vec<String>, Vec<String>)>,
}

impl BarItems {
    pub fn new(app: &gtk::Application, right: &gtk::Box, first: &gtk::Button, icons: Vec<(&'static str, gtk::Button)>) -> Rc<Self> {
        let hidden_button = crate::glyph_button(g::CHEVRON_LEFT, 19, "Hidden items");
        hidden_button.set_visible(false);
        right.insert_child_after(&hidden_button, Some(first));
        let this = Rc::new(Self { right: right.clone(), first: first.clone(), hidden_button, icons, applied: RefCell::default() });
        {
            let (app, me) = (app.clone(), Rc::downgrade(&this));
            this.hidden_button.connect_clicked(move |button| {
                if let Some(me) = me.upgrade() {
                    me.hidden_menu(&app, button);
                }
            });
        }
        for (key, button) in &this.icons {
            let click = gtk::GestureClick::new();
            click.set_button(3);
            let (app, me, key) = (app.clone(), Rc::downgrade(&this), *key);
            click.connect_pressed(move |gesture, _, _, _| {
                let Some(button) = gesture.widget().and_downcast::<gtk::Button>() else { return };
                if let Some(me) = me.upgrade() {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    me.item_menu(&app, &button, key);
                }
            });
            button.add_controller(click);
        }
        this
    }

    /// Puts the icons in the saved order and takes the hidden ones off the bar. An icon's own visibility (the disk icon
    /// without a disk, a switch in Settings) is left as it is.
    pub fn apply(&self, config: &Config) {
        let wanted = (config.bar_order.clone(), config.bar_hidden.clone());
        if *self.applied.borrow() == wanted {
            return;
        }
        for (_, button) in &self.icons {
            if button.parent().is_some() {
                self.right.remove(button);
            }
        }
        let mut after = self.hidden_button.clone();
        for key in mango_core::bar_order(&config.bar_order) {
            let Some((_, button)) = self.icons.iter().find(|(k, _)| *k == key) else { continue };
            if config.bar_hidden.iter().any(|h| h == key) {
                continue;
            }
            self.right.insert_child_after(button, Some(&after));
            after = button.clone();
        }
        debug_assert_eq!(self.hidden_button.prev_sibling().as_ref(), Some(self.first.upcast_ref()));
        self.hidden_button.set_visible(self.icons.iter().any(|(k, _)| config.bar_hidden.iter().any(|h| h == k)));
        *self.applied.borrow_mut() = wanted;
    }

    fn item_menu(self: &Rc<Self>, app: &gtk::Application, button: &gtk::Button, key: &'static str) {
        let (content, slot, close) = menu();
        for (text, delta) in [("Move Left", -1), ("Move Right", 1)] {
            let me = self.clone();
            content.append(&menu_row(text, "", false, &close, move || me.move_item(key, delta)));
        }
        content.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        let me = self.clone();
        content.append(&menu_row("Hide in Menu Bar", "", false, &close, move || {
            me.change(|c| {
                if !c.bar_hidden.iter().any(|h| h == key) {
                    c.bar_hidden.push(key.to_string());
                }
            })
        }));
        *slot.borrow_mut() = Some(crate::actions::panel_under_pub(app, button, "mango-baritem", &content));
    }

    fn hidden_menu(self: &Rc<Self>, app: &gtk::Application, button: &gtk::Button) {
        let (content, slot, close) = menu();
        let hidden = Config::load().bar_hidden;
        for (key, name) in mango_core::BAR_ITEMS {
            if !hidden.iter().any(|h| h == key) || !self.icons.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let me = self.clone();
            content.append(&menu_row(&format!("Show {name}"), "", false, &close, move || me.change(|c| c.bar_hidden.retain(|h| h != key))));
        }
        *slot.borrow_mut() = Some(crate::actions::panel_under_pub(app, button, "mango-baritem", &content));
    }

    fn move_item(&self, key: &str, delta: i32) {
        // Only icons that are on the bar and drawn count as a place to move past.
        let shown = |k: &str| self.icons.iter().any(|(name, b)| *name == k && b.parent().is_some() && b.get_visible());
        self.change(|c| c.bar_order = mango_core::move_bar_item(&c.bar_order, key, delta, shown));
    }

    /// Saves a change to the config and shows it at once.
    fn change(&self, edit: impl FnOnce(&mut Config)) {
        let mut config = Config::load();
        edit(&mut config);
        let _ = config.save();
        self.apply(&config);
    }
}

type Slot = Rc<RefCell<Option<gtk::ApplicationWindow>>>;

/// An empty context menu, the place to keep its window, and what closes it.
fn menu() -> (gtk::Box, Slot, Rc<dyn Fn()>) {
    let slot: Slot = Slot::default();
    let close: Rc<dyn Fn()> = {
        let slot = slot.clone();
        Rc::new(move || {
            if let Some(window) = slot.borrow_mut().take() {
                window.close();
            }
        })
    };
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.add_css_class("menu");
    content.set_width_request(200);
    (content, slot, close)
}
