//! The About window of the Mac: the icon, the name and the version of the app, and below them what is
//! new in this version in a panel that scrolls. `build.rs` has put the notes into the program, so the
//! window needs neither the source nor a network.
use crate::{
    APP_NAME,
    i18n::{Language, Message},
    notes::{Block, Kind, Notes, Span},
};
use objc2::{
    AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool},
    sel,
};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSApplicationDidChangeScreenParametersNotification,
    NSAutoresizingMaskOptions, NSBackingStoreType, NSBox, NSBoxType, NSColor, NSEvent,
    NSEventModifierFlags, NSFont, NSFontAttributeName, NSFontDescriptorSymbolicTraits,
    NSFontTextStyle, NSFontTextStyleBody, NSFontTextStyleHeadline, NSFontTextStyleSubheadline,
    NSFontTextStyleTitle2, NSFontWeightRegular, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSImage, NSImageView, NSLayoutAttribute, NSLayoutConstraint,
    NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSResponder, NSScreen, NSScrollView,
    NSStackView, NSTextAlignment, NSTextField, NSTextTab, NSTextView, NSTitlePosition,
    NSUserInterfaceLayoutOrientation, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowDidChangeScreenNotification, NSWindowStyleMask, NSWritingDirection,
};
use objc2_foundation::{
    NSArray, NSAttributedString, NSBundle, NSData, NSDictionary, NSEdgeInsets,
    NSMutableAttributedString, NSNotification, NSNotificationCenter, NSPoint, NSRange, NSRect,
    NSSize, NSString,
};
use std::cell::{Cell, OnceCell};

/// The size of the panel in points, with its border.
const PANEL: NSSize = NSSize::new(480.0, 450.0);
const MARGIN: f64 = 20.0;
const ICON_SIDE: f64 = 64.0;
/// How far each level of a list moves to the right.
const INDENT: f64 = 18.0;
/// For a program outside of an app bundle, which has no icon of its own.
const PROJECT_ICON: &[u8] = include_bytes!("../../assets/flipper.png");
const BUNDLED_NOTES: &str = include_str!(concat!(env!("OUT_DIR"), "/notes.json"));

/// The notes of the running version, as the build has bundled them.
pub fn bundled_notes() -> Option<Notes> {
    read_notes(BUNDLED_NOTES, env!("CARGO_PKG_VERSION"))
}

/// Notes of another version are as good as none.
fn read_notes(bundle: &str, running: &str) -> Option<Notes> {
    serde_json::from_str::<Option<Notes>>(bundle)
        .inspect_err(|error| tracing::error!("The bundled release notes are damaged: {error}"))
        .ok()
        .flatten()
        .filter(|notes| notes.version == running && !notes.blocks.is_empty())
}

pub struct About {
    window: Retained<AboutWindow>,
    version: Retained<NSTextField>,
    heading: Retained<NSTextField>,
    text: Retained<NotesView>,
    has_notes: bool,
    language: Cell<Option<Language>>,
}

