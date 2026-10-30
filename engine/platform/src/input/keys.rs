//! Physical keys, named like the W3C KeyboardEvent `code` values ("UI Events KeyboardEvent
//! code Values", https://www.w3.org/TR/uievents-code/, sections 3.1 to 3.6; the legacy keys of
//! section 3.7 are left out). A key is a position on the keyboard, not the character it types,
//! so bindings work on every layout. Generated from the spec's list on 2026-10-30.

macro_rules! keys {
    ($($name:ident),* $(,)?) => {
        /// A physical key.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Key {
            $($name),*
        }

        impl Key {
            /// Every key, in the spec's order.
            pub const ALL: &'static [Key] = &[$(Key::$name),*];

            /// The W3C `code` value, for example `"KeyW"`.
            pub fn code(self) -> &'static str {
                match self {
                    $(Key::$name => stringify!($name)),*
                }
            }

            /// The key with this W3C `code` value.
            pub fn from_code(code: &str) -> Option<Key> {
                match code {
                    $(stringify!($name) => Some(Key::$name),)*
                    _ => None,
                }
            }
        }
    };
}

keys! {
    Backquote, Backslash, BracketLeft, BracketRight, Comma, Digit0, Digit1, Digit2, Digit3,
    Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Equal, IntlBackslash, IntlRo, IntlYen,
    KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO,
    KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ, Minus, Period, Quote,
    Semicolon, Slash, AltLeft, AltRight, Backspace, CapsLock, ContextMenu, ControlLeft,
    ControlRight, Enter, MetaLeft, MetaRight, ShiftLeft, ShiftRight, Space, Tab, Convert,
    KanaMode, Lang1, Lang2, Lang3, Lang4, Lang5, NonConvert, Delete, End, Help, Home, Insert,
    PageDown, PageUp, ArrowDown, ArrowLeft, ArrowRight, ArrowUp, NumLock, Numpad0, Numpad1,
    Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9, NumpadAdd,
    NumpadBackspace, NumpadClear, NumpadClearEntry, NumpadComma, NumpadDecimal, NumpadDivide,
    NumpadEnter, NumpadEqual, NumpadHash, NumpadMemoryAdd, NumpadMemoryClear,
    NumpadMemoryRecall, NumpadMemoryStore, NumpadMemorySubtract, NumpadMultiply,
    NumpadParenLeft, NumpadParenRight, NumpadStar, NumpadSubtract, Escape, F1, F2, F3, F4, F5,
    F6, F7, F8, F9, F10, F11, F12, Fn, FnLock, PrintScreen, ScrollLock, Pause, BrowserBack,
    BrowserFavorites, BrowserForward, BrowserHome, BrowserRefresh, BrowserSearch, BrowserStop,
    Eject, LaunchApp1, LaunchApp2, LaunchMail, MediaPlayPause, MediaSelect, MediaStop,
    MediaTrackNext, MediaTrackPrevious, Power, Sleep, AudioVolumeDown, AudioVolumeMute,
    AudioVolumeUp, WakeUp,
}
