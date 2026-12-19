//! The menu bar and the keys behind it. Every command in the window is also a
//! menu item, so it can be found without knowing the shortcut.

use gpui::{actions, App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType};
use studio_core::{t, CopyKey, Locale};

actions!(
    studio,
    [
        About,
        Hide,
        HideOthers,
        ShowAll,
        Quit,
        NewSong,
        Export,
        Generate,
        Stop,
        PlayPause,
        ToggleLyrics,
        TogglePlan,
        ToggleScore,
        ToggleSidebar,
        ShowSimple,
        ShowAdvanced,
        SoftNewline,
        UseEnglish,
        UseChinese,
        Minimize,
        Zoom,
        Cut,
        Copy,
        Paste,
        SelectAll,
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Newline,
        NextField,
        PreviousField,
        Escape,
    ]
);

/// The window's key context. `editing` is present while a field has the caret.
pub const CONTEXT: &str = "Studio";

pub fn bind_keys(cx: &mut App) {
    let editing = Some("Studio && editing");
    let idle = Some("Studio && !editing");
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-n", NewSong, Some(CONTEXT)),
        KeyBinding::new("cmd-e", Export, Some(CONTEXT)),
        KeyBinding::new("cmd-enter", Generate, Some(CONTEXT)),
        KeyBinding::new("cmd-.", Stop, Some(CONTEXT)),
        KeyBinding::new("cmd-l", ToggleLyrics, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-p", TogglePlan, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-s", ToggleScore, Some(CONTEXT)),
        KeyBinding::new("ctrl-cmd-s", ToggleSidebar, Some(CONTEXT)),
        KeyBinding::new("space", PlayPause, idle),
        KeyBinding::new("cmd-x", Cut, editing),
        KeyBinding::new("cmd-c", Copy, editing),
        KeyBinding::new("cmd-v", Paste, editing),
        KeyBinding::new("cmd-a", SelectAll, editing),
        KeyBinding::new("backspace", Backspace, editing),
        KeyBinding::new("delete", Delete, editing),
        KeyBinding::new("left", Left, editing),
        KeyBinding::new("right", Right, editing),
        KeyBinding::new("shift-left", SelectLeft, editing),
        KeyBinding::new("shift-right", SelectRight, editing),
        KeyBinding::new("cmd-left", Home, editing),
        KeyBinding::new("cmd-right", End, editing),
        KeyBinding::new("home", Home, editing),
        KeyBinding::new("end", End, editing),
        KeyBinding::new("cmd-shift-left", SelectHome, editing),
        KeyBinding::new("cmd-shift-right", SelectEnd, editing),
        KeyBinding::new("enter", Newline, editing),
        KeyBinding::new("shift-enter", SoftNewline, editing),
        KeyBinding::new("cmd-1", ShowSimple, Some(CONTEXT)),
        KeyBinding::new("cmd-2", ShowAdvanced, Some(CONTEXT)),
        KeyBinding::new("tab", NextField, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PreviousField, Some(CONTEXT)),
        KeyBinding::new("escape", Escape, Some(CONTEXT)),
    ]);
}

pub fn register_app_actions(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
}

#[derive(Clone, PartialEq, Eq)]
pub struct MenuState {
    pub locale: Locale,
    pub simple: bool,
    pub sidebar_open: bool,
    pub lyrics_open: bool,
    pub plan_open: bool,
    pub score_open: bool,
    pub writing: bool,
    pub has_audio: bool,
    pub playing: bool,
}

pub fn set_menus(cx: &mut App, state: &MenuState) {
    let l = state.locale;
    let s = |key| t(l, key);
    cx.set_menus([
        Menu::new("Music Studio").items([
            MenuItem::action(s(CopyKey::About), About),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(s(CopyKey::Hide), Hide),
            MenuItem::action(s(CopyKey::HideOthers), HideOthers),
            MenuItem::action(s(CopyKey::ShowAll), ShowAll),
            MenuItem::separator(),
            MenuItem::action(s(CopyKey::Quit), Quit),
        ]),
        Menu::new(s(CopyKey::MenuFile)).items([
            MenuItem::action(s(CopyKey::NewSong), NewSong),
            MenuItem::separator(),
            MenuItem::action(s(CopyKey::ExportMenu), Export).disabled(!state.has_audio),
        ]),
        Menu::new(s(CopyKey::MenuEdit)).items([
            MenuItem::os_action(s(CopyKey::Cut), Cut, OsAction::Cut),
            MenuItem::os_action(s(CopyKey::Copy), Copy, OsAction::Copy),
            MenuItem::os_action(s(CopyKey::Paste), Paste, OsAction::Paste),
            MenuItem::os_action(s(CopyKey::SelectAll), SelectAll, OsAction::SelectAll),
        ]),
        Menu::new(s(CopyKey::MenuSong)).items([
            if state.writing {
                MenuItem::action(s(CopyKey::Stop), Stop)
            } else {
                MenuItem::action(s(CopyKey::Generate), Generate)
            },
            MenuItem::action(
                s(if state.playing {
                    CopyKey::Pause
                } else {
                    CopyKey::Play
                }),
                PlayPause,
            )
            .disabled(!state.has_audio),
            MenuItem::separator(),
            MenuItem::action(s(CopyKey::LyricsLabel), ToggleLyrics).checked(state.lyrics_open),
            MenuItem::action(s(CopyKey::PlanLabel), TogglePlan).checked(state.plan_open),
            MenuItem::action(s(CopyKey::ScoreLabel), ToggleScore).checked(state.score_open),
        ]),
        Menu::new(s(CopyKey::MenuView)).items([
            MenuItem::action(s(CopyKey::ViewSimple), ShowSimple).checked(state.simple),
            MenuItem::action(s(CopyKey::ViewAdvanced), ShowAdvanced).checked(!state.simple),
            MenuItem::separator(),
            MenuItem::action(
                s(if state.sidebar_open {
                    CopyKey::HideSidebar
                } else {
                    CopyKey::ShowSidebar
                }),
                ToggleSidebar,
            ),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new(s(CopyKey::MenuLanguage)).items([
                MenuItem::action("English", UseEnglish).checked(l == Locale::En),
                MenuItem::action("简体中文", UseChinese).checked(l == Locale::ZhHans),
            ])),
        ]),
        Menu::new(s(CopyKey::MenuWindow)).items([
            MenuItem::action(s(CopyKey::Minimize), Minimize),
            MenuItem::action(s(CopyKey::Zoom), Zoom),
        ]),
    ]);
}
