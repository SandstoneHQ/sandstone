//! App logos, made from `design/app/logos.js` by `tools/logos.mjs`: a tile in the app's colour and one white shape.

use rune::Icon;

pub static SANDSTONE: Icon = Icon {
    name: "logo-sandstone",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#f7561a"/><path d="M11 26v-2a13 13 0 0 1 26 0v2h-8.500v-2a4.500 4.500 0 0 0-9 0v2z" fill="#fff"/><path d="M11 28.500h8.500V33H11zM28.500 28.500H37V33h-8.500z" fill="#fff" opacity=".72"/><path d="M11 35.500h8.500V38H11zM28.500 35.500H37V38h-8.500z" fill="#fff" opacity=".46"/>"##,
};

pub static KANBAN: Icon = Icon {
    name: "logo-kanban",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#4a55d4"/><rect x="10" y="11" width="8" height="26" rx="2.5" fill="#fff"/><rect x="20" y="11" width="8" height="17" rx="2.5" fill="#fff" opacity=".72"/><rect x="30" y="11" width="8" height="10" rx="2.5" fill="#fff" opacity=".46"/>"##,
};

pub static CALENDAR: Icon = Icon {
    name: "logo-calendar",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#dd3f38"/><path d="M14 11h20a4 4 0 0 1 4 4v3.500H10V15a4 4 0 0 1 4-4z" fill="#fff" opacity=".66"/><path d="M10 21h28v13a4 4 0 0 1-4 4H14a4 4 0 0 1-4-4z" fill="#fff"/><g fill="#dd3f38"><circle cx="16" cy="26" r="1.700" opacity=".5"/><circle cx="24" cy="26" r="1.700" opacity=".5"/><circle cx="32" cy="26" r="1.700" opacity=".5"/><circle cx="16" cy="33" r="1.700" opacity=".5"/><circle cx="24" cy="32.600" r="3.300"/></g>"##,
};

pub static TASKS: Icon = Icon {
    name: "logo-tasks",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#17905a"/><rect x="10" y="10" width="28" height="28" rx="8" fill="#fff"/><path d="m17 24.500 5 5 9.500-10.500" fill="none" stroke="#17905a" stroke-width="4.200" stroke-linecap="round" stroke-linejoin="round"/>"##,
};

pub static TABLE: Icon = Icon {
    name: "logo-table",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#0f7fae"/><path d="M14 10h20a4 4 0 0 1 4 4v4H10v-4a4 4 0 0 1 4-4z" fill="#fff"/><path d="M10 20.500h8.500V28H10zM10 30.500h8.500V38H14a4 4 0 0 1-4-4z" fill="#fff" opacity=".72"/><path d="M21 20.500h17V28H21zM21 30.500h17V34a4 4 0 0 1-4 4H21z" fill="#fff" opacity=".46"/>"##,
};

pub static PEOPLE: Icon = Icon {
    name: "logo-people",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#b5486b"/><circle cx="24" cy="18" r="7" fill="#fff"/><path d="M10 38c0-6.900 6.300-11 14-11s14 4.100 14 11z" fill="#fff"/>"##,
};

pub static CANVAS: Icon = Icon {
    name: "logo-canvas",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#7a45c6"/><path d="M20 17h5a6 6 0 0 1 6 6v5" fill="none" stroke="#fff" stroke-width="3" opacity=".6"/><rect x="10" y="10" width="14" height="14" rx="4" fill="#fff"/><circle cx="31" cy="31" r="7.500" fill="#fff"/>"##,
};

pub static CLIPPER: Icon = Icon {
    name: "logo-clipper",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#c2417c"/><path d="M10 14a4 4 0 0 1 4-4h20a4 4 0 0 1 4 4v7H10z" fill="#fff" opacity=".55"/><path d="M10 24h13.500v14H14a4 4 0 0 1-4-4z" fill="#fff" opacity=".55"/><path d="M26 24.800a1.300 1.300 0 0 1 1.800-1.200l12 4.700c1.100.4 1.100 2 0 2.400l-4.700 1.800-1.800 4.700c-.4 1.100-2 1.100-2.400 0l-4.800-11.900a1.300 1.300 0 0 1-.1-.5z" fill="#fff"/>"##,
};

pub static DAILY: Icon = Icon {
    name: "logo-daily",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#d98a00"/><path d="M13 28a11 11 0 0 1 22 0z" fill="#fff"/><rect x="10" y="30.500" width="28" height="3.200" rx="1.600" fill="#fff" opacity=".72"/><rect x="15" y="35.800" width="18" height="3.200" rx="1.600" fill="#fff" opacity=".46"/>"##,
};

pub static TEMPLATES: Icon = Icon {
    name: "logo-templates",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#55657a"/><rect x="17" y="10" width="21" height="24" rx="4" fill="#fff" opacity=".46"/><rect x="10" y="14" width="21" height="24" rx="4" fill="#fff"/><path d="M15 21h11M15 26h11M15 31h6" stroke="#55657a" stroke-width="2.400" stroke-linecap="round"/>"##,
};

pub static AGENTS: Icon = Icon {
    name: "logo-agents",
    view: 48.0,
    body: r##"<rect width="48" height="48" rx="11" fill="#4c4f58"/><circle cx="24" cy="24" r="5.500" fill="#fff"/><path d="M24 18.500V13M28.800 26.800l4.700 2.700M19.200 26.800l-4.700 2.700" stroke="#fff" stroke-width="3" opacity=".6"/><circle cx="24" cy="12" r="3.500" fill="#fff" opacity=".8"/><circle cx="34.400" cy="30" r="3.500" fill="#fff" opacity=".8"/><circle cx="13.600" cy="30" r="3.500" fill="#fff" opacity=".8"/>"##,
};