impl About {
    /// Makes the window without showing it. Must run on the main thread.
    pub fn new(notes: Option<&Notes>, language: Language) -> Self {
        let mtm = MainThreadMarker::new().expect("windows belong to the main thread");
        let icon = NSImageView::imageViewWithImage(&icon(mtm), mtm);
        icon.setAccessibilityElement(false);
        fix_size(&icon, NSSize::new(ICON_SIDE, ICON_SIDE));
        // SAFETY: constants of the system.
        let (title, subtitle, headline) = unsafe {
            (
                NSFontTextStyleTitle2,
                NSFontTextStyleSubheadline,
                NSFontTextStyleHeadline,
            )
        };
        let name = label(APP_NAME, &styled(&font(title), true, false), mtm);
        let version = label("", &font(subtitle), mtm);
        version.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let date = notes.and_then(|notes| notes.date.as_deref()).map(|date| {
            let date = label(date, &font(subtitle), mtm);
            date.setTextColor(Some(&NSColor::secondaryLabelColor()));
            date.setBaseWritingDirection(NSWritingDirection::LeftToRight);
            date
        });
        let divider = NSBox::new(mtm);
        divider.setBoxType(NSBoxType::Separator);
        let heading = label("", &font(headline), mtm);

        let text = NotesView::new(mtm);
        let scroll = NSScrollView::new(mtm);
        scroll.setHasVerticalScroller(true);
        scroll.setDocumentView(Some(&text));
        text.setEditable(false);
        text.setDrawsBackground(false);
        text.setTextContainerInset(NSSize::new(6.0, 10.0));
        scroll.setDrawsBackground(false);
        scroll.setAutohidesScrollers(true);
        let panel = NSBox::new(mtm);
        panel.setBoxType(NSBoxType::Custom);
        panel.setTitlePosition(NSTitlePosition::NoTitle);
        panel.setCornerRadius(8.0);
        panel.setFillColor(&NSColor::textBackgroundColor());
        panel.setContentView(Some(&scroll));
        let height = fix_size(&panel, PANEL);
        // Only the limit below is stronger, and every label is.
        height.setPriority(740.0);

        let mut views: Vec<&NSView> = vec![&icon, &name, &version];
        if let Some(date) = &date {
            views.push(date);
        }
        let last_detail = views[views.len() - 1];
        views.extend_from_slice(&[&divider, &heading, &panel]);
        let stack = NSStackView::stackViewWithViews(&NSArray::from_slice(&views), mtm);
        stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        stack.setAlignment(NSLayoutAttribute::CenterX);
        stack.setSpacing(2.0);
        stack.setCustomSpacing_afterView(8.0, &icon);
        stack.setCustomSpacing_afterView(14.0, last_detail);
        stack.setCustomSpacing_afterView(14.0, &divider);
        stack.setCustomSpacing_afterView(8.0, &heading);
        stack.setEdgeInsets(NSEdgeInsets {
            top: 12.0,
            left: 0.0,
            bottom: MARGIN,
            right: 0.0,
        });
        let full_width: [&NSView; 2] = [&divider, &heading];
        for view in full_width {
            view.widthAnchor()
                .constraintEqualToAnchor(&panel.widthAnchor())
                .setActive(true);
        }
        let width = PANEL.width + 2.0 * MARGIN;
        stack
            .widthAnchor()
            .constraintEqualToConstant(width)
            .setActive(true);
        let limit = stack
            .heightAnchor()
            .constraintLessThanOrEqualToConstant(10_000.0);
        limit.setPriority(999.0);
        limit.setActive(true);

        let window = AboutWindow::new(mtm);
        let content = window.contentView().expect("a new window has a content");
        content.addSubview(&stack);
        stack.setTranslatesAutoresizingMaskIntoConstraints(false);
        for (edge, of_window) in [
            (stack.topAnchor(), content.topAnchor()),
            (stack.bottomAnchor(), content.bottomAnchor()),
        ] {
            edge.constraintEqualToAnchor(&of_window).setActive(true);
        }
        for (edge, of_window) in [
            (stack.leadingAnchor(), content.leadingAnchor()),
            (stack.trailingAnchor(), content.trailingAnchor()),
        ] {
            edge.constraintEqualToAnchor(&of_window).setActive(true);
        }
        window
            .ivars()
            .set(Parts {
                stack,
                limit,
                panel,
                text: text.clone(),
            })
            .unwrap_or_else(|_| unreachable!("a new window has no parts"));
        if let Some(notes) = notes {
            set_text(&text, &rich_text(notes));
        }
        let about = Self {
            window,
            version,
            heading,
            text,
            has_notes: notes.is_some(),
            language: Cell::new(None),
        };
        about.translate(language);
        if let Some(screen) = NSScreen::mainScreen(mtm) {
            let area = screen.visibleFrame();
            about.window.setFrameOrigin(area.origin);
            about.fit_into(area);
        }
        about.window.center();
        about.window.makeFirstResponder(Some(&about.text));
        about
    }

    pub fn window(&self) -> &NSWindow {
        &self.window
    }

