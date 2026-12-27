//! Measures the real About window and scrolls it with key events. AppKit wants the main thread, so
//! this test has its own `main`. The window never comes to the screen and takes no focus.
#[cfg(target_os = "macos")]
fn main() {
    let mtm = objc2::MainThreadMarker::new().expect("this is the main thread");
    if objc2_app_kit::NSScreen::screens(mtm).is_empty() {
        println!("NOT RUN: the About window needs a desktop session");
        return;
    }
    for (name, test) in window::TESTS {
        test();
        println!("test {name} ... ok");
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod window {
    use flipper_mcp_relay::{
        APP_NAME,
        about::About,
        i18n::{Language, Message},
        notes::{Block, Kind, Notes, Span},
    };
    use objc2::{Message as _, rc::Retained};
    use objc2_app_kit::{
        NSBox, NSBoxType, NSEvent, NSEventModifierFlags, NSEventType, NSResponder, NSScrollView,
        NSTextField, NSTextView, NSView,
    };
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize, NSString};

    pub const TESTS: [(&str, fn()); 5] = [
        (
            "the_window_has_one_size_for_every_text",
            the_window_has_one_size_for_every_text,
        ),
        (
            "keys_reach_the_last_line_and_leave_the_panel",
            keys_reach_the_last_line_and_leave_the_panel,
        ),
        ("long_lines_wrap", long_lines_wrap),
        (
            "a_low_screen_shortens_only_the_panel",
            a_low_screen_shortens_only_the_panel,
        ),
        (
            "every_language_shows_name_and_version_once",
            every_language_shows_name_and_version_once,
        ),
    ];
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    const LAST: &str = "the very last entry";

    fn block(kind: Kind, text: &str) -> Block {
        Block {
            kind,
            depth: usize::from(kind == Kind::Text),
            marker: (kind == Kind::Text).then(|| "•".to_owned()),
            spans: vec![Span {
                text: text.to_owned(),
                ..Span::default()
            }],
        }
    }

    fn notes(blocks: Vec<Block>) -> Notes {
        Notes {
            version: VERSION.to_owned(),
            date: None,
            blocks,
        }
    }

    fn long_notes() -> Notes {
        let mut blocks: Vec<Block> = (1..1000)
            .map(|number| block(Kind::Text, &format!("Entry {number}")))
            .collect();
        blocks.push(block(Kind::Text, LAST));
        notes(blocks)
    }

    fn open(notes: Option<&Notes>) -> Parts {
        Parts::of(About::new(notes, Language::English))
    }

    struct Parts {
        about: About,
        panel: Retained<NSBox>,
        scroll: Retained<NSScrollView>,
        text: Retained<NSTextView>,
        labels: Vec<Retained<NSTextField>>,
    }

    impl Parts {
        fn of(about: About) -> Self {
            let window = about.window();
            window.layoutIfNeeded();
            let mut views = Vec::new();
            collect(&window.contentView().unwrap(), &mut views);
            let panel = all::<NSBox>(&views)
                .into_iter()
                .find(|view| view.boxType() == NSBoxType::Custom)
                .unwrap();
            let [scroll] = all::<NSScrollView>(&views).try_into().unwrap();
            let [text] = all::<NSTextView>(&views).try_into().unwrap();
            let labels = all::<NSTextField>(&views);
            Self {
                about,
                panel,
                scroll,
                text,
                labels,
            }
        }

        fn size(&self) -> (f64, f64) {
            let size = self.about.window().frame().size;
            (size.width, size.height)
        }

        fn panel_height(&self) -> f64 {
            self.panel.frame().size.height
        }

        fn label_frames(&self) -> Vec<NSRect> {
            let on_window = |label: &Retained<NSTextField>| {
                let frame = label.convertRect_toView(label.bounds(), None);
                // Measured from the top, because the origin moves with the height of the window.
                let top = self.about.window().frame().size.height - frame.origin.y;
                NSRect::new(NSPoint::new(frame.origin.x, top), frame.size)
            };
            self.labels.iter().map(on_window).collect()
        }

        fn position(&self) -> f64 {
            self.scroll.contentView().bounds().origin.y
        }

        /// How far the text can move.
        fn range(&self) -> f64 {
            let visible = self.scroll.contentView().bounds().size.height;
            (self.text.frame().size.height - visible).max(0.0)
        }

        fn press(&self, key: u32, code: u16) {
            let window = self.about.window();
            let characters = NSString::from_str(&char::from_u32(key).unwrap().to_string());
            let flags = if key >= 0xf700 {
                NSEventModifierFlags::Function
            } else {
                NSEventModifierFlags::empty()
            };
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown,
                NSPoint::ZERO,
                flags,
                0.0,
                window.windowNumber(),
                None,
                &characters,
                &characters,
                false,
                code,
            )
            .unwrap();
            window.sendEvent(&event);
            // Scrolling is animated: wait until it stands still, at most two seconds.
            let mut before = f64::NAN;
            for _ in 0..20 {
                let until = NSDate::dateWithTimeIntervalSinceNow(0.1);
                NSRunLoop::currentRunLoop().runUntilDate(&until);
                if self.position() == before {
                    break;
                }
                before = self.position();
            }
        }

        fn has_focus(&self) -> bool {
            let text: &NSResponder = &self.text;
            self.about
                .window()
                .firstResponder()
                .is_some_and(|focused| *focused == *text)
        }
    }

    fn collect(view: &NSView, found: &mut Vec<Retained<NSView>>) {
        found.push(view.retain());
        for child in view.subviews().iter() {
            collect(&child, found);
        }
    }

    fn all<T: objc2::DowncastTarget>(views: &[Retained<NSView>]) -> Vec<Retained<T>> {
        views
            .iter()
            .filter_map(|view| view.clone().downcast::<T>().ok())
            .collect()
    }

    fn the_window_has_one_size_for_every_text() {
        let short = open(Some(&notes(vec![block(Kind::Text, "One entry")])));
        let empty = open(None);
        let long = open(Some(&long_notes()));
        for parts in [&short, &empty, &long] {
            assert_eq!(parts.panel_height(), 450.0);
            assert_eq!((parts.size(), parts.size().0), (short.size(), 520.0));
            assert_eq!(
                parts.panel.frame().origin.x,
                20.0,
                "the same margin on both sides"
            );
            assert_eq!(parts.label_frames(), short.label_frames());
            assert_eq!(parts.position(), 0.0);
        }
        assert_eq!((short.range(), empty.range()), (0.0, 0.0));
        assert!(long.range() > 10_000.0, "{}", long.range());
        let dated = open(Some(&Notes {
            date: Some("2026-12-31".to_owned()),
            ..long_notes()
        }));
        let shows_date =
            |label: &Retained<NSTextField>| label.stringValue().to_string() == "2026-12-31";
        assert!(dated.labels.iter().any(shows_date) && !long.labels.iter().any(shows_date));
        assert_eq!(dated.panel_height(), 450.0);
        let fallback = Message::NoReleaseNotes.text(Language::English);
        assert_eq!(empty.text.string().to_string(), fallback);
    }

    fn keys_reach_the_last_line_and_leave_the_panel() {
        let long = open(Some(&long_notes()));
        let (size, labels) = (long.size(), long.label_frames());
        assert!(long.has_focus());
        long.press(0xf701, 125); // Down
        assert!(long.position() > 0.0);
        long.press(0xf72d, 121); // Page Down
        assert!(long.position() > 300.0, "{}", long.position());
        long.press(0xf72b, 119); // End
        assert!(long.text.string().to_string().ends_with(LAST));
        assert_eq!(long.position(), long.range(), "the last line is visible");
        assert_eq!((long.size(), long.label_frames()), (size, labels));
        long.about.translate(Language::German);
        assert_eq!(
            long.position(),
            long.range(),
            "a new language moves nothing"
        );
        long.press(0xf729, 115); // Home
        assert_eq!(long.position(), 0.0);
        long.press(0x09, 48); // Tab
        assert!(!long.has_focus());
    }

    fn long_lines_wrap() {
        let url = format!("https://example.invalid/{}", "path".repeat(200));
        let code = format!("first line\n    indented\n{}", "x".repeat(900));
        let parts = open(Some(&notes(vec![
            block(Kind::Text, &url),
            block(Kind::Code, &code),
            block(Kind::Text, LAST),
        ])));
        let text = parts.text.string().to_string();
        assert!(text.contains(&url) && text.contains(&code), "{text}");
        let visible = parts.scroll.contentView().bounds().size.width;
        assert!(parts.text.frame().size.width <= visible);
        // SAFETY: the view keeps both objects.
        let (layout, container) = unsafe {
            (
                parts.text.layoutManager().unwrap(),
                parts.text.textContainer().unwrap(),
            )
        };
        layout.ensureLayoutForTextContainer(&container);
        let used = layout.usedRectForTextContainer(&container);
        assert!(used.size.width <= container.size().width);
        assert!(used.size.height > 200.0, "the long lines take many lines");
        assert_eq!(parts.panel_height(), 450.0);
    }

    fn a_low_screen_shortens_only_the_panel() {
        let parts = open(Some(&long_notes()));
        let (size, labels) = (parts.size(), parts.label_frames());
        let area = |height| NSRect::new(NSPoint::new(0.0, 50.0), NSSize::new(1024.0, height));
        parts.about.fit_into(area(500.0));
        assert_eq!(parts.size(), (size.0, 500.0));
        assert_eq!(parts.about.window().frame().origin.y, 50.0);
        assert!(parts.panel_height() < 450.0 && parts.panel_height() > 200.0);
        assert_eq!(parts.label_frames(), labels, "everything else stays");
        parts.about.fit_into(area(1000.0));
        assert_eq!((parts.size(), parts.panel_height()), (size, 450.0));
    }

    fn every_language_shows_name_and_version_once() {
        let parts = open(None);
        for language in Language::ALL {
            parts.about.translate(language);
            parts.about.window().layoutIfNeeded();
            assert_eq!(parts.panel_height(), 450.0, "{}", language.id());
            let title = Message::About {
                app: APP_NAME.into(),
            };
            assert_eq!(
                parts.about.window().title().to_string(),
                title.text(language)
            );
            let mut texts: Vec<String> = parts
                .labels
                .iter()
                .map(|label| label.stringValue().to_string())
                .collect();
            assert!(texts.contains(&APP_NAME.to_owned()));
            assert!(texts.contains(&Message::WhatsNew.text(language)));
            texts.push(parts.text.string().to_string());
            let versions = texts.iter().filter(|text| text.contains(VERSION)).count();
            assert_eq!(versions, 1, "{texts:?}");
            for label in &parts.labels {
                let needed = label.intrinsicContentSize().width;
                assert!(label.frame().size.width >= needed, "{}", language.id());
            }
        }
    }
}
