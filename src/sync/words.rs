//! The words that the server and this app say to each other, and that are on the disk. Each is here once, so one that is mistyped doesn't build.
//!
//! A later version may say others. Those stay as they are: nobody loses them, and nothing here takes one for something it knows.
use std::sync::Arc;

use rusqlite::types::{FromSql, FromSqlResult, ToSql, ValueRef};

macro_rules! words {
    ($(#[$about:meta])* $name:ident { $($(#[$one:meta])* $is:ident = $word:literal,)* }) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$one])* $is,)*
            /// One of a later version.
            Later(Arc<str>),
        }

        impl $name {
            #[cfg(test)]
            const ALL: &[$name] = &[$($name::$is),*];

            pub fn as_str(&self) -> &str {
                match self { $($name::$is => $word,)* $name::Later(w) => w }
            }
        }

        impl From<&str> for $name {
            fn from(w: &str) -> $name {
                match w { $($word => $name::$is,)* w => $name::Later(w.into()) }
            }
        }

        /// Nothing was said.
        impl Default for $name {
            fn default() -> $name { "".into() }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(self.as_str()) }
        }

        impl ToSql for $name {
            fn to_sql(&self, to: rusqlite::types::Assign) -> rusqlite::Result<()> { self.as_str().to_sql(to) }
        }

        impl FromSql for $name {
            fn column_result(v: ValueRef<'_>) -> FromSqlResult<$name> { Ok(v.as_str()?.into()) }
        }
    };
}

words! {
    /// What an item is.
    ItemKind {
        Note = "note",
        Folder = "folder",
        Canvas = "canvas",
        Comment = "comment",
        /// What a plugin keeps for its person.
        Kept = "kept",
        /// A space itself. The server never says this in a message, but it is on the disk beside the others.
        Space = "space",
        /// It isn't said.
        None = "",
    }
}

words! {
    /// What a message is about.
    Word {
        // Both ways.
        Up = "up", Live = "live", Hand = "hand", Seen = "seen", Ask = "ask", Unask = "unask", Answer = "answer", Did = "did",
        // To the server.
        Hello = "hello", Put = "put", Snap = "snap", Open = "open", Shut = "shut",
        // From the server.
        Me = "me", Item = "item", Left = "left", Away = "away", Here = "here", File = "file", Who = "who", Ok = "ok", No = "no",
        /// Nobody sends this. The device writes it down for itself, between what the server says: this needs another number.
        Anew = "anew",
        /// The same: this was refused, and what they wrote goes to their own notes.
        Home = "home",
    }
}

words! {
    /// Why the server didn't take something.
    Why {
        /// They may not change it, or not any more.
        Access = "access",
        /// It isn't there.
        Gone = "gone",
        /// There is no room left.
        Full = "full",
        /// It takes the paid plan.
        Plus = "plus",
        /// Something failed there. It can be sent again.
        Again = "later",
        /// Another device gave it a key first.
        Key = "key",
        /// An agent did too much.
        Slow = "slow",
        /// Their person stopped all agents for now.
        Paused = "paused",
        Large = "large",
        Wrong = "wrong",
    }
}

words! {
    /// What somebody is invited to be.
    Seat {
        /// Of the whole space.
        Member = "member",
        // A guest, of one note, folder or canvas.
        Read = "read", Comment = "comment", Edit = "edit",
    }
}

impl ItemKind {
    /// Whether it has a text that several people can write in at once.
    pub fn has_words(&self) -> bool { matches!(self, ItemKind::Note | ItemKind::Canvas) }

    /// Whether it has a key of its own. What a comment and a plugin say is sealed with the key of what they are in, and one of a
    /// later version has its own like a note.
    pub fn has_key(&self) -> bool { !matches!(self, ItemKind::Comment | ItemKind::Kept | ItemKind::Space | ItemKind::None) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_come_back<T: PartialEq + std::fmt::Debug + for<'a> From<&'a str>>(all: &[T], word: fn(&T) -> &str) {
        for x in all { assert_eq!(T::from(word(x)), *x) }
        for (i, x) in all.iter().enumerate() { assert!(!all[..i].iter().any(|y| word(y) == word(x)), "{x:?} is said like another one") }
    }

    #[test]
    fn every_word_is_read_as_it_is_written() {
        all_come_back(ItemKind::ALL, ItemKind::as_str);
        all_come_back(Word::ALL, Word::as_str);
        all_come_back(Why::ALL, Why::as_str);
        all_come_back(Seat::ALL, Seat::as_str);
    }

    #[test]
    fn one_of_a_later_version_stays_as_it_is() {
        let k = ItemKind::from("sheet");
        assert!(k.as_str() == "sheet" && k.has_key() && !k.has_words() && k != ItemKind::Note);
        let db = rusqlite::Connection::open_in_memory().unwrap();
        assert_eq!(db.query_row("SELECT ?1", [&k], |r| r.get::<_, ItemKind>(0)).unwrap(), k);
    }
}