    pub fn is_open(&self) -> bool {
        self.window.isVisible()
    }

    /// Brings the window in front of every app. The panel stays where somebody was reading.
    pub fn show(&self) {
        let app = NSApplication::sharedApplication(self.window.mtm());
        // `activate` replaces it only since macOS 14.
        #[expect(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.window.makeKeyAndOrderFront(None);
        // Even if macOS refuses to activate the app.
        self.window.orderFrontRegardless();
    }

    /// The notes themselves stay in the language of the changelog.
    pub fn translate(&self, language: Language) {
        if self.language.replace(Some(language)) == Some(language) {
            return;
        }
        let string = |message: Message| NSString::from_str(&message.text(language));
        self.window.setTitle(&string(Message::About {
            app: APP_NAME.into(),
        }));
        self.version.setStringValue(&string(Message::Version {
            version: env!("CARGO_PKG_VERSION").into(),
        }));
        let heading = string(Message::WhatsNew);
        self.heading.setStringValue(&heading);
        let (alignment, writing) = direction(language.is_rtl());
        self.heading.setAlignment(alignment);
        self.heading.setBaseWritingDirection(writing);
        self.text.setAccessibilityLabel(Some(&heading));
        if !self.has_notes {
            let style = NSMutableParagraphStyle::new();
            style.setAlignment(alignment);
            style.setBaseWritingDirection(writing);
            // SAFETY: a constant of the system.
            let font = font(unsafe { NSFontTextStyleBody });
            let text = piece(
                &string(Message::NoReleaseNotes),
                &font,
                &NSColor::secondaryLabelColor(),
                &style,
            );
            set_text(&self.text, &text);
        }
        self.window.fit_on_screen();
    }

    /// Sizes the window for its content. In an area that is too low, the panel becomes shorter.
    pub fn fit_into(&self, area: NSRect) {
        self.window.fit_into(area);
    }
}

/// What the window itself has to change.
struct Parts {
    stack: Retained<NSStackView>,
    limit: Retained<NSLayoutConstraint>,
    panel: Retained<NSBox>,
    text: Retained<NotesView>,
}

define_class!(
    // SAFETY: NSWindow may have subclasses, and this one does not implement Drop.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[name = "FlipperMCPAboutWindow"]
    #[ivars = OnceCell<Parts>]
    struct AboutWindow;

    impl AboutWindow {
        /// Escape.
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _: Option<&AnyObject>) {
            self.close();
        }

        /// An app without a Dock icon stays in front even without a window. Hiding it gives the keyboard
        /// back to the app that was in front before; the icon in the menu bar stays.
        #[unsafe(method(close))]
        fn close_and_hide(&self) {
            // SAFETY: the method of the superclass has this signature.
            let () = unsafe { msg_send![super(self), close] };
            NSApplication::sharedApplication(self.mtm()).hide(None);
        }

        /// Usually the main menu defines these shortcuts, but an app in the menu bar has none.
        #[unsafe(method(performKeyEquivalent:))]
        fn shortcut(&self, event: &NSEvent) -> Bool {
            let modifiers = event.modifierFlags()
                & (NSEventModifierFlags::Command
                    | NSEventModifierFlags::Shift
                    | NSEventModifierFlags::Option
                    | NSEventModifierFlags::Control);
            let key = event
                .charactersIgnoringModifiers()
                .filter(|_| modifiers == NSEventModifierFlags::Command)
                .map(|key| key.to_string());
            let action = match key.as_deref() {
                Some("w") => sel!(performClose:),
                Some("c") => sel!(copy:),
                Some("a") => sel!(selectAll:),
                // SAFETY: the method of the superclass has this signature.
                _ => return unsafe { msg_send![super(self), performKeyEquivalent: event] },
            };
            let done = self.firstResponder().is_some_and(|focused| {
                // SAFETY: all three actions take any sender.
                unsafe { focused.tryToPerform_with(action, Some(self)) }
            });
            done.into()
        }

        #[unsafe(method(makeFirstResponder:))]
        fn focus(&self, responder: Option<&NSResponder>) -> Bool {
            // SAFETY: the method of the superclass has this signature.
            let accepted = unsafe { msg_send![super(self), makeFirstResponder: responder] };
            self.show_focus();
            accepted
        }

        #[unsafe(method(becomeKeyWindow))]
        fn become_key(&self) {
            // SAFETY: the method of the superclass has this signature.
            let () = unsafe { msg_send![super(self), becomeKeyWindow] };
            self.show_focus();
        }

        #[unsafe(method(resignKeyWindow))]
        fn resign_key(&self) {
            // SAFETY: the method of the superclass has this signature.
            let () = unsafe { msg_send![super(self), resignKeyWindow] };
            self.show_focus();
        }

        #[unsafe(method(screenChanged:))]
        fn screen_changed(&self, _: &NSNotification) {
            self.fit_on_screen();
        }
    }
);

