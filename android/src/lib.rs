//! The door Android starts Sandstone through. Everything behind it is the same app as on a computer.

use sandstone::app::{App, whole};
use sandstone::store;

pub fn start() {
    sandstone::remind::listen();
    whole(|| App::at(&store::default_path())).run();
}

rune::android_main!(start);
