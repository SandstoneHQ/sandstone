//! Hands notifications to macOS for a time to come. Rune posts those for now, and hears it when one is pressed: it reads
//! the name of the notification and the button, which are set here in the same way.

/// One of them. `when` is year, month, day, hour and minute on the wall, wherever the Mac is then.
pub struct Later {
    pub id: String,
    pub title: String,
    pub body: String,
    pub when: [i64; 5],
    /// With "Done" and "In an hour".
    pub buttons: bool,
}

/// Puts these in place of all that were still to come.
#[cfg(target_os = "macos")]
pub fn set(all: &[Later]) {
    mac::set(all);
}

#[cfg(not(target_os = "macos"))]
pub fn set(_: &[Later]) {}

#[cfg(target_os = "macos")]
mod mac {
    use super::Later;
    use rune_objc::{AnyObject, Block, Retained, autoreleasepool, class, msg_send};

    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}
    #[link(name = "UserNotifications", kind = "framework")]
    unsafe extern "C" {}

    type Id = *mut AnyObject;
    const TASK: &str = "sandstone.task";

    /// # Safety
    /// Inside an autorelease pool.
    unsafe fn ns(s: &str) -> Id {
        let c = std::ffi::CString::new(s.replace('\0', "")).unwrap_or_default();
        // SAFETY: `c` ends with a zero and lives until the string was copied.
        unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
    }

    /// macOS only has a list for an app in a bundle, and stops a program that asks for it without one.
    fn bundled() -> bool {
        // SAFETY: these only read, and may be called from any thread.
        unsafe {
            let bundle: Id = msg_send![class!(NSBundle), mainBundle];
            let id: Id = msg_send![bundle, bundleIdentifier];
            !id.is_null() && std::env::current_exe().is_ok_and(|p| p.to_string_lossy().contains(".app/Contents/MacOS/"))
        }
    }

    pub fn set(all: &[Later]) {
        if !bundled() {
            return;
        }
        // SAFETY: every selector is sent to an object of its class with the arguments it takes, in a pool, and the
        // center copies what it keeps.
        autoreleasepool(|| unsafe {
            let center: Id = msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
            let empty: Id = msg_send![class!(NSArray), array];
            let button = |id: &str, label: &str| -> Id { msg_send![class!(UNNotificationAction), actionWithIdentifier: ns(id), title: ns(label), options: 0usize] };
            let two = [button("done", "Done"), button("hour", "In an hour")];
            let two: Id = msg_send![class!(NSArray), arrayWithObjects: two.as_ptr(), count: two.len()];
            let kind: Id = msg_send![class!(UNNotificationCategory), categoryWithIdentifier: ns(TASK), actions: two, intentIdentifiers: empty, options: 0usize];
            let kinds: Id = msg_send![class!(NSSet), setWithObject: kind];
            let _: () = msg_send![center, setNotificationCategories: kinds];
            let _: () = msg_send![center, removeAllPendingNotificationRequests];
            for x in all {
                let Some(content) = Retained::<AnyObject>::from_retained(msg_send![class!(UNMutableNotificationContent), new]) else { continue };
                let Some(date) = Retained::<AnyObject>::from_retained(msg_send![class!(NSDateComponents), new]) else { continue };
                let (content, date): (Id, Id) = (content.as_ptr(), date.as_ptr());
                let _: () = msg_send![content, setTitle: ns(&x.title)];
                let _: () = msg_send![content, setBody: ns(&x.body)];
                let sound: Id = msg_send![class!(UNNotificationSound), defaultSound];
                let _: () = msg_send![content, setSound: sound];
                if x.buttons {
                    let _: () = msg_send![content, setCategoryIdentifier: ns(TASK)];
                }
                let [y, m, d, h, min] = x.when.map(|n| n as isize);
                let _: () = msg_send![date, setYear: y];
                let _: () = msg_send![date, setMonth: m];
                let _: () = msg_send![date, setDay: d];
                let _: () = msg_send![date, setHour: h];
                let _: () = msg_send![date, setMinute: min];
                let trigger: Id = msg_send![class!(UNCalendarNotificationTrigger), triggerWithDateMatchingComponents: date, repeats: rune_objc::NO];
                let request: Id = msg_send![class!(UNNotificationRequest), requestWithIdentifier: ns(&x.id), content: content, trigger: trigger];
                let _: () = msg_send![center, addNotificationRequest: request, withCompletionHandler: std::ptr::null::<Block<dyn Fn(Id)>>()];
            }
        });
    }
}