define_class!(
    // SAFETY: NSTextView may have subclasses, and this one does not implement Drop.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    #[name = "FlipperMCPNotesView"]
    struct NotesView;

    impl NotesView {
        /// A text view scrolls to its insertion point when its size changes, for example because the
        /// scroll bar appears. Nobody edits this text, so it stays where it is.
        #[unsafe(method(setFrameSize:))]
        fn resize(&self, size: NSSize) {
            let position = self.visibleRect().origin;
            // SAFETY: the method of the superclass has this signature.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.scrollPoint(position);
        }
    }
);

impl NotesView {
    /// As wide as the panel and as high as its text.
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        let frame = NSRect::new(NSPoint::ZERO, PANEL);
        // SAFETY: the initializer of the superclass has this signature.
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setMinSize(NSSize::ZERO);
        view.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
        view.setVerticallyResizable(true);
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        view
    }
}

impl AboutWindow {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(OnceCell::new());
        let content = NSRect::new(NSPoint::ZERO, PANEL);
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        // SAFETY: the initializer of the superclass has this signature.
        let window: Retained<Self> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: content,
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        // SAFETY: `Retained` alone decides when the window is released.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setCollectionBehavior(NSWindowCollectionBehavior::MoveToActiveSpace);
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the names are constants of the system, and the method takes a notification. The
        // center forgets a released observer by itself.
        unsafe {
            let changed = sel!(screenChanged:);
            center.addObserver_selector_name_object(
                &window,
                changed,
                Some(NSWindowDidChangeScreenNotification),
                Some(&window),
            );
            center.addObserver_selector_name_object(
                &window,
                changed,
                Some(NSApplicationDidChangeScreenParametersNotification),
                None,
            );
        }
        window
    }

    /// The border of the panel shows whether the keys scroll it.
    fn show_focus(&self) {
        let Some(Parts { panel, text, .. }) = self.ivars().get() else {
            return;
        };
        let text: &NSResponder = text;
        let focused = self.isKeyWindow()
            && self
                .firstResponder()
                .is_some_and(|focused| *focused == *text);
        let (width, color) = if focused {
            (3.0, NSColor::keyboardFocusIndicatorColor())
        } else {
            (1.0, NSColor::separatorColor())
        };
        panel.setBorderWidth(width);
        panel.setBorderColor(&color);
        // The text keeps its place under both borders.
        panel.setContentViewMargins(NSSize::new(3.0 - width, 3.0 - width));
    }

    fn fit_on_screen(&self) {
        if let Some(screen) = self.screen() {
            self.fit_into(screen.visibleFrame());
        }
    }

    fn fit_into(&self, area: NSRect) {
        let Some(Parts { stack, limit, .. }) = self.ivars().get() else {
            return;
        };
        let frame = self.frame();
        let title_bar = frame.size.height - self.contentRectForFrameRect(frame).size.height;
        limit.setConstant(area.size.height - title_bar);
        let content = NSRect::new(NSPoint::ZERO, stack.fittingSize());
        let size = self.frameRectForContentRect(content).size;
        // The title bar stays in its place as long as the whole window is visible.
        let top = frame.origin.y + frame.size.height;
        let lowest = area.origin.y;
        let highest = lowest + area.size.height - size.height;
        let y = (top - size.height).min(highest).max(lowest);
        let origin = NSPoint::new(frame.origin.x, y);
        self.setFrame_display(NSRect::new(origin, size), true);
    }
}

