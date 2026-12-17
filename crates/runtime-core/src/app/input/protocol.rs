pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

use super::Mode;
use kurbo::{Point, Rect};

// Positions, viewport dimensions and caret geometry are physical pixels.
#[derive(Clone, Copy)]
pub struct Viewport {
    pub size: (u32, u32),
    pub scale: f64,
}

pub trait Host {
    fn viewport(&self) -> Viewport;
    fn emit(&self, action: HostAction);
    fn scale_factor(&self) -> f64 {
        self.viewport().scale
    }
}

pub enum HostAction {
    Window { name: String, data: String },
    SetCursor(Cursor),
    SyncTextInput(TextInputState),
    DisableTextInput,
}

// An enable includes the initial area and all non-sensitive context. Updates
// contain only changed fields, so moving the caret rectangle needn't copy text.
pub struct TextInputState {
    /// Host deltas are valid only for this node and visual generation.
    pub client: (u64, Option<crate::MountToken>),
    pub enable: Option<Mode>,
    pub area: Option<Rect>,
    pub surrounding: Option<SurroundingText>,
}

pub struct SurroundingText {
    pub text: String,
    pub anchor: usize,
    pub caret: usize,
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct EventOutcome {
    pub changed: bool,
    pub consumed: bool,
    pub prevent_default: bool,
}
impl EventOutcome {
    pub fn new(changed: bool, consumed: bool) -> Self {
        Self {
            changed,
            consumed,
            prevent_default: consumed,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

/// `None` means the host cannot determine the state of this side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierSides {
    pub left_control: Option<bool>,
    pub right_control: Option<bool>,
    pub left_shift: Option<bool>,
    pub right_shift: Option<bool>,
    pub left_alt: Option<bool>,
    pub right_alt: Option<bool>,
    pub left_meta: Option<bool>,
    pub right_meta: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierDetails {
    pub sides: ModifierSides,
    pub caps_lock: Option<bool>,
    pub num_lock: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyLocation {
    Standard,
    Left,
    Right,
    Numpad,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ElementState {
    Pressed,
    Released,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PointerId(pub usize);
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Mouse,
    Touch(PointerId),
}
impl PointerKind {
    pub fn finger(self) -> Option<PointerId> {
        match self {
            Self::Mouse => None,
            Self::Touch(id) => Some(id),
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Other(u8),
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WheelPhase {
    Started,
    Moved,
    Ended,
    Cancelled,
}
#[derive(Clone, Copy)]
pub enum WheelDelta {
    LineDelta(f32, f32),
    PixelDelta(Point),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct KeyCode(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Named(&'a str),
    Character(&'a str),
    Dead(Option<char>),
}
pub struct KeyEvent<'a> {
    pub physical_key: KeyCode,
    pub logical_key: Key<'a>,
    pub key_without_modifiers: Key<'a>,
    pub location: KeyLocation,
    pub text: Option<&'a str>,
    pub text_with_all_modifiers: Option<&'a str>,
    pub state: ElementState,
    pub repeat: bool,
}

pub enum CompositionEvent {
    Enabled,
    Disabled,
    Preedit(String, Option<(usize, usize)>),
    Commit(String),
    DeleteSurrounding {
        before_bytes: usize,
        after_bytes: usize,
    },
}

pub enum EditCommand {
    Copy,
    Cut,
    Paste(String),
}

impl From<EditCommand> for InputEvent<'_> {
    fn from(command: EditCommand) -> Self {
        Self::Edit(command)
    }
}

// Hosts filter secondary pointers and synthetic keys before dispatch.
pub enum InputEvent<'a> {
    SurfaceResized((u32, u32)),
    ScaleFactorChanged,
    ThemeChanged(bool),
    Focused(bool),
    ModifiersChanged(Modifiers),
    PlatformModifiers {
        modifiers: Modifiers,
        details: ModifierDetails,
    },
    KeyboardInput(KeyEvent<'a>),
    /// Raw spelling/text can differ from what the default editor should insert.
    PlatformKey {
        event: KeyEvent<'a>,
        code: &'a str,
        text: Option<&'a str>,
    },
    PlatformWheel {
        raw: crate::SurfaceWheel,
        delta: WheelDelta,
    },
    Composition(CompositionEvent),
    Edit(EditCommand),
    PointerEntered {
        position: Point,
    },
    PointerMoved {
        position: Point,
        kind: PointerKind,
    },
    PointerLeft {
        position: Option<Point>,
        kind: PointerKind,
    },
    PointerButton {
        position: Point,
        kind: PointerKind,
        button: MouseButton,
        state: ElementState,
    },
    Wheel {
        delta: WheelDelta,
        phase: WheelPhase,
    },
    Pinch(f64),
}

macro_rules! cursors {
    ($($variant:ident => $name:literal),*) => {
        #[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
        pub enum Cursor { #[default] Default, $($variant),* }
        impl std::str::FromStr for Cursor {
            type Err=anyhow::Error;
            fn from_str(name:&str)->anyhow::Result<Self>{
                match name {"default"=>Ok(Self::Default), $($name=>Ok(Self::$variant),)* _=>anyhow::bail!("unknown cursor: {name}")}
            }
        }
        impl Cursor {pub fn name(self)->&'static str {match self {Self::Default=>"default", $(Self::$variant=>$name,)*}}}
    };
}
cursors! {
    ContextMenu=>"context-menu", Help=>"help",Pointer=>"pointer",Progress=>"progress",Wait=>"wait",
    Cell=>"cell",Crosshair=>"crosshair",Text=>"text",VerticalText=>"vertical-text",Alias=>"alias",
    Copy=>"copy",Move=>"move",NoDrop=>"no-drop",NotAllowed=>"not-allowed",Grab=>"grab",Grabbing=>"grabbing",
    EResize=>"e-resize",NResize=>"n-resize",NeResize=>"ne-resize",NwResize=>"nw-resize",SResize=>"s-resize",
    SeResize=>"se-resize",SwResize=>"sw-resize",WResize=>"w-resize",EwResize=>"ew-resize",NsResize=>"ns-resize",
    NeswResize=>"nesw-resize",NwseResize=>"nwse-resize",ColResize=>"col-resize",RowResize=>"row-resize",
    AllScroll=>"all-scroll",ZoomIn=>"zoom-in",ZoomOut=>"zoom-out"
}
// Standard key names are also the non-text tokens accepted by smoke scripts.
#[macro_export]
macro_rules! named_keys { ($define:ident) => { $define! {
    Unidentified Alt AltGraph CapsLock Control Fn FnLock Meta NumLock ScrollLock Shift Symbol
    SymbolLock Hyper Super Enter Tab ArrowDown ArrowLeft ArrowRight ArrowUp End Home PageDown
    PageUp Backspace Clear Copy CrSel Cut Delete EraseEof ExSel Insert Paste Redo Undo Accept
    Again Attn Cancel ContextMenu Escape Execute Find Help Pause Play Props Select ZoomIn ZoomOut
    BrightnessDown BrightnessUp Eject LogOff Power PowerOff PrintScreen Hibernate Standby WakeUp
    AllCandidates Alphanumeric CodeInput Compose Convert Dead FinalMode GroupFirst GroupLast
    GroupNext GroupPrevious ModeChange NextCandidate NonConvert PreviousCandidate Process
    SingleCandidate HangulMode HanjaMode JunjaMode Eisu Hankaku Hiragana HiraganaKatakana
    KanaMode KanjiMode Katakana Romaji Zenkaku ZenkakuHankaku Soft1 Soft2 Soft3 Soft4 ChannelDown
    ChannelUp Close MailForward MailReply MailSend MediaClose MediaFastForward MediaPause
    MediaPlay MediaPlayPause MediaRecord MediaRewind MediaStop MediaTrackNext MediaTrackPrevious
    New Open Print Save SpellCheck Key11 Key12 AudioBalanceLeft AudioBalanceRight
    AudioBassBoostDown AudioBassBoostToggle AudioBassBoostUp AudioFaderFront AudioFaderRear
    AudioSurroundModeNext AudioTrebleDown AudioTrebleUp AudioVolumeDown AudioVolumeUp
    AudioVolumeMute MicrophoneToggle MicrophoneVolumeDown MicrophoneVolumeUp MicrophoneVolumeMute
    SpeechCorrectionList SpeechInputToggle LaunchApplication1 LaunchApplication2 LaunchCalendar
    LaunchContacts LaunchMail LaunchMediaPlayer LaunchMusicPlayer LaunchPhone LaunchScreenSaver
    LaunchSpreadsheet LaunchWebBrowser LaunchWebCam LaunchWordProcessor BrowserBack
    BrowserFavorites BrowserForward BrowserHome BrowserRefresh BrowserSearch BrowserStop
    AppSwitch Call Camera CameraFocus EndCall GoBack GoHome HeadsetHook LastNumberRedial
    Notification MannerMode VoiceDial TV TV3DMode TVAntennaCable TVAudioDescription
    TVAudioDescriptionMixDown TVAudioDescriptionMixUp TVContentsMenu TVDataService TVInput
    TVInputComponent1 TVInputComponent2 TVInputComposite1 TVInputComposite2 TVInputHDMI1
    TVInputHDMI2 TVInputHDMI3 TVInputHDMI4 TVInputVGA1 TVMediaContext TVNetwork TVNumberEntry
    TVPower TVRadioService TVSatellite TVSatelliteBS TVSatelliteCS TVSatelliteToggle
    TVTerrestrialAnalog TVTerrestrialDigital TVTimer AVRInput AVRPower ColorF0Red ColorF1Green
    ColorF2Yellow ColorF3Blue ColorF4Grey ColorF5Brown ClosedCaptionToggle Dimmer DisplaySwap DVR
    Exit FavoriteClear0 FavoriteClear1 FavoriteClear2 FavoriteClear3 FavoriteRecall0
    FavoriteRecall1 FavoriteRecall2 FavoriteRecall3 FavoriteStore0 FavoriteStore1 FavoriteStore2
    FavoriteStore3 Guide GuideNextDay GuidePreviousDay Info InstantReplay Link ListProgram
    LiveContent Lock MediaApps MediaAudioTrack MediaLast MediaSkipBackward MediaSkipForward
    MediaStepBackward MediaStepForward MediaTopMenu NavigateIn NavigateNext NavigateOut
    NavigatePrevious NextFavoriteChannel NextUserProfile OnDemand Pairing PinPDown PinPMove
    PinPToggle PinPUp PlaySpeedDown PlaySpeedReset PlaySpeedUp RandomToggle RcLowBattery
    RecordSpeedNext RfBypass ScanChannelsToggle ScreenModeNext Settings SplitScreenToggle
    STBInput STBPower Subtitle Teletext VideoModeNext Wink ZoomToggle F1 F2 F3 F4 F5 F6 F7 F8 F9
    F10 F11 F12 F13 F14 F15 F16 F17 F18 F19 F20 F21 F22 F23 F24 F25 F26 F27 F28 F29 F30 F31 F32
    F33 F34 F35
} }; }
pub use crate::named_keys;
