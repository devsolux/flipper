//! What the tray needs from the desktop itself: the user's preferred languages, and a menu that runs
//! in the direction of its language.
use tray_icon::menu::Menu;

/// The languages in the system settings as locale tags, the most preferred one first.
pub fn preferred_languages() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// Calls `check` when the languages of the system may have changed: after a change of the locale, and
/// each time the menu opens, so that it is right even if macOS announced nothing.
#[cfg(target_os = "macos")]
pub fn watch_languages(check: impl Fn() + 'static) {
    use objc2_app_kit::NSMenuDidBeginTrackingNotification;
    use objc2_foundation::{
        NSCurrentLocaleDidChangeNotification, NSNotificationCenter, NSOperationQueue,
    };
    let center = NSNotificationCenter::defaultCenter();
    let queue = NSOperationQueue::mainQueue();
    let block = block2::RcBlock::new(move |_| check());
    // SAFETY: both names are constants of the system.
    let names = unsafe {
        [
            NSCurrentLocaleDidChangeNotification,
            NSMenuDidBeginTrackingNotification,
        ]
    };
    for name in names {
        // SAFETY: the block runs on the main queue, and thus on the thread that made it. The center
        // keeps the observer until the program ends.
        unsafe {
            center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                Some(&queue),
                &block,
            );
        }
    }
}

/// A Linux desktop hands its languages to a program at the start, so they never change later.
#[cfg(not(target_os = "macos"))]
pub fn watch_languages(_: impl Fn() + 'static) {}

/// Lets the menu and its submenus run from right to left, or from left to right.
#[cfg(target_os = "macos")]
pub fn set_direction(menu: &Menu, rtl: bool) {
    use objc2_app_kit::{NSMenu, NSUserInterfaceLayoutDirection};
    use tray_icon::menu::ContextMenu;
    let direction = if rtl {
        NSUserInterfaceLayoutDirection::RightToLeft
    } else {
        NSUserInterfaceLayoutDirection::LeftToRight
    };
    // SAFETY: this is the menu's own NSMenu, which lives as long as `menu`. A `Menu` never leaves the
    // main thread.
    let menu = unsafe { &*menu.ns_menu().cast::<NSMenu>() };
    menu.setUserInterfaceLayoutDirection(direction);
    for submenu in menu.itemArray().iter().filter_map(|item| item.submenu()) {
        submenu.setUserInterfaceLayoutDirection(direction);
    }
}

/// The Linux desktop draws the menu and decides about its direction.
#[cfg(not(target_os = "macos"))]
pub fn set_direction(_: &Menu, _: bool) {}
