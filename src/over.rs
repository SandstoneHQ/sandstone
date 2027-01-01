//! Windows that open over the app, one at a time.

use rune::{El, Tx};

use crate::app::App;
use crate::apps::{self, shop};
use crate::bring::view::{self as bringing, Bring};
use crate::looks::Looks;
use crate::shortcuts::Shortcuts;
use crate::tags::Tags;
use crate::theme::Theme;
use crate::{account, editor, looks, share, shortcuts, tags};

pub enum Over {
    Themes(Box<Looks>),
    Tags(Box<Tags>),
    Keys(Box<Shortcuts>),
    Bring(Box<Bring>),
    /// An app that isn't there yet.
    Offer(apps::Id),
    /// Connecting an agent, by its id, and what went wrong with that.
    Connect(String, Option<String>),
    /// Letting in one that isn't on this computer.
    Key(Box<crate::agents::key::Key>),
    /// Calendars from elsewhere here, or ours there.
    Calendars(Box<apps::calendar::connect::Connect>),
    /// Signing in, Plus, storage and devices.
    Account(Box<account::Account>),
    /// Who is in a space.
    People(Box<share::Share>),
    /// A project from an old one.
    Starter(Box<crate::starter::Starter>),
    /// Something to start a note or a project from.
    Templates(Box<crate::templates::Win>),
    /// People from a file.
    Contacts(Box<crate::who::Contacts>),
    /// Making a dashboard, or changing one.
    Dash(Box<crate::dash::window::Win>),
    /// What a plugin may do.
    Plug(Box<crate::plug::window::Win>),
    /// Where a link leads, before the browser opens.
    Leave(Box<crate::leave::Leave>),
    /// What is counted, and the switch for it.
    Count,
    /// Telling us something.
    Tell,
    /// Writing how a project goes.
    Update,
    /// Somebody with an account: who they are and what they have to do.
    Mate(i64),
    /// The keys of their notes.
    Safe(Box<crate::safe::Safe>),
    /// What is in a file.
    File(Box<crate::see::See>),
}

pub fn open(s: &mut App, w: Over, field: Option<&'static str>, tx: &mut Tx) {
    editor::let_go(s);
    (s.menu, s.find) = (None, None);
    s.over = Some(w);
    if let Some(key) = field {
        // On a phone the keyboard would cover what there is to choose from.
        if !s.phone.get() || !matches!(key, "find-theme" | "find-tag" | "share-who") {
            tx.focus_when_shown(key, false);
        } else {
            match &mut s.over {
                Some(Over::Themes(w)) => w.edit.focused = false,
                Some(Over::Tags(w)) => w.edit.focused = false,
                Some(Over::People(w)) => w.edit.focused = false,
                _ => {}
            }
        }
    }
}

/// Something typed in this field was wrong, or nothing was. Pressing the button took the keyboard away from it, and the next letters
/// belong there again.
pub fn again(field: &'static str, tx: &mut Tx) {
    tx.focus(field, false);
}

pub fn close(s: &mut App, tx: &mut Tx) {
    if let Some(w) = s.over.take() {
        s.keep_prefs();
        editor::take_back(s, tx);
        // Escape and a press beside the window are quick. What was written there isn't gone.
        if let Over::Dash(w) = w && w.unsaved() {
            s.say_for("Dashboard not saved", Some(crate::library::Undo::Draft(w)), 12.0, tx);
        }
    }
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    match s.over.as_ref()? {
        Over::Themes(w) => Some(looks::view(s, w, t, win)),
        Over::Keys(w) => Some(shortcuts::view(s, w, t, win)),
        Over::Tags(w) => Some(tags::view(s, w, t, win)),
        Over::Bring(w) => Some(bringing::view(s, w, t, win)),
        Over::Connect(id, trouble) => Some(crate::agents::view::connect_window(s, t, id, trouble.as_deref(), win)),
        Over::Calendars(c) => Some(apps::calendar::connect::window(s, c, t, win)),
        Over::Key(k) => Some(crate::agents::key::window(s, k, t, win)),
        Over::Account(a) => Some(account::view(s, a, t, win)),
        Over::People(x) => Some(share::window(s, x, t, win)),
        Over::Starter(w) => Some(crate::starter::view(s, w, t, win)),
        Over::Templates(w) => Some(crate::templates::view(s, w, t, win)),
        Over::Contacts(w) => Some(crate::who::contacts(s, w, t, win)),
        Over::Dash(w) => Some(crate::dash::window::view(s, w, t, win)),
        Over::Plug(w) => Some(crate::plug::window::view(s, w, t, win)),
        Over::Leave(w) => Some(crate::leave::view(s, w, t, win)),
        Over::Count => Some(crate::count::view(s, t, win)),
        Over::Tell => Some(crate::tell::view(s, t, win)),
        Over::Update => Some(crate::updates::window(s, t, win)),
        Over::Mate(who) => Some(crate::mate::view(s, t, *who, win)),
        Over::Safe(w) => Some(crate::safe::view(s, w, t, win)),
        Over::File(w) => Some(crate::see::view(s, w, t, win)),
        Over::Offer(id) => Some(shop::view_offer(s, t, *id, win)),
    }
}
