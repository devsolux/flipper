//! What the tray needs from the desktop itself: the user's preferred languages, a menu that runs in
//! the direction of its language, and the look of a Mac menu.
use tray_icon::{TrayIcon, menu::Menu};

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

/// The width in points at which the details of a state continue on a new line.
#[cfg(target_os = "macos")]
const STATE_WIDTH: f64 = 260.0;
/// Where the text of a menu item starts, in points.
#[cfg(target_os = "macos")]
const STATE_MARGIN: f64 = 16.0;

#[cfg(target_os = "macos")]
fn native(menu: &Menu) -> &objc2_app_kit::NSMenu {
    use tray_icon::menu::ContextMenu;
    // SAFETY: this is the menu's own NSMenu, which lives as long as `menu`. A `Menu` never leaves the
    // main thread.
    unsafe { &*menu.ns_menu().cast() }
}

#[cfg(target_os = "macos")]
fn direction(rtl: bool) -> objc2_app_kit::NSUserInterfaceLayoutDirection {
    use objc2_app_kit::NSUserInterfaceLayoutDirection;
    if rtl {
        NSUserInterfaceLayoutDirection::RightToLeft
    } else {
        NSUserInterfaceLayoutDirection::LeftToRight
    }
}

/// Lets the menu and its submenus run from right to left, or from left to right.
#[cfg(target_os = "macos")]
pub fn set_direction(menu: &Menu, rtl: bool) {
    let (menu, direction) = (native(menu), direction(rtl));
    menu.setUserInterfaceLayoutDirection(direction);
    for submenu in menu.itemArray().iter().filter_map(|item| item.submenu()) {
        submenu.setUserInterfaceLayoutDirection(direction);
    }
}

/// The Linux desktop draws the menu and decides about its direction.
#[cfg(not(target_os = "macos"))]
pub fn set_direction(_: &Menu, _: bool) {}

/// Shows a state in the item at `index`: a dot (the item's icon) and a title, with the details in small
/// type below them. macOS dims an item that people cannot choose, and since version 27 it hides icons.
/// Both would make a state hard to read, so the item gets a view of its own.
#[cfg(target_os = "macos")]
pub fn show_state(menu: &Menu, index: usize, title: Option<&str>, details: &[String], rtl: bool) {
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSAutoresizingMaskOptions, NSColor, NSFont, NSFontWeightSemibold, NSImageView,
        NSLayoutAttribute, NSStackView, NSTextAlignment, NSTextField,
        NSUserInterfaceLayoutOrientation, NSView, NSWritingDirection,
    };
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};
    let (Some(mtm), Some(item)) = (
        MainThreadMarker::new(),
        native(menu).itemArray().iter().nth(index),
    ) else {
        return;
    };
    let (alignment, writing) = if rtl {
        (NSTextAlignment::Right, NSWritingDirection::RightToLeft)
    } else {
        (NSTextAlignment::Left, NSWritingDirection::LeftToRight)
    };
    let style = |label: &NSTextField, font: &NSFont, color: &NSColor| {
        label.setFont(Some(font));
        label.setTextColor(Some(color));
        label.setAlignment(alignment);
        label.setBaseWritingDirection(writing);
        label.setSelectable(false);
    };
    let stack = |views: &[&NSView], orientation, edge| {
        let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(views), mtm);
        stack.setOrientation(orientation);
        stack.setAlignment(edge);
        stack.setUserInterfaceLayoutDirection(direction(rtl));
        stack
    };
    let heading = title.map(|title| {
        let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
        // SAFETY: a constant of the system.
        let weight = unsafe { NSFontWeightSemibold };
        let size = NSFont::menuFontOfSize(0.0).pointSize();
        style(
            &label,
            &NSFont::systemFontOfSize_weight(size, weight),
            &NSColor::labelColor(),
        );
        let dot = item
            .image()
            .map(|image| NSImageView::imageViewWithImage(&image, mtm));
        let mut views: Vec<&NSView> = Vec::new();
        if let Some(dot) = &dot {
            views.push(dot);
        }
        views.push(&label);
        let heading = stack(
            &views,
            NSUserInterfaceLayoutOrientation::Horizontal,
            NSLayoutAttribute::CenterY,
        );
        heading.setSpacing(4.0);
        heading
    });
    let details = (!details.is_empty()).then(|| {
        let text = NSString::from_str(&details.join("\n"));
        let label = NSTextField::wrappingLabelWithString(&text, mtm);
        let font = NSFont::menuFontOfSize(NSFont::smallSystemFontSize());
        style(&label, &font, &NSColor::secondaryLabelColor());
        label.setPreferredMaxLayoutWidth(STATE_WIDTH);
        label
    });
    let mut views: Vec<&NSView> = Vec::new();
    if let Some(heading) = &heading {
        views.push(heading);
    }
    if let Some(details) = &details {
        views.push(details);
    }
    let state = stack(
        &views,
        NSUserInterfaceLayoutOrientation::Vertical,
        NSLayoutAttribute::Leading,
    );
    state.setSpacing(2.0);
    // The menu stretches the view to its own width; the margins around the state stay the same.
    let size = state.fittingSize();
    let (margin_x, margin_y) = (STATE_MARGIN, 4.0);
    let view = NSView::initWithFrame(
        NSView::alloc(mtm),
        NSRect::new(
            NSPoint::ZERO,
            NSSize::new(size.width + 2.0 * margin_x, size.height + 2.0 * margin_y),
        ),
    );
    state.setTranslatesAutoresizingMaskIntoConstraints(true);
    state.setFrame(NSRect::new(NSPoint::new(margin_x, margin_y), size));
    state.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
    view.addSubview(&state);
    item.setView(Some(&view));
}

/// A Linux menu has only text, so the item keeps its sentence.
#[cfg(not(target_os = "macos"))]
pub fn show_state(_: &Menu, _: usize, _: Option<&str>, _: &[String], _: bool) {}

/// Dims the icon in the menu bar while no relay runs, and names it for VoiceOver.
#[cfg(target_os = "macos")]
pub fn show_activity(tray: &TrayIcon, running: bool, label: &str) {
    use objc2_app_kit::NSAccessibility;
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return;
    };
    if let Some(button) = tray.ns_status_item().and_then(|item| item.button(mtm)) {
        button.setAppearsDisabled(!running);
        button.setAccessibilityLabel(Some(&objc2_foundation::NSString::from_str(label)));
    }
}

#[cfg(not(target_os = "macos"))]
pub fn show_activity(_: &TrayIcon, _: bool, _: &str) {}
