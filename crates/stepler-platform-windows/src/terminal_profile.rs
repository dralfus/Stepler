//! Resolve a Windows Terminal pane by its profile, independently of tab captions.
use super::*;

pub(super) fn pane_profile_route(profile: &str, pane_title: &str) -> TerminalPassthrough {
    if is_ssh_remote_adapter_title(pane_title) {
        return TerminalPassthrough::SshRemote;
    }
    if pane_title
        .to_ascii_lowercase()
        .contains("stepler-terminal-app")
    {
        return TerminalPassthrough::TerminalApp;
    }
    if is_local_psreadline_terminal_title(profile) {
        TerminalPassthrough::PsReadLine
    } else {
        TerminalPassthrough::UnknownTerminal
    }
}

#[cfg(windows)]
pub(super) fn resolve_and_forward(mode: CorrectionMode, foreground: isize) {
    // UIA can make cross-process calls: never run it inside the keyboard hook.
    std::thread::spawn(move || {
        let started = Instant::now();
        let forwarded = forward_to_focused_pane(mode, foreground).unwrap_or_else(|error| {
            append_hotkey_signal_log(&format!(
                "terminal_profile_unavailable hresult={:X}",
                error.code().0
            ));
            false
        });
        append_hotkey_signal_log(&format!(
            "terminal_profile_handoff mode={mode:?} forwarded={forwarded} elapsed_ms={}",
            started.elapsed().as_millis(),
        ));
        if !forwarded {
            if let Some(thread_id) = KEYBOARD_CONTROL_THREAD_ID.get().copied() {
                unsafe {
                    PostThreadMessageW(
                        thread_id,
                        WM_STEPLER_HOTKEY_UNSUPPORTED,
                        correction_mode_message_id(mode),
                        0,
                    );
                }
            }
        }
    });
}

#[cfg(windows)]
fn forward_to_focused_pane(mode: CorrectionMode, foreground: isize) -> windows::core::Result<bool> {
    let started = Instant::now();
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }
    let _apartment = Apartment;
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)? };
    if foreground == 0 || foreground_hwnd().ok() != Some(foreground) {
        return Ok(false);
    }
    let Some(pane) = focused_terminal_pane(&uia, foreground)? else {
        append_hotkey_signal_log("terminal_profile_unavailable reason=focused_pane_missing");
        return Ok(false);
    };
    let mut process_id = 0;
    unsafe {
        GetWindowThreadProcessId(foreground, &mut process_id);
    }
    if unsafe { pane.CurrentProcessId()? } != process_id as i32
        || unsafe { pane.CurrentClassName()? }.to_string() != "TermControl"
        || !unsafe { pane.CurrentHasKeyboardFocus()? }.as_bool()
    {
        return Ok(false);
    }
    let profile = unsafe { pane.CurrentName()? }.to_string();
    let title = unsafe { pane.CurrentHelpText()? }.to_string();
    if pane_profile_route(&profile, &title) != TerminalPassthrough::PsReadLine {
        append_hotkey_signal_log(&format!(
            "terminal_profile_unavailable reason=profile_route route={:?}",
            pane_profile_route(&profile, &title)
        ));
        return Ok(false);
    }
    // Recheck both the window and the precise pane before sending a service key.
    let Some(now) = focused_terminal_pane(&uia, foreground)? else {
        return Ok(false);
    };
    if !handoff_allowed(
        foreground,
        foreground_hwnd().unwrap_or(0),
        unsafe { uia.CompareElements(&pane, &now)? }.as_bool(),
        started.elapsed(),
    ) {
        return Ok(false);
    }
    release_modifier_keys();
    send_key_virtual(match mode {
        CorrectionMode::Pause => VK_F13,
        CorrectionMode::ScrollLock => VK_F14,
    });
    Ok(true)
}

#[cfg(windows)]
fn focused_terminal_pane(
    uia: &windows::Win32::UI::Accessibility::IUIAutomation,
    foreground: isize,
) -> windows::core::Result<Option<windows::Win32::UI::Accessibility::IUIAutomationElement>> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Accessibility::TreeScope_Descendants;
    let root = unsafe { uia.ElementFromHandle(HWND(foreground as *mut _))? };
    let condition = unsafe { uia.CreateTrueCondition()? };
    let nodes = unsafe { root.FindAll(TreeScope_Descendants, &condition)? };
    let mut focused = None;
    for index in 0..unsafe { nodes.Length()? }.min(1000) {
        let node = unsafe { nodes.GetElement(index)? };
        if unsafe { node.CurrentClassName()? }.to_string() == "TermControl"
            && unsafe { node.CurrentHasKeyboardFocus()? }.as_bool()
        {
            if focused.is_some() {
                return Ok(None);
            }
            focused = Some(node);
        }
    }
    Ok(focused)
}

pub(super) fn handoff_allowed(
    expected: isize,
    current: isize,
    same_pane: bool,
    elapsed: Duration,
) -> bool {
    expected != 0 && expected == current && same_pane && elapsed <= Duration::from_millis(250)
}
