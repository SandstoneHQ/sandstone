// Without this Windows opens a black window behind it. While it is being worked on, that window shows what goes wrong.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_os = "macos")]
use sandstone::app::LIGHTS;
use sandstone::app::{App, whole};
use sandstone::{agents, plug, quick, sample, store, update};

const HELP: &str = "Sandstone, a notes app.

  sandstone                     opens it
  sandstone --quick             opens the small window for a quick note
  sandstone mcp                 what an agent on this computer starts to work with your notes
  sandstone call NAME '{...}'   does one thing that agents can do, for scripts
  sandstone plugin new NAME     makes a folder to build a plugin in, with everything it needs
  sandstone plugin FILE         adds a plugin from its file, and adds it again whenever the file changes
  sandstone plugin check FILE   says what is in a plugin and what it wants, without adding it
  sandstone plugin guide        how to make one, for you or for an AI
  sandstone serve               keeps a copy of the notes here without a window, for an agent on a server
  sandstone --version

  SANDSTONE_DB     the file with the notes, when it isn't the usual one
  SANDSTONE_KEY    the key of an agent, made on the page Agents. Then the three in the middle work without the app";

fn main() {
    update::finish_if_asked();
    if std::env::args().nth(1).as_deref() == Some("--version") {
        // The updater reads this line before it trusts a new copy.
        println!("sandstone {} (stable)", update::VERSION);
        return;
    }
    // The install line asks for this. After an update the new version does it as it starts, below.
    #[cfg(target_os = "linux")]
    if std::env::args().nth(1).as_deref() == Some("--in-menu") {
        return update::in_menu();
    }
    if std::env::args().nth(1).is_some_and(|a| matches!(a.as_str(), "--help" | "-h" | "help")) {
        println!("{HELP}");
        return;
    }
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        // An agent started this one, to talk to the one with the window.
        return agents::mcp::main(std::env::args().nth(2));
    }
    #[cfg(windows)]
    {
        use agents::{near, wire};
        if near::is_client() { std::process::exit(agents::client::main(true, false)) }
        if std::env::args().nth(1).as_deref() == Some(near::AWAY) { return near::away(&wire::path(&store::default_path())) }
    }
    if std::env::args().nth(1).as_deref() == Some("serve") {
        std::process::exit(agents::client::main(std::env::args().any(|a| a == "--idle"), std::env::args().any(|a| a == "--clean")));
    }
    if std::env::args().nth(1).as_deref() == Some("call") {
        std::process::exit(agents::client::call(std::env::args().nth(2), std::env::args().nth(3)));
    }
    if std::env::args().nth(1).as_deref() == Some("plugin") && let Some(code) = plug::cli::main(&std::env::args().skip(2).collect::<Vec<_>>()) {
        std::process::exit(code);
    }
    // What the desktop knows the window by: its icon, its place in the dock, its rules.
    rune::set_app_id(update::ID);
    // In the title bar and the taskbar, from the program itself. The first one in there is ours, from `build.rs`.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    // And Windows the reminders.
    #[cfg(windows)]
    if let Err(e) = rune_notify::register(&rune_notify::Identity::new(update::ID, "Sandstone")) {
        eprintln!("sandstone: reminders may not show: {e}");
    }
    // Pictures and scripts show sample notes, and must never open or change someone's own.
    let headless = std::env::args().any(|a| matches!(a.as_str(), "--snap" | "--script" | "--tree" | "--scene" | "--sample"));
    // A second copy would write over what the first one knows. It says what it was asked for and goes.
    if !headless && !rune::single_instance(&store::instance(update::ID)) {
        return;
    }
    let init = if headless { sample::app } else {
        || {
            let mut s = App::at(&store::default_path());
            if std::env::args().any(|a| a == "--quick") {
                (s.quick.here, s.quick.edit.focused) = (true, true);
            }
            s.plugs.opens = plug::cli::asked(&std::env::args_os().collect::<Vec<_>>(), std::env::current_dir().ok().as_deref());
            s
        }
    };
    let app = whole(init).on_open_args(|s, launch, tx| {
        if launch.args().iter().any(|a| a == "--quick") { return quick::open_out(s, tx) }
        if let Some(file) = plug::cli::asked(launch.args(), launch.cwd()) { s.plugs.opens = Some(file) }
        tx.focus_window("main")
    }).single_instance_dbus(std::env::var_os("SANDSTONE_DB").is_none()).standard_menus();
    // Windows opens a window wherever it likes and as large as it is asked for, also when the screen is smaller. It opens in the middle, and
    // asking for its size once more makes it as small as the screen needs.
    #[cfg(windows)]
    let app = app.centered().on_window_geometry(|_, g, tx| {
        static FITS: std::sync::Once = std::sync::Once::new();
        let (w, h) = (g.physical_size.0 as f64 / g.scale_factor, g.physical_size.1 as f64 / g.scale_factor);
        if !g.maximized && !g.full_screen && w > 0.0 { FITS.call_once(|| tx.resize_window_instant((w as f32, h as f32))) }
        false
    });
    #[cfg(target_os = "macos")]
    let app = app.titlebar(rune::Titlebar::new(48.0).traffic_lights(LIGHTS.0, LIGHTS.1));
    // Elsewhere the desktop would ask about these keys the first time, or they would type a letter in other apps.
    #[cfg(target_os = "macos")]
    let app = if headless { app } else { app.global_shortcut_named("ctrl+alt+q", "quick-note", "Quick note", quick::open_out) };
    if !headless {
        #[cfg(target_os = "linux")]
        std::thread::spawn(|| {
            update::in_menu();
            // What put this version in place writes the entry again once it sees that it runs, and gives that a few seconds.
            std::thread::sleep(std::time::Duration::from_secs(8));
            update::in_menu();
        });
        sandstone::remind::listen();
    }
    app.run();
}
