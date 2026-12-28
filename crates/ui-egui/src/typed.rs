//! A name typed in a list of the session (Memory Locations, I/O Setup). It is saved when its field is left, so until
//! then it belongs to the marker or bus it was typed for, whatever the list shows in that place meanwhile.

use crate::SoundApp;
use localsound_model::{BusId, MarkerId, Session};
use serde_json::{Value, json};

/// What a typed name is the name of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Owner {
    Marker(MarkerId),
    Bus(BusId),
}

impl Owner {
    /// The command that names it `text`: none when it already is, or when it left the session.
    fn rename(self, s: &Session, text: &str) -> Option<(String, Value)> {
        let (now, id, params) = match self {
            Owner::Marker(id) => (&s.markers.iter().find(|m| m.id == id)?.name, "markers.edit", json!({"id": id.0, "rename": text})),
            Owner::Bus(id) => {
                let name = &s.busses.iter().find(|b| b.id == id)?.name;
                (name, "setup.io", json!({"action": "rename_bus", "name": name, "new_name": text}))
            }
        };
        (now != text).then(|| (id.to_string(), params))
    }
}

/// The name being typed.
#[derive(Debug, Clone)]
pub(crate) struct Typed {
    owner: Owner,
    field: egui::Id,
    text: String,
}

/// Test-only: a memory location's name being typed.
#[cfg(test)]
pub(crate) fn typed_for_test(text: &str) -> Typed {
    Typed { owner: Owner::Marker(MarkerId(1)), field: egui::Id::unique("typed for a test"), text: text.into() }
}

impl Typed {
    /// The command that saves it.
    pub(crate) fn command(&self, s: &Session) -> Option<(String, Value)> {
        self.owner.rename(s, &self.text)
    }
}

/// The field for the name of `owner`, called `label` to assistive technology.
pub(crate) fn field(app: &mut SoundApp, ui: &mut egui::Ui, owner: Owner, name: &str, label: &str, width: Option<f32>) {
    let id = app.field_id("typed-name", owner);
    let mut text = match &app.typed {
        Some(typed) if typed.owner == owner => typed.text.clone(),
        _ => name.to_string(),
    };
    let mut edit = egui::TextEdit::singleline(&mut text).id(id);
    if let Some(width) = width {
        edit = edit.desired_width(width);
    }
    if crate::widgets::named_text_field(ui.add(edit), label).changed() {
        if app.typed.as_ref().is_some_and(|typed| typed.owner != owner) {
            app.save_typed();
        }
        app.typed = Some(Typed { owner, field: id, text });
    }
}

impl SoundApp {
    /// The id of the field `what` of `owner`, an item of the open session. A field without its owner in its id is the
    /// one in that place: when the list moves, or another session opens, the keyboard and the undo history would stay
    /// with it, and what is typed next would be written on another item. The items' own ids start over in each session.
    pub(crate) fn field_id(&self, what: &'static str, owner: impl std::hash::Hash + std::fmt::Debug) -> egui::Id {
        egui::Id::unique((what, self.doc_epoch, owner))
    }

    /// Save the name being typed, if any.
    pub(crate) fn save_typed(&mut self) {
        if let Some((id, params)) = self.typed.take().and_then(|typed| typed.command(self.engine.session())) {
            // A refused name (two buses can't share one) is on the status line.
            let _ = self.run(&id, params);
        }
    }

    /// Save the name being typed once its field no longer has the keyboard, its window closed included.
    pub(crate) fn save_typed_when_left(&mut self, ctx: &egui::Context) {
        if self.typed.as_ref().is_some_and(|typed| !ctx.memory(|m| m.has_focus(typed.field))) {
            self.save_typed();
        }
    }
}