/// The app's icon as the Finder shows it.
fn icon(mtm: MainThreadMarker) -> Retained<NSImage> {
    let own = NSBundle::mainBundle()
        .bundleIdentifier()
        .and_then(|_| NSApplication::sharedApplication(mtm).applicationIconImage());
    own.or_else(|| NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(PROJECT_ICON)))
        .unwrap_or_default()
}

fn font(style: &NSFontTextStyle) -> Retained<NSFont> {
    // SAFETY: there are no options.
    unsafe { NSFont::preferredFontForTextStyle_options(style, &NSDictionary::new()) }
}

fn styled(font: &NSFont, bold: bool, italic: bool) -> Retained<NSFont> {
    let descriptor = font.fontDescriptor();
    let mut traits = descriptor.symbolicTraits();
    traits.set(NSFontDescriptorSymbolicTraits::TraitBold, bold);
    traits.set(NSFontDescriptorSymbolicTraits::TraitItalic, italic);
    let descriptor = descriptor.fontDescriptorWithSymbolicTraits(traits);
    NSFont::fontWithDescriptor_size(&descriptor, font.pointSize())
        .unwrap_or_else(|| NSFont::systemFontOfSize(font.pointSize()))
}

fn label(text: &str, font: &NSFont, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(font));
    label
}

/// Gives a view its size and returns the constraint of the height.
fn fix_size(view: &NSView, size: NSSize) -> Retained<NSLayoutConstraint> {
    let width = view.widthAnchor().constraintEqualToConstant(size.width);
    width.setActive(true);
    let height = view.heightAnchor().constraintEqualToConstant(size.height);
    height.setActive(true);
    height
}

fn direction(rtl: bool) -> (NSTextAlignment, NSWritingDirection) {
    if rtl {
        (NSTextAlignment::Right, NSWritingDirection::RightToLeft)
    } else {
        (NSTextAlignment::Left, NSWritingDirection::LeftToRight)
    }
}

/// Shows a text and measures all of it, so that the scroll bar and the End key are right at once. For
/// that, the view changes to its older layout manager. The newer one guesses what is not visible yet.
fn set_text(view: &NSTextView, text: &NSAttributedString) {
    // SAFETY: the view keeps all three objects, and only this view uses them.
    let parts = unsafe {
        view.layoutManager()
            .zip(view.textStorage())
            .zip(view.textContainer())
    };
    if let Some(((layout, storage), container)) = parts {
        storage.setAttributedString(text);
        view.setSelectedRange(NSRange::new(0, 0));
        layout.ensureLayoutForTextContainer(&container);
    }
}

fn piece(
    text: &NSString,
    font: &NSFont,
    color: &NSColor,
    paragraph: &NSMutableParagraphStyle,
) -> Retained<NSAttributedString> {
    // SAFETY: constants of the system, each with a value of the type that belongs to it.
    unsafe {
        let attributes = NSDictionary::from_slices(
            &[
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ],
            &[font.as_ref(), color.as_ref(), paragraph.as_ref()],
        );
        NSAttributedString::initWithString_attributes(
            NSAttributedString::alloc(),
            text,
            Some(&attributes),
        )
    }
}

