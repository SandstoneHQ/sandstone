//! Where a note stands: the columns of a folder's board, and the ring that shows how far along each is.

use rune::{El, Icon, el, icon};

use crate::icons;
use crate::theme::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Backlog,
    Doing,
    Review,
    Done,
}

pub const STAGES: [Stage; 4] = [Stage::Backlog, Stage::Doing, Stage::Review, Stage::Done];

impl Stage {
    pub fn id(self) -> &'static str {
        ["ideas", "doing", "review", "done"][self as usize]
    }

    pub fn name(self) -> &'static str {
        ["Backlog", "In progress", "Review", "Done"][self as usize]
    }

    pub fn read(s: &str) -> Option<Stage> {
        STAGES.into_iter().find(|x| x.id() == s)
    }
}

/// A column of a board. Notes in it have its `id` as their status.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub id: String,
    pub name: String,
    pub stage: Stage,
}

/// What a board has until somebody changes it.
pub fn usual() -> &'static [Column] {
    static ALL: std::sync::OnceLock<Vec<Column>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| STAGES.iter().map(|s| Column { id: s.id().into(), name: s.name().into(), stage: *s }).collect())
}

/// A line for each column.
pub fn write(c: &[Column]) -> String {
    let line = |c: &Column| format!("{} {} {}", c.id, c.stage.id(), c.name.replace(['\n', '\r'], " "));
    c.iter().map(line).collect::<Vec<_>>().join("\n")
}

pub fn read(s: &str) -> Vec<Column> {
    s.lines().filter_map(|l| {
        let mut p = l.splitn(3, ' ');
        Some(Column { id: p.next()?.into(), stage: Stage::read(p.next()?)?, name: p.next()?.into() })
    }).collect()
}

static BACKLOG: Icon = Icon { name: "stage0", view: 14.0, body: r#"<circle cx="7" cy="7" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/>"# };
static DOING: Icon = Icon { name: "stage1", view: 14.0,
    body: r#"<circle cx="7" cy="7" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M7 3a4 4 0 0 1 0 8z" fill="currentColor"/>"# };
static REVIEW: Icon = Icon { name: "stage2", view: 14.0,
    body: r#"<circle cx="7" cy="7" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M7 7V3a4 4 0 1 1-4 4z" fill="currentColor"/>"# };

pub fn ring(stage: Stage, size: f32, t: Theme) -> El {
    match stage {
        Stage::Backlog => icon(&BACKLOG, size).color(t.soft),
        Stage::Doing => icon(&DOING, size).color(t.ink),
        Stage::Review => icon(&REVIEW, size).color(t.ink),
        Stage::Done => el().size(size, size).radius(size / 2.0).center().fill(t.ink).child(icon(&icons::CHECK, size * 0.72).color(t.paper)),
    }
}