/// The notes with fonts and indents. Changelogs are written in English, from left to right.
fn rich_text(notes: &Notes) -> Retained<NSMutableAttributedString> {
    // SAFETY: a constant of the system.
    let body = font(unsafe { NSFontTextStyleBody });
    let rich = NSMutableAttributedString::new();
    for block in &notes.blocks {
        let lines = lines(block);
        for (index, line) in lines.iter().enumerate() {
            let paragraph = paragraph(block, index + 1 == lines.len());
            for (text, span) in line {
                let bold = span.bold || block.kind == Kind::Heading;
                let font = if span.code || block.kind == Kind::Code {
                    // SAFETY: constants of the system.
                    let (regular, semibold) =
                        unsafe { (NSFontWeightRegular, NSFontWeightSemibold) };
                    let weight = if bold { semibold } else { regular };
                    NSFont::monospacedSystemFontOfSize_weight(body.pointSize() - 1.0, weight)
                } else {
                    styled(&body, bold, span.italic)
                };
                let text = NSString::from_str(text);
                rich.appendAttributedString(&piece(
                    &text,
                    &font,
                    &NSColor::labelColor(),
                    &paragraph,
                ));
            }
        }
    }
    // A line break at the end would add an empty line.
    if let Some(last) = rich.length().checked_sub(1) {
        rich.deleteCharactersInRange(NSRange::new(last, 1));
    }
    rich
}

/// The paragraphs of a block with their line breaks: one for each line of code, otherwise one.
fn lines(block: &Block) -> Vec<Vec<(String, Span)>> {
    let mut lines = vec![Vec::new()];
    if let Some(marker) = &block.marker {
        lines[0].push((format!("{marker}\t"), Span::default()));
    }
    for span in &block.spans {
        if block.kind == Kind::Code {
            for (index, line) in span.text.split('\n').enumerate() {
                if index > 0 {
                    lines.push(Vec::new());
                }
                if let Some(last) = lines.last_mut() {
                    last.push((line.to_owned(), span.clone()));
                }
            }
        } else {
            // This character breaks a line inside of a paragraph.
            let text = span.text.replace('\n', "\u{2028}");
            lines[0].push((text, span.clone()));
        }
    }
    for line in &mut lines {
        line.push(("\n".to_owned(), Span::default()));
    }
    lines
}

fn paragraph(block: &Block, last_line: bool) -> Retained<NSMutableParagraphStyle> {
    let style = NSMutableParagraphStyle::new();
    let (alignment, writing) = direction(false);
    style.setAlignment(alignment);
    style.setBaseWritingDirection(writing);
    let indent = INDENT * block.depth as f64;
    style.setHeadIndent(indent);
    let hanging = if block.marker.is_some() { INDENT } else { 0.0 };
    style.setFirstLineHeadIndent(indent - hanging);
    // SAFETY: there are no options.
    let tab = unsafe {
        NSTextTab::initWithTextAlignment_location_options(
            NSTextTab::alloc(),
            alignment,
            indent,
            &NSDictionary::new(),
        )
    };
    style.setTabStops(Some(&NSArray::from_retained_slice(&[tab])));
    if block.kind == Kind::Heading {
        style.setParagraphSpacingBefore(8.0);
    }
    style.setParagraphSpacing(if last_line { 6.0 } else { 0.0 });
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_version_has_notes() {
        let notes = bundled_notes().expect("CHANGELOG.md has a section for this version");
        assert_eq!(notes.version, env!("CARGO_PKG_VERSION"));
        assert!(!BUNDLED_NOTES.contains("Unreleased"));
    }

    #[test]
    fn stale_damaged_or_empty_notes_are_not_shown() {
        let bundle = |version: &str, blocks: &str| {
            format!(r#"{{"version":"{version}","date":null,"blocks":[{blocks}]}}"#)
        };
        let block = r#"{"kind":"Text","depth":0,"marker":null,"spans":[]}"#;
        assert!(read_notes(&bundle("1.9.0", block), "1.9.0").is_some());
        for (bundle, running) in [
            (bundle("1.9.0", block), "1.10.0"),
            (bundle("1.9.0", block), "1.9.0-rc.1"),
            (bundle("1.9.0", ""), "1.9.0"),
            ("null".into(), "1.9.0"),
            (String::new(), "1.9.0"),
            (r#"{"version":"1.9.0"}"#.into(), "1.9.0"),
        ] {
            assert_eq!(read_notes(&bundle, running), None, "{bundle}");
        }
    }
}
