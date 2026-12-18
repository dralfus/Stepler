use super::*;
use stepler_platform::HotkeyListener;

#[cfg(windows)]
#[test]
fn capture_diagnostics_preserve_each_failure_before_fallback() {
    let target = capture_diagnostics_target();
    let mut attempted = Vec::new();
    let mut logs = Vec::new();
    let result = capture_text_context_for_target(
        &target,
        CorrectionMode::Pause,
        |method| {
            attempted.push(method);
            Err(PlatformError::ReplacementUnavailableReason(
                if method == MethodId::WebKeyboardSelection {
                    "confluence_line_copy_unavailable"
                } else {
                    "no_keyboard_focus"
                }
                .into(),
            ))
        },
        |message| logs.push(message.to_owned()),
    );
    assert_eq!(
        attempted,
        vec![
            MethodId::WebKeyboardSelection,
            MethodId::UiAutomationEditableText
        ]
    );
    assert_eq!(
        result,
        Err(PlatformError::ReplacementUnavailableReason(
            "no_keyboard_focus".into()
        ))
    );
    assert_eq!(logs.len(), 2);
    assert!(logs[0].contains("attempt=1 mode=Pause method=web_keyboard_selection"));
    assert!(logs[0].contains("confluence_line_copy_unavailable"));
    assert!(logs[1].contains("attempt=2 mode=Pause method=uia_editable_text"));
    assert!(logs[1].contains("no_keyboard_focus"));
    let id = |line: &str| {
        line.split_whitespace()
            .find(|word| word.starts_with("capture_id="))
            .unwrap()
            .to_owned()
    };
    assert_eq!(id(&logs[0]), id(&logs[1]));
    assert!(logs.iter().all(|line| line.contains("elapsed_ms=")));
}

#[cfg(windows)]
fn capture_diagnostics_target() -> ForegroundTarget {
    ForegroundTarget {
        app_class: "MozillaWindowClass".into(),
        focused_class: "MozillaWindowClass".into(),
        title: "Confluence".into(),
        process_name: Some("firefox.exe".into()),
        window_id: "hwnd:1".into(),
        control_id: "hwnd:1".into(),
    }
}

#[cfg(windows)]
#[test]
fn capture_diagnostics_keep_failure_when_fallback_succeeds() {
    let target = capture_diagnostics_target();
    let mut logs = Vec::new();
    let result = capture_text_context_for_target(
        &target,
        CorrectionMode::ScrollLock,
        |method| {
            if method == MethodId::WebKeyboardSelection {
                return Err(PlatformError::ReplacementUnavailableReason(
                    "confluence_line_copy_unavailable".into(),
                ));
            }
            Ok(TextContext {
                app_id: "MozillaWindowClass".into(),
                window_id: "hwnd:1".into(),
                control_id: "uia:hwnd:1".into(),
                text_snapshot: "PRIVATE EDITOR TEXT".into(),
                caret_range: TextRange::caret(0),
                selection_range: None,
                capabilities: Capabilities::default(),
                telemetry: Default::default(),
            })
        },
        |message| logs.push(message.to_owned()),
    )
    .unwrap();
    assert_eq!(result.text_snapshot, "PRIVATE EDITOR TEXT");
    assert_eq!(logs.len(), 2);
    assert!(logs[0].contains(
        "mode=ScrollLock method=web_keyboard_selection outcome=failed reason=confluence_line_copy_unavailable"
    ));
    assert!(logs[1].contains("method=uia_editable_text outcome=captured reason=none"));
    assert!(logs.iter().all(|line| !line.contains("PRIVATE")));
}

#[cfg(windows)]
#[test]
fn capture_diagnostics_record_terminal_error_without_retry_or_sensitive_details() {
    let target = capture_diagnostics_target();
    let mut logs = Vec::new();
    let mut attempts = 0;
    let result = capture_text_context_for_target(
        &target,
        CorrectionMode::Pause,
        |_| {
            attempts += 1;
            Err(PlatformError::PreflightFailed)
        },
        |message| logs.push(message.to_owned()),
    );
    assert_eq!(result, Err(PlatformError::PreflightFailed));
    assert_eq!(attempts, 1);
    assert_eq!(logs.len(), 1);
    assert!(logs[0].contains("outcome=failed reason=preflight_failed"));
    for reason in [
        "PRIVATE EDITOR TEXT\nreason=fake",
        "https://private.invalid",
        "",
        &"x".repeat(97),
    ] {
        assert_eq!(
            capture_failure_reason(&PlatformError::ReplacementUnavailableReason(reason.into())),
            "replacement_unavailable_reason_redacted"
        );
    }
}

#[test]
fn skeleton_hotkey_listener_tracks_running_state() {
    let mut listener = WindowsHotkeyListener::default();

    assert!(!listener.is_running());

    listener.start().unwrap();
    assert!(listener.is_running());

    listener.stop().unwrap();
    assert!(!listener.is_running());
}

#[test]
fn context_id_parser_rejects_invalid_ids() {
    assert_eq!(parse_hwnd_id("nope"), None);
    assert_eq!(parse_hwnd_id("hwnd:"), None);
    assert_eq!(parse_hwnd_id("hwnd:XYZ"), None);
    assert_eq!(parse_hwnd_id("hwnd:1A"), Some(0x1A));
}

#[cfg(windows)]
#[test]
fn test_foreground_override_parses_decimal_and_hex_hwnds() {
    unsafe {
        std::env::set_var("STEPLER_TEST_FOREGROUND_HWND", "123");
    }
    assert_eq!(test_foreground_hwnd_override(), Some(123));
    unsafe {
        std::env::set_var("STEPLER_TEST_FOREGROUND_HWND", "0x7B");
    }
    assert_eq!(test_foreground_hwnd_override(), Some(123));
    unsafe {
        std::env::remove_var("STEPLER_TEST_FOREGROUND_HWND");
    }
}

#[test]
fn supported_edit_class_is_allowlisted() {
    assert!(is_supported_edit_class("Edit"));
    assert!(is_supported_edit_class("RICHEDIT50W"));
    assert!(is_supported_edit_class("RichEditD2DPT"));
    assert!(!is_supported_edit_class("ConsoleWindowClass"));
    assert!(!is_supported_edit_class("Notepad"));
}

#[test]
fn supported_terminal_class_is_allowlisted() {
    assert!(is_supported_terminal_class(
        "CASCADIA_HOSTING_WINDOW_CLASS",
        "Windows.UI.Input.InputSite.WindowClass"
    ));
    assert!(is_supported_terminal_class(
        "ConsoleWindowClass",
        "ConsoleWindowClass"
    ));
    assert!(!is_supported_terminal_class("Notepad", "Edit"));
    assert!(!is_supported_terminal_class(
        "ApplicationFrameWindow",
        "Windows.UI.Input.InputSite.WindowClass"
    ));
}

#[test]
fn classic_console_class_requires_foreground_and_focus_console() {
    assert!(is_classic_console_class(
        "ConsoleWindowClass",
        "ConsoleWindowClass"
    ));
    assert!(!is_classic_console_class(
        "CASCADIA_HOSTING_WINDOW_CLASS",
        "Windows.UI.Input.InputSite.WindowClass"
    ));
}

#[test]
fn classic_console_is_not_psreadline_passthrough_terminal() {
    assert!(is_psreadline_passthrough_terminal_class(
        "CASCADIA_HOSTING_WINDOW_CLASS",
        "Windows.UI.Input.InputSite.WindowClass"
    ));
    assert!(!is_psreadline_passthrough_terminal_class(
        "ApplicationFrameWindow",
        "Windows.UI.Input.InputSite.WindowClass"
    ));
    assert!(!is_psreadline_passthrough_terminal_class(
        "ConsoleWindowClass",
        "ConsoleWindowClass"
    ));
}

#[test]
fn classic_console_does_not_need_conservative_suppression() {
    assert!(!terminal_class_needs_conservative_suppression(
        "ConsoleWindowClass",
        "ConsoleWindowClass"
    ));
}

#[test]
fn windows_terminal_needs_conservative_suppression() {
    assert!(terminal_class_needs_conservative_suppression(
        "CASCADIA_HOSTING_WINDOW_CLASS",
        "Windows.UI.Input.InputSite.WindowClass"
    ));
}

#[test]
fn cmd_terminal_title_is_detected() {
    assert!(is_cmd_terminal_title("C:\\WINDOWS\\system32\\cmd.exe"));
    assert!(!is_cmd_terminal_title("PowerShell 7 (x64)"));
}

#[test]
fn ssh_terminal_title_is_detected_without_matching_powershell() {
    assert!(is_ssh_terminal_title("vpnuser"));
    assert!(is_ssh_terminal_title("root@host"));
    assert!(is_ssh_terminal_title("ssh user@host"));
    assert!(is_ssh_remote_adapter_title(
        "stepler-remote-ready vpnuser@host:~"
    ));
    assert!(!is_ssh_terminal_title("Windows PowerShell"));
    assert!(!is_ssh_terminal_title("PowerShell"));
    assert!(!is_ssh_terminal_title("PowerShell 7 (x64)"));
    assert!(!is_ssh_terminal_title("C:\\WINDOWS\\system32\\cmd.exe"));
}

#[test]
fn terminal_passthrough_keeps_only_local_powershell_forwardable() {
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            "Windows PowerShell"
        ),
        TerminalPassthrough::PsReadLine
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            "PowerShell"
        ),
        TerminalPassthrough::PsReadLine
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            "stepler-remote-ready vpnuser@host:~"
        ),
        TerminalPassthrough::SshRemote
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            "vpnuser"
        ),
        TerminalPassthrough::Ssh
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            "PowerShell ssh user@host"
        ),
        TerminalPassthrough::Ssh
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            "Qwen CLI"
        ),
        TerminalPassthrough::TerminalApp
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            "stepler-terminal-app qwen"
        ),
        TerminalPassthrough::TerminalApp
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "Windows.UI.Input.InputSite.WindowClass",
            ""
        ),
        TerminalPassthrough::UnknownTerminal
    );
    assert_eq!(
        terminal_passthrough_for_window(
            "Qt51518QWindowIcon",
            "Qt51518QWindowIcon",
            "\u{200e}Contact Name @ \u{200e}username"
        ),
        TerminalPassthrough::None
    );
}

#[test]
fn codex_embedded_terminal_host_titles_are_allowlisted() {
    assert!(is_codex_embedded_terminal_host_title("Codex"));
    assert!(is_codex_embedded_terminal_host_title("ChatGPT"));
    assert!(!is_codex_embedded_terminal_host_title(
        "ChatGPT - Google Chrome"
    ));
    assert!(!is_codex_embedded_terminal_host_title("Windows PowerShell"));
}

#[cfg(windows)]
#[test]
fn embedded_terminal_handoff_expires_before_a_late_message_can_be_forwarded() {
    let foreground = 0x1234;
    assert!(embedded_terminal_handoff_is_fresh(
        foreground,
        foreground,
        Instant::now() - Duration::from_millis(100)
    ));
    assert!(!embedded_terminal_handoff_is_fresh(
        foreground,
        foreground,
        Instant::now() - Duration::from_millis(800)
    ));
    assert!(!embedded_terminal_handoff_is_fresh(
        foreground,
        0x5678,
        Instant::now()
    ));
}

#[test]
fn context_capabilities_carry_method_binding() {
    let capabilities = Capabilities {
        can_replace_directly: true,
        can_read_selection: true,
        can_read_caret: true,
        method_binding: Some(MethodBinding::new(
            MethodId::Win32EditMessages,
            vec![MethodId::Win32EditMessages],
        )),
    };

    let binding = capabilities.method_binding.unwrap();
    assert_eq!(binding.context_method, MethodId::Win32EditMessages);
    assert_eq!(binding.replace_methods, vec![MethodId::Win32EditMessages]);
}

#[test]
fn context_replacement_method_uses_first_bound_replace_method() {
    let context = TextContext {
        app_id: String::from("ConsoleWindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("terminal-console:hwnd:1"),
        text_snapshot: String::from("пше"),
        caret_range: TextRange::caret("пше".len()),
        selection_range: None,
        capabilities: Capabilities {
            can_replace_directly: false,
            can_read_selection: false,
            can_read_caret: false,
            method_binding: Some(MethodBinding::new(
                MethodId::ConsoleBuffer,
                vec![MethodId::ConsoleBuffer],
            )),
        },
        telemetry: Default::default(),
    };

    assert_eq!(
        context_replacement_method(&context),
        Some(MethodId::ConsoleBuffer)
    );
}

#[cfg(windows)]
#[test]
fn apply_replacement_requires_method_binding() {
    let context = TextContext {
        app_id: String::from("Notepad"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
        text_snapshot: String::from("k.,jdm"),
        caret_range: TextRange::caret("k.,jdm".len()),
        selection_range: None,
        capabilities: Capabilities {
            can_replace_directly: true,
            can_read_selection: true,
            can_read_caret: true,
            method_binding: None,
        },
        telemetry: Default::default(),
    };
    let plan = ReplacementPlan {
        range: TextRange::new(0, "k.,jdm".len()),
        replacement_text: String::from("любовь"),
        reason: String::from("test"),
        confidence: 1.0,
        expected_before_text: String::from("k.,jdm"),
    };

    let error = apply_replacement(&context, &plan).unwrap_err();

    assert_eq!(
        error,
        PlatformError::ReplacementUnavailableReason(String::from("missing_method_binding"))
    );
}

#[cfg(windows)]
#[test]
fn apply_replacement_does_not_guess_terminal_adapter_without_binding() {
    let context = TextContext {
        app_id: String::from("ConsoleWindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("terminal-console:hwnd:1"),
        text_snapshot: String::from("пше"),
        caret_range: TextRange::caret("пше".len()),
        selection_range: None,
        capabilities: Capabilities {
            can_replace_directly: false,
            can_read_selection: false,
            can_read_caret: false,
            method_binding: None,
        },
        telemetry: Default::default(),
    };
    let plan = ReplacementPlan {
        range: TextRange::new(0, "пше".len()),
        replacement_text: String::from("git"),
        reason: String::from("test"),
        confidence: 1.0,
        expected_before_text: String::from("пше"),
    };

    let error = apply_replacement(&context, &plan).unwrap_err();

    assert_eq!(
        error,
        PlatformError::ReplacementUnavailableReason(String::from("missing_method_binding"))
    );
}

#[test]
fn production_like_test_contexts_have_method_binding() {
    let contexts = [
        TextContext {
            app_id: String::from("Notepad"),
            window_id: String::from("hwnd:1"),
            control_id: String::from("hwnd:2"),
            text_snapshot: String::from("k.,jdm"),
            caret_range: TextRange::caret("k.,jdm".len()),
            selection_range: None,
            capabilities: Capabilities {
                can_replace_directly: true,
                can_read_selection: true,
                can_read_caret: true,
                method_binding: Some(MethodBinding::new(
                    MethodId::Win32EditMessages,
                    vec![MethodId::Win32EditMessages],
                )),
            },
            telemetry: Default::default(),
        },
        TextContext {
            app_id: String::from("ConsoleWindowClass"),
            window_id: String::from("hwnd:1"),
            control_id: String::from("terminal-console:hwnd:1"),
            text_snapshot: String::from("пше"),
            caret_range: TextRange::caret("пше".len()),
            selection_range: None,
            capabilities: Capabilities {
                can_replace_directly: false,
                can_read_selection: false,
                can_read_caret: false,
                method_binding: Some(MethodBinding::new(
                    MethodId::ConsoleBuffer,
                    vec![MethodId::ConsoleBuffer],
                )),
            },
            telemetry: Default::default(),
        },
        TextContext {
            app_id: String::from("Chrome_WidgetWin_1/Chrome_RenderWidgetHostHWND"),
            window_id: String::from("hwnd:1"),
            control_id: String::from("web-keyboard-selection:hwnd:2"),
            text_snapshot: String::from("ghbdtn"),
            caret_range: TextRange::caret("ghbdtn".len()),
            selection_range: None,
            capabilities: Capabilities {
                can_replace_directly: false,
                can_read_selection: true,
                can_read_caret: true,
                method_binding: Some(MethodBinding::new(
                    MethodId::WebKeyboardSelection,
                    vec![MethodId::WebKeyboardSelection],
                )),
            },
            telemetry: Default::default(),
        },
    ];

    for context in contexts {
        assert!(
            context.capabilities.method_binding.is_some(),
            "{} should carry method binding",
            context.control_id
        );
    }
}

#[cfg(windows)]
#[test]
fn win32_edit_method_probes_supported_edit_controls() {
    let target = ForegroundTarget {
        app_class: String::from("Notepad"),
        focused_class: String::from("Edit"),
        title: String::new(),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = Win32EditMessagesMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::Win32EditMessages);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
}

#[cfg(windows)]
#[test]
fn win32_edit_method_probes_outlook_richedit_controls() {
    let target = ForegroundTarget {
        app_class: String::from("rctrl_renwnd32"),
        focused_class: String::from("RICHEDIT60W"),
        title: String::from("Inbox - Outlook"),
        process_name: Some(String::from("OUTLOOK")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert_eq!(
        Win32EditMessagesMethod
            .probe(&target)
            .map(|probe| probe.method_id),
        Some(MethodId::Win32EditMessages)
    );
}

#[cfg(windows)]
#[test]
fn win32_edit_method_still_probes_outlook_plain_edit_controls() {
    let target = ForegroundTarget {
        app_class: String::from("rctrl_renwnd32"),
        focused_class: String::from("Edit"),
        title: String::from("Inbox - Outlook"),
        process_name: Some(String::from("OUTLOOK")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert_eq!(
        Win32EditMessagesMethod
            .probe(&target)
            .map(|probe| probe.method_id),
        Some(MethodId::Win32EditMessages)
    );
}

#[test]
fn win32_edit_adjusts_caret_after_replacement_before_caret() {
    let text = "house вальс gjkt long привет мир";
    let expected = "gjkt";
    let start = text.find(expected).unwrap();
    let end = start + expected.len();
    let context = TextContext::new(text).with_caret(TextRange::caret(text.len()));
    let plan = ReplacementPlan {
        range: TextRange::new(start, end),
        replacement_text: String::from("поле"),
        reason: String::from("test"),
        confidence: 1.0,
        expected_before_text: String::from(expected),
    };

    let adjusted = win32_adjusted_caret_after_replacement(&context, &plan);

    assert_eq!(adjusted, "house вальс поле long привет мир".len());
}

#[cfg(windows)]
#[test]
fn console_buffer_method_probes_classic_console() {
    let target = ForegroundTarget {
        app_class: String::from("ConsoleWindowClass"),
        focused_class: String::from("ConsoleWindowClass"),
        title: String::new(),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:1"),
    };

    let probe = ConsoleBufferMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::ConsoleBuffer);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
}

#[cfg(windows)]
#[test]
fn terminal_clipboard_method_probes_windows_terminal_as_risky() {
    let target = ForegroundTarget {
        app_class: String::from("CASCADIA_HOSTING_WINDOW_CLASS"),
        focused_class: String::from("Windows.UI.Input.InputSite.WindowClass"),
        title: String::new(),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = TerminalClipboardShortcutMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::TerminalClipboardShortcut);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Risky);
    assert!(probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn ssh_terminal_method_probes_ssh_title_as_unsupported() {
    let target = ForegroundTarget {
        app_class: String::from("CASCADIA_HOSTING_WINDOW_CLASS"),
        focused_class: String::from("Windows.UI.Input.InputSite.WindowClass"),
        title: String::from("vpnuser"),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = SshTerminalMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::SshTerminal);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Unsupported);
    assert!(!probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn clipboard_selection_method_probes_unknown_controls_as_risky() {
    let target = ForegroundTarget {
        app_class: String::from("CustomAppWindow"),
        focused_class: String::from("CustomTextSurface"),
        title: String::new(),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = ClipboardSelectionMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::ClipboardSelection);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Risky);
    assert!(probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn send_input_method_probes_unknown_controls_as_risky_without_clipboard() {
    let target = ForegroundTarget {
        app_class: String::from("CustomAppWindow"),
        focused_class: String::from("CustomTextSurface"),
        title: String::new(),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = SendInputMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::SendInput);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Risky);
    assert!(!probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn uia_text_method_probes_unknown_non_special_controls() {
    let target = ForegroundTarget {
        app_class: String::from("ApplicationFrameWindow"),
        focused_class: String::from("Windows.UI.Core.CoreWindow"),
        title: String::from("Settings"),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = UiAutomationTextMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::UiAutomationText);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
}

#[cfg(windows)]
#[test]
fn uia_editable_text_method_probes_browser_like_controls_as_strict_fallback() {
    let target = ForegroundTarget {
        app_class: String::from("Chrome_WidgetWin_1"),
        focused_class: String::from("Chrome_RenderWidgetHostHWND"),
        title: String::from("Confluence"),
        process_name: Some(String::from("chrome")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = UiAutomationEditableTextMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::UiAutomationEditableText);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
}

#[cfg(windows)]
#[test]
fn uia_document_text_method_probes_browser_like_controls() {
    let target = ForegroundTarget {
        app_class: String::from("MozillaWindowClass"),
        focused_class: String::from("MozillaWindowClass"),
        title: String::from("Confluence"),
        process_name: Some(String::from("firefox")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = UiAutomationDocumentTextMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::UiAutomationDocumentText);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
    assert!(!probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn web_keyboard_selection_method_probes_browser_like_controls() {
    let target = ForegroundTarget {
        app_class: String::from("MozillaWindowClass"),
        focused_class: String::from("MozillaWindowClass"),
        title: String::from("Confluence"),
        process_name: Some(String::from("firefox")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = WebKeyboardSelectionMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::WebKeyboardSelection);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
    assert!(probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn sticky_notes_runtime_stack_keeps_web_keyboard_as_late_fallback() {
    let target = ForegroundTarget {
        app_class: String::from("ApplicationFrameWindow"),
        focused_class: String::from("Windows.UI.Input.InputSite.WindowClass"),
        title: String::from("Sticky Notes"),
        process_name: Some(String::from("Microsoft.Notes")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let method_ids = windows_runtime_probe_methods(&target);

    assert!(method_ids.contains(&MethodId::UiAutomationDocumentText));
    assert!(method_ids.contains(&MethodId::WebKeyboardSelection));
    assert!(method_ids.contains(&MethodId::UiAutomationEditableText));
    assert_eq!(method_ids[0], MethodId::UiAutomationDocumentText);
    assert_eq!(method_ids[1], MethodId::WebKeyboardSelection);
}

#[cfg(windows)]
#[test]
fn sticky_notes_probe_stack_is_not_terminal() {
    let target = ForegroundTarget {
        app_class: String::from("ApplicationFrameWindow"),
        focused_class: String::from("Windows.UI.Input.InputSite.WindowClass"),
        title: String::from("Sticky Notes"),
        process_name: Some(String::from("Microsoft.Notes")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();

    assert!(method_ids.contains(&MethodId::UiAutomationDocumentText));
    assert!(method_ids.contains(&MethodId::WebKeyboardSelection));
    assert!(!method_ids.contains(&MethodId::TerminalClipboardShortcut));
    assert!(!method_ids.contains(&MethodId::XtermKeyboardSelection));
}

#[cfg(windows)]
#[test]
fn fast_web_keyboard_target_uses_probe_plan_runtime_stack() {
    let target = ForegroundTarget {
        app_class: String::from("Chrome_WidgetWin_1"),
        focused_class: String::from("Chrome_WidgetWin_1"),
        title: String::from("Codex"),
        process_name: Some(String::from("Codex")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probes = windows_method_probes(&target);
    let method_ids = probes
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();
    let plan_method_ids = windows_probe_plan_methods(&target);
    let runtime_method_ids = windows_runtime_probe_methods(&target);

    assert_eq!(
        plan_method_ids,
        vec![
            MethodId::WebKeyboardSelection,
            MethodId::UiAutomationEditableText
        ]
    );
    assert_eq!(runtime_method_ids, plan_method_ids);
    assert_eq!(method_ids, runtime_method_ids);
    assert_eq!(method_ids.first(), Some(&MethodId::WebKeyboardSelection));
    assert!(method_ids.contains(&MethodId::UiAutomationEditableText));
    assert!(!method_ids.contains(&MethodId::UiAutomationDocumentText));
    assert!(!method_ids.contains(&MethodId::UiAutomationText));
}

#[cfg(windows)]
#[test]
fn rocket_chat_search_runtime_stack_prefers_uia_editable_before_keyboard() {
    let target = ForegroundTarget {
        app_class: String::from("Chrome_WidgetWin_1"),
        focused_class: String::from("Chrome_WidgetWin_1"),
        title: String::from("No unread messages"),
        process_name: Some(String::from("Rocket.Chat")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();

    assert_eq!(
        method_ids,
        vec![
            MethodId::UiAutomationEditableText,
            MethodId::WebKeyboardSelection
        ]
    );
}

#[cfg(windows)]
#[test]
fn word_search_rich_edit_uses_win32_messages_not_word_com() {
    let target = ForegroundTarget {
        app_class: String::from("OpusApp"),
        focused_class: String::from("RICHEDIT60W"),
        title: String::from("Document1 - Word"),
        process_name: Some(String::from("WINWORD")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert_eq!(
        windows_runtime_probe_methods(&target),
        vec![MethodId::Win32EditMessages]
    );
}

#[cfg(windows)]
#[test]
fn outlook_runtime_stacks_do_not_include_generic_fallbacks() {
    let cases = [
        (
            ForegroundTarget {
                app_class: String::from("rctrl_renwnd32"),
                focused_class: String::from("_WwG"),
                title: String::from("Untitled - Message"),
                process_name: Some(String::from("OUTLOOK")),
                window_id: String::from("hwnd:1"),
                control_id: String::from("hwnd:2"),
            },
            vec![MethodId::WordCom],
        ),
        (
            ForegroundTarget {
                app_class: String::from("rctrl_renwnd32"),
                focused_class: String::from("Edit"),
                title: String::from("Outlook"),
                process_name: Some(String::from("OUTLOOK")),
                window_id: String::from("hwnd:1"),
                control_id: String::from("hwnd:2"),
            },
            vec![MethodId::Win32EditMessages],
        ),
        (
            ForegroundTarget {
                app_class: String::from("rctrl_renwnd32"),
                focused_class: String::from("SUPERGRID"),
                title: String::from("Inbox - Zimbra - Alexey Andreev - Outlook"),
                process_name: Some(String::from("OUTLOOK")),
                window_id: String::from("hwnd:1"),
                control_id: String::from("hwnd:2"),
            },
            vec![MethodId::Win32EditMessages, MethodId::WordCom],
        ),
    ];

    for (target, expected) in cases {
        let method_ids = windows_runtime_probe_methods(&target);

        assert_eq!(method_ids, expected);
        assert!(!method_ids.contains(&MethodId::UiAutomationEditableText));
        assert!(!method_ids.contains(&MethodId::UiAutomationDocumentText));
        assert!(!method_ids.contains(&MethodId::UiAutomationText));
        assert!(!method_ids.contains(&MethodId::TerminalClipboardShortcut));
        assert!(!method_ids.contains(&MethodId::ClipboardSelection));
        assert!(!method_ids.contains(&MethodId::SendInput));
    }
}

#[cfg(windows)]
#[test]
fn qwen_terminal_probe_stack_is_xterm_only() {
    let target = ForegroundTarget {
        app_class: String::from("CASCADIA_HOSTING_WINDOW_CLASS"),
        focused_class: String::from("Windows.UI.Input.InputSite.WindowClass"),
        title: String::from("stepler-terminal-app qwen"),
        process_name: Some(String::from("WindowsTerminal")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();

    assert_eq!(method_ids, vec![MethodId::XtermKeyboardSelection]);
    assert!(!method_ids.contains(&MethodId::TerminalClipboardShortcut));
}

#[cfg(windows)]
#[test]
fn web_keyboard_fast_context_is_line_compatible() {
    assert!(web_keyboard_fast_context(
        "web-keyboard-fast-selection:hwnd:1"
    ));
    assert!(web_keyboard_fast_context(
        "web-keyboard-fast-line-selection:hwnd:1"
    ));
    assert!(!web_keyboard_fast_context(
        "web-keyboard-fast-chatgpt-line-selection:hwnd:1"
    ));
    assert!(!web_keyboard_fast_context(
        "web-keyboard-fast-chatgpt-word-line-selection:hwnd:1"
    ));
    assert!(is_web_keyboard_line_context(
        "web-keyboard-fast-chatgpt-word-line-selection:hwnd:1"
    ));
    assert!(is_web_keyboard_line_context(
        "web-keyboard-fast-line-selection:hwnd:1"
    ));
    assert!(is_web_keyboard_line_context(
        "web-keyboard-fast-chatgpt-line-selection:hwnd:1"
    ));
    assert!(!web_keyboard_fast_context(
        "web-keyboard-line-selection:hwnd:1"
    ));
    assert!(web_keyboard_rocket_fast_context(
        "web-keyboard-rocket-fast-selection:hwnd:1"
    ));
    assert!(web_keyboard_fast_context(
        "web-keyboard-rocket-fast-line-selection:hwnd:1"
    ));
    assert!(is_web_keyboard_line_context(
        "web-keyboard-rocket-fast-line-selection:hwnd:1"
    ));
    assert!(web_keyboard_rocket_active_line_context(
        "web-keyboard-rocket-active-line-selection:hwnd:1"
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_word_context_ignores_only_hidden_list_prefixes() {
    assert!(web_keyboard_context_ignores_hidden_list_prefix(
        "web-keyboard-word-selection:hwnd:1",
        "1. четыре",
        "четыре"
    ));
    assert!(!web_keyboard_context_ignores_hidden_list_prefix(
        "web-keyboard-selection-selected:hwnd:1",
        "1. четыре",
        "четыре"
    ));
    assert!(!web_keyboard_context_ignores_hidden_list_prefix(
        "web-keyboard-word-selection:hwnd:1",
        "prefix четыре",
        "четыре"
    ));
}

#[cfg(windows)]
#[test]
fn chatgpt_scrolllock_line_context_ignores_hidden_list_prefix() {
    assert!(web_keyboard_context_ignores_hidden_list_prefix(
        "web-keyboard-chatgpt-line-selection:hwnd:1",
        "1. осень кило",
        "осень кило"
    ));
}

#[cfg(windows)]
#[test]
fn chatgpt_pause_line_context_ignores_hidden_list_prefix() {
    assert!(web_keyboard_context_ignores_hidden_list_prefix(
        "web-keyboard-chatgpt-word-line-selection:hwnd:1",
        "3. yb;t",
        "yb;t"
    ));
}

#[cfg(windows)]
#[test]
fn chatgpt_pause_word_line_context_avoids_fast_apply_for_list_markers() {
    for control_id in [
        "web-keyboard-fast-chatgpt-word-line-selection:hwnd:1",
        "web-keyboard-fast-chatgpt-line-selection:hwnd:1",
    ] {
        assert!(is_web_keyboard_line_context(control_id));
        assert!(!web_keyboard_fast_context(control_id));
        assert!(web_keyboard_context_ignores_hidden_list_prefix(
            control_id,
            "2. пшедфи",
            "пшедфи"
        ));
    }
}

#[cfg(windows)]
#[test]
fn chatgpt_multiline_replacement_preserves_each_line_boundary() {
    assert_eq!(
        chatgpt_multiline_replacement_lines(
            "web-keyboard-chatgpt-selection-selected:hwnd:1",
            "gjkt\r\nrehn\nabrec"
        ),
        Some(vec!["gjkt", "rehn", "abrec"])
    );
    assert_eq!(
        chatgpt_multiline_replacement_lines("web-keyboard-selection-selected:hwnd:1", "gjkt\nrehn"),
        None
    );
}

#[cfg(windows)]
#[test]
fn chatgpt_selected_text_removes_only_hidden_list_markers() {
    assert_eq!(
        normalize_chatgpt_selected_text("      3. четыре пиять"),
        "четыре пиять"
    );
    assert_eq!(
        normalize_chatgpt_selected_text("1. один\n  2) два\n    • три"),
        "один\nдва\nтри"
    );
    assert_eq!(
        normalize_chatgpt_selected_text("prefix 3. literal"),
        "prefix 3. literal"
    );
    assert_eq!(
        normalize_chatgpt_selected_text_if_needed(
            "web-keyboard-selection-selected:hwnd:1",
            "  3. literal"
        ),
        "  3. literal"
    );
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_context_uses_dedicated_apply_path() {
    let control_id = "web-keyboard-captured-left-selection:hwnd:1";

    assert!(web_keyboard_captured_left_context(control_id));
    assert!(!web_keyboard_fast_context(control_id));
    assert!(!is_web_keyboard_line_context(control_id));
    assert!(!web_keyboard_rocket_fast_context(control_id));
    assert!(!web_keyboard_rocket_active_line_context(control_id));
}

#[cfg(windows)]
#[test]
fn web_keyboard_selection_guard_is_scoped_to_chatgpt_chrome_surface() {
    assert_eq!(
        web_keyboard_selection_guard_result(
            "ChatGPT",
            "Chrome_WidgetWin_1",
            "Chrome_RenderWidgetHostHWND",
            Some(false),
        ),
        WebKeyboardSelectionGuardResult::Accept
    );
    assert_eq!(
        web_keyboard_selection_guard_result(
            "ChatGPT",
            "Chrome_WidgetWin_1",
            "Chrome_WidgetWin_1",
            Some(true),
        ),
        WebKeyboardSelectionGuardResult::Accept
    );
    assert_eq!(
        web_keyboard_selection_guard_result(
            "ChatGPT",
            "Chrome_WidgetWin_1",
            "Chrome_WidgetWin_1",
            None,
        ),
        WebKeyboardSelectionGuardResult::Accept
    );
    assert_eq!(
        web_keyboard_selection_guard_result(
            "ChatGPT",
            "MozillaWindowClass",
            "MozillaWindowClass",
            Some(false),
        ),
        WebKeyboardSelectionGuardResult::Accept
    );
    assert_eq!(
        web_keyboard_selection_guard_result(
            "Codex",
            "Chrome_WidgetWin_1",
            "Chrome_WidgetWin_1",
            Some(false),
        ),
        WebKeyboardSelectionGuardResult::Accept
    );
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_title_policy_blocks_unverified_wiki_and_jira_apply() {
    assert!(!web_keyboard_allows_captured_left_for_title(
        "Security features - Chips - GS-Labs Wiki — Mozilla Firefox"
    ));
    assert!(!web_keyboard_allows_fast_line_apply_for_title(
        "Security features - Chips - GS-Labs Wiki — Mozilla Firefox"
    ));
    assert!(!web_keyboard_allows_relaxed_line_preflight_for_title(
        "Security features - Chips - GS-Labs Wiki — Mozilla Firefox"
    ));
    assert!(!web_keyboard_allows_captured_left_for_title(
        "Edit page - Confluence - Mozilla Firefox"
    ));
    assert!(!web_keyboard_allows_fast_line_apply_for_title(
        "Edit page - Confluence - Mozilla Firefox"
    ));
    assert!(!web_keyboard_allows_relaxed_line_preflight_for_title(
        "Edit page - Confluence - Mozilla Firefox"
    ));
    assert!(web_keyboard_allows_captured_left_for_title("Codex"));
    assert!(web_keyboard_allows_fast_line_apply_for_title("Codex"));
    assert!(web_keyboard_allows_relaxed_line_preflight_for_title(
        "Codex"
    ));
    assert!(web_keyboard_allows_captured_left_for_title(
        "ABC-123 - Jira - Google Chrome"
    ));
    assert!(web_keyboard_allows_fast_line_apply_for_title(
        "ABC-123 - Jira - Google Chrome"
    ));
    assert!(!web_keyboard_allows_relaxed_line_preflight_for_title(
        "ABC-123 - Jira - Google Chrome"
    ));
}

#[cfg(windows)]
#[test]
fn embedded_terminal_forwarding_uses_psreadline_chords() {
    assert_eq!(
        embedded_terminal_psreadline_forward_key(CorrectionMode::Pause),
        VK_F11
    );
    assert_eq!(
        embedded_terminal_psreadline_forward_key(CorrectionMode::ScrollLock),
        VK_F12
    );
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_is_disabled_for_chatgpt() {
    assert!(!web_keyboard_allows_captured_left_for_title("ChatGPT"));
    assert!(web_keyboard_allows_captured_left_for_title(
        "New chat - Google Chrome"
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_text_policy_blocks_multiline_browser_selection() {
    assert!(web_keyboard_allows_captured_left_text_for_surface(
        "Chrome_WidgetWin_1",
        "Chrome_WidgetWin_1",
        "3 ,thb dct"
    ));
    assert!(!web_keyboard_allows_captured_left_text_for_surface(
        "Chrome_WidgetWin_1",
        "Chrome_WidgetWin_1",
        "v2\n3 ,thb dct"
    ));
    assert!(web_keyboard_allows_captured_left_text_for_surface(
        "ApplicationFrameWindow",
        "Windows.UI.Input.InputSite.WindowClass",
        "Когда pfdbcytn cyjdf\r\nbcgjkmpeq outlookhaging.md"
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_apply_rejects_multiline_browser_selection() {
    let context = TextContext {
        app_id: String::from("Chrome_WidgetWin_1/Chrome_WidgetWin_1"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: String::from("3 ,thb dct"),
        caret_range: TextRange::caret("3 ,thb dct".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };

    assert!(!web_keyboard_allows_captured_left_apply_selection(
        &context,
        "v2\n3 ,thb dct"
    ));

    let sticky_context = TextContext {
        app_id: String::from("ApplicationFrameWindow/Windows.UI.Input.InputSite.WindowClass"),
        ..context
    };
    assert!(web_keyboard_allows_captured_left_apply_selection(
        &sticky_context,
        "Когда pfdbcytn cyjdf\r\nbcgjkmpeq outlookhaging.md"
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_apply_allows_wrapped_list_tail_selection() {
    let context = TextContext {
        app_id: String::from("Chrome_WidgetWin_1/Chrome_WidgetWin_1"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: String::from("1. ,eltv pfgecrfnm d "),
        caret_range: TextRange::caret("1. ,eltv pfgecrfnm d ".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let selected_text = "1. ?\n   ,eltv pfgecrfnm d ";

    assert!(web_keyboard_allows_captured_left_apply_selection(
        &context,
        selected_text
    ));

    let plan =
        stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::ScrollLock)
            .unwrap();
    let (replacement_text, actual_before_text) =
        web_keyboard_captured_left_replacement_text(&context, &plan, selected_text).unwrap();

    assert_eq!(actual_before_text, ",eltv pfgecrfnm d");
    assert_eq!(replacement_text, "будем запускать в ");
}

#[cfg(windows)]
#[test]
fn browser_scrolllock_prefers_current_line_selection() {
    assert!(web_keyboard_prefers_line_context_for_scrolllock(
        SurfaceKind::StickyNotes
    ));
    assert!(web_keyboard_prefers_line_context_for_scrolllock(
        SurfaceKind::BrowserEditor
    ));
    assert!(web_keyboard_prefers_line_context_for_scrolllock(
        SurfaceKind::FastBrowserEditor
    ));
}

#[cfg(windows)]
#[test]
fn outlook_meeting_recombo_supports_pause_and_ctrl_pause() {
    let target = ForegroundTarget {
        app_class: String::from("rctrl_renwnd32"),
        focused_class: String::from("REComboBox20W"),
        title: String::from("Stepler regression appointment"),
        process_name: Some(String::from("OUTLOOK")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };
    let probe = Win32EditMessagesMethod
        .probe(&target)
        .expect("Outlook meeting rich edit combo must expose Win32 text replacement");
    let resolver = stepler_platform::MethodResolver::default();
    for mode in [CorrectionMode::Pause, CorrectionMode::ScrollLock] {
        let decision = resolver
            .resolve_for_mode(&target, &[probe.clone()], mode)
            .unwrap();
        assert_eq!(decision.context_method, MethodId::Win32EditMessages);
        assert_eq!(decision.replacement_method, MethodId::Win32EditMessages);
    }
    assert!(!is_supported_edit_class("ComboBox"));
    assert!(!is_supported_edit_class("REComboBoxUnknown"));
}

#[cfg(windows)]
#[test]
fn web_keyboard_precise_range_apply_is_confluence_line_only() {
    assert!(web_keyboard_uses_precise_range_apply(
        "Security features - Chips - GS-Labs Wiki — Mozilla Firefox",
        "web-keyboard-fast-line-selection:hwnd:1",
        true
    ));
    assert!(!web_keyboard_uses_precise_range_apply(
        "Security features - Chips - GS-Labs Wiki — Mozilla Firefox",
        "web-keyboard-fast-line-selection:hwnd:1",
        false
    ));
    assert!(!web_keyboard_uses_precise_range_apply(
        "Security features - Chips - GS-Labs Wiki — Mozilla Firefox",
        "web-keyboard-selection-selected:hwnd:1",
        true
    ));
    assert!(!web_keyboard_uses_precise_range_apply(
        "ABC-123 - Jira - Google Chrome",
        "web-keyboard-fast-line-selection:hwnd:1",
        true
    ));
}

#[cfg(windows)]
#[test]
fn confluence_active_line_does_not_plan_over_clipboard_paragraph_breaks() {
    for (source, mode, expected, replacement) in [
        ("baremetal ilo\r\n", CorrectionMode::Pause, "ilo", "шдщ"),
        ("ghbdtn\r\n", CorrectionMode::Pause, "ghbdtn", "привет"),
        ("ghbdtn\r\n", CorrectionMode::ScrollLock, "ghbdtn", "привет"),
    ] {
        let context = web_keyboard_context(
            "MozillaWindowClass",
            "MozillaWindowClass",
            1,
            1,
            "web-keyboard-confluence-active-line",
            source.to_owned(),
            false,
        );
        let plan = stepler_core::build_replacement_plan(&context, mode).unwrap();
        assert_eq!(plan.expected_before_text, expected);
        assert_eq!(plan.replacement_text, replacement);
        assert!(!context.text_snapshot.contains(['\r', '\n']));
    }
}

#[cfg(windows)]
#[test]
fn confluence_active_line_requires_exact_selection_before_rebuilding() {
    let context = web_keyboard_context(
        "MozillaWindowClass",
        "MozillaWindowClass",
        1,
        1,
        "web-keyboard-confluence-active-line",
        "baremetal ilo".to_owned(),
        false,
    );
    let plan = stepler_core::build_replacement_plan(&context, CorrectionMode::Pause).unwrap();
    assert_eq!(
        confluence_active_line_replacement_text(&context, &plan, Some("baremetal ilo\r\n"))
            .unwrap(),
        "baremetal шдщ"
    );
    for selected in [
        None,
        Some("ilo"),
        Some("baremetbaremetal ilo"),
        Some("KEEP\tbaremetal ilo"),
        Some("MDS PROD\r\nbaremetal ilo"),
    ] {
        assert!(confluence_active_line_replacement_text(&context, &plan, selected).is_err());
    }
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_context_trims_trailing_line_breaks_before_planning() {
    let context = web_keyboard_context(
        "ApplicationFrameWindow",
        "Windows.UI.Input.InputSite.WindowClass",
        0x1,
        0x2,
        "web-keyboard-captured-left-selection",
        String::from("\r\nbcgjkmpeq outlookhaging.md\r\n"),
        false,
    );

    assert_eq!(context.text_snapshot, "\r\nbcgjkmpeq outlookhaging.md");
    assert_eq!(
        context.caret_range,
        TextRange::caret(context.text_snapshot.len())
    );

    let plan = stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::Pause)
        .unwrap();
    assert_eq!(plan.expected_before_text, "bcgjkmpeq");
    assert_eq!(plan.replacement_text, "используй");
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_replans_expanded_preflight_selection() {
    let context = TextContext {
        app_id: String::from("Chrome_WidgetWin_1/Chrome_WidgetWin_1"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: String::from("jnftn"),
        caret_range: TextRange::caret("jnftn".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let original_plan =
        stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::ScrollLock)
            .unwrap();

    assert_eq!(original_plan.expected_before_text, "jnftn");
    assert_eq!(original_plan.replacement_text, "отает");

    let (replacement_text, actual_before_text) = web_keyboard_captured_left_replacement_text(
        &context,
        &original_plan,
        "ну теперь то hf,jnftn",
    )
    .unwrap();

    assert_eq!(actual_before_text, "hf,jnftn");
    assert_eq!(replacement_text, "ну теперь то работает");
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_pause_preserves_ascii_assignment_prefix() {
    let text = "export NEXUS_FQDN=туч";
    let context = TextContext {
        app_id: String::from("Chrome_WidgetWin_1/Chrome_WidgetWin_1"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: text.to_owned(),
        caret_range: TextRange::caret(text.len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let plan = stepler_core::build_replacement_plan(&context, CorrectionMode::Pause).unwrap();

    let (replacement_text, actual_before_text) =
        web_keyboard_captured_left_replacement_text(&context, &plan, text).unwrap();

    assert_eq!(actual_before_text, "туч");
    assert_eq!(replacement_text, "export NEXUS_FQDN=nex");
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_scrolllock_rejects_multiline_preflight_prefix() {
    let context = TextContext {
        app_id: String::from("MozillaWindowClass/MozillaWindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: String::from("jnftn"),
        caret_range: TextRange::caret("jnftn".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let plan =
        stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::ScrollLock)
            .unwrap();

    let error = web_keyboard_captured_left_replacement_text(
        &context,
        &plan,
        "Confluence table above\r\nhf,jnftn",
    )
    .unwrap_err();

    assert!(matches!(
        error,
        PlatformError::ReplacementUnavailableReason(reason)
            if reason.starts_with("web_keyboard_captured_left_preflight multiline_prefix")
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_retries_short_suffix_selection() {
    let context = TextContext {
        app_id: String::from("MozillaWindowClass/MozillaWindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: String::from("z cjplfk"),
        caret_range: TextRange::caret("z cjplfk".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };

    assert!(web_keyboard_captured_left_should_retry_selection(
        &context, "cjplfk"
    ));
    assert!(!web_keyboard_captured_left_should_retry_selection(
        &context, "z cjplfk"
    ));
    assert!(!web_keyboard_captured_left_should_retry_selection(
        &context, "abc"
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_pause_rejects_non_whitespace_preflight_prefix() {
    let context = TextContext {
        app_id: String::from("ApplicationFrameWindow/Windows.UI.Input.InputSite.WindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: String::from("\r\nbcgjkmpeq outlookhaging.md"),
        caret_range: TextRange::caret("\r\nbcgjkmpeq outlookhaging.md".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let plan = stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::Pause)
        .unwrap();

    let error = web_keyboard_captured_left_replacement_text(
        &context,
        &plan,
        "Напиши мне, и лучше сразу пришли вывод:\r\nbcgjkmpeq outlookhaging.md",
    )
    .unwrap_err();

    assert!(matches!(
        error,
        PlatformError::ReplacementUnavailableReason(reason)
            if reason.starts_with("web_keyboard_captured_left_preflight non_whitespace_prefix")
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_captured_left_trims_trailing_line_breaks_for_sticky_notes() {
    let context = TextContext {
        app_id: String::from("ApplicationFrameWindow/Windows.UI.Input.InputSite.WindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-captured-left-selection:hwnd:2"),
        text_snapshot: String::from(". \r\nbcgjkpeq outlookhaging.md\r\n"),
        caret_range: TextRange::caret(". \r\nbcgjkpeq outlookhaging.md\r\n".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let original_plan =
        stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::Pause)
            .unwrap_err();
    assert_eq!(
        original_plan,
        stepler_core::CorrectionError::NoTextToReplace
    );

    let context_without_suffix = TextContext {
        text_snapshot: String::from(". \r\nbcgjkpeq outlookhaging.md"),
        caret_range: TextRange::caret(". \r\nbcgjkpeq outlookhaging.md".len()),
        ..context.clone()
    };
    let plan = stepler_core::build_replacement_plan(
        &context_without_suffix,
        stepler_core::CorrectionMode::Pause,
    )
    .unwrap();

    let (replacement_text, actual_before_text) = web_keyboard_captured_left_replacement_text(
        &context,
        &plan,
        ". \r\nbcgjkpeq outlookhaging.md\r\n",
    )
    .unwrap();

    assert_eq!(actual_before_text, "bcgjkpeq");
    assert_eq!(replacement_text, ". \r\nисползуй outlookhaging.md\r\n");
}

#[cfg(windows)]
#[test]
fn web_keyboard_sticky_line_replans_expanded_selection() {
    let context = TextContext {
        app_id: String::from("ApplicationFrameWindow/Windows.UI.Input.InputSite.WindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-line-selection:hwnd:2"),
        text_snapshot: String::from(
            "Когда pfdbcytn cyjdf, главное не перезапускать Outlook сразу.  ",
        ),
        caret_range: TextRange::caret(
            "Когда pfdbcytn cyjdf, главное не перезапускать Outlook сразу.  ".len(),
        ),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let plan =
        stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::ScrollLock)
            .unwrap();

    let selected_text = concat!(
        "Предыдущая строка\r\n",
        "Когда pfdbcytn cyjdf, главное не перезапускать Outlook сразу.  "
    );
    let (replacement_text, actual_before_text) =
        web_keyboard_sticky_line_replacement_text(&context, &plan, selected_text).unwrap();

    assert_eq!(actual_before_text, "pfdbcytn cyjdf,");
    assert_eq!(
        replacement_text,
        concat!(
            "Предыдущая строка\r\n",
            "Когда зависнет сноваб главное не перезапускать Outlook сразу.  "
        )
    );
}

#[cfg(windows)]
#[test]
fn web_keyboard_sticky_line_replacement_preserves_following_line_break() {
    let context = TextContext {
        app_id: String::from("ApplicationFrameWindow/Windows.UI.Input.InputSite.WindowClass"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-line-selection:hwnd:2"),
        text_snapshot: String::from("Ddtltybt d  gigachat"),
        caret_range: TextRange::caret("Ddtltybt d  gigachat".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };
    let plan =
        stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::ScrollLock)
            .unwrap();

    let (replacement_text, actual_before_text) =
        web_keyboard_sticky_line_replacement_text(&context, &plan, "Ddtltybt d  gigachat\r\n")
            .unwrap();

    assert_eq!(actual_before_text, "Ddtltybt d");
    assert_eq!(replacement_text, "Введение в  gigachat\r\n");
}

#[cfg(windows)]
#[test]
fn rocket_search_preserves_profile_on_left_context_retry() {
    let prefix = web_keyboard_control_prefix(
        "web-keyboard-captured-left-selection",
        WebKeyboardProfile::RocketSearch,
    );
    assert_eq!(prefix, "web-keyboard-rocket-captured-left-selection");
    let context = web_keyboard_context(
        "Chrome_WidgetWin_1",
        "Chrome_WidgetWin_1",
        1,
        2,
        prefix,
        "hello ghbdtn\r\n".into(),
        false,
    );
    assert!(web_keyboard_rocket_captured_left_context(
        &context.control_id
    ));
    assert!(web_keyboard_captured_left_context(&context.control_id));
    assert_eq!(context.text_snapshot, "hello ghbdtn");
}

#[cfg(windows)]
#[test]
fn rocket_active_line_context_does_not_mark_technical_selection_as_user_selection() {
    let context = TextContext {
        app_id: String::from("Chrome_WidgetWin_1/Chrome_RenderWidgetHostHWND"),
        window_id: String::from("hwnd:1"),
        control_id: String::from("web-keyboard-rocket-active-line-selection:hwnd:2"),
        text_snapshot: String::from("hello ghbdtn"),
        caret_range: TextRange::caret("hello ghbdtn".len()),
        selection_range: None,
        capabilities: Capabilities::default(),
        telemetry: Default::default(),
    };

    assert_eq!(context.selection_range, None);

    let plan = stepler_core::build_replacement_plan(&context, stepler_core::CorrectionMode::Pause)
        .unwrap();

    assert_eq!(
        plan.range,
        TextRange::new("hello ".len(), "hello ghbdtn".len())
    );
    assert_eq!(plan.expected_before_text, "ghbdtn");
    assert_eq!(plan.replacement_text, "привет");
}

#[cfg(windows)]
#[test]
fn web_keyboard_fast_profile_excludes_jira_until_its_contract_is_verified() {
    assert!(!web_keyboard_fast_profile_title_matches(
        "[CTP-11796] GS-Labs JIRA - Mozilla Firefox"
    ));
    assert!(web_keyboard_fast_profile_title_matches(
        "CVE - Chips - GS-Labs Wiki - Google Chrome"
    ));
    assert!(web_keyboard_fast_profile_title_matches(
        "Нет непрочитанных сообщений"
    ));
    assert!(web_keyboard_rocket_fast_profile_title_matches(
        "Нет непрочитанных сообщений"
    ));
    assert!(web_keyboard_fast_profile_title_matches(
        "2 unread messages - general - GS.Chat"
    ));
    assert!(web_keyboard_fast_profile_title_matches("Codex"));
}

#[cfg(windows)]
#[test]
fn web_keyboard_effective_profile_reports_jira_as_standard() {
    assert_eq!(
        web_keyboard_effective_profile_for_title(
            WebKeyboardProfile::Fast,
            "ABC-123 - JIRA - Google Chrome"
        ),
        WebKeyboardProfile::Standard
    );
    assert_eq!(
        web_keyboard_effective_profile_for_title(WebKeyboardProfile::Fast, "Codex"),
        WebKeyboardProfile::Fast
    );
}

#[cfg(windows)]
#[test]
fn web_keyboard_effective_profile_accelerates_only_chatgpt_desktop() {
    assert_eq!(
        web_keyboard_effective_profile_for_title(WebKeyboardProfile::Standard, "ChatGPT"),
        WebKeyboardProfile::Fast
    );
    assert_eq!(
        web_keyboard_effective_profile_for_title(WebKeyboardProfile::Standard, " ChatGPT "),
        WebKeyboardProfile::Fast
    );
    assert_eq!(
        web_keyboard_effective_profile_for_title(
            WebKeyboardProfile::Standard,
            "ChatGPT - Google Chrome"
        ),
        WebKeyboardProfile::Standard
    );
}

#[cfg(windows)]
#[test]
fn web_keyboard_relaxed_line_preflight_rejects_jira() {
    assert!(!web_keyboard_allows_relaxed_line_preflight_for_title(
        "ABC-123 - JIRA - Google Chrome"
    ));
}

#[cfg(windows)]
#[test]
fn web_keyboard_timing_profiles_are_profile_specific() {
    let standard = web_keyboard_timing_profile(WebKeyboardProfile::Standard);
    let fast = web_keyboard_timing_profile(WebKeyboardProfile::Fast);
    let rocket = web_keyboard_timing_profile(WebKeyboardProfile::RocketSearch);

    assert_ne!(standard.selected_timeout, fast.selected_timeout);
    assert_eq!(fast, rocket);
    assert!(fast.selected_timeout < standard.selected_timeout);
    assert!(fast.clipboard_timeout < standard.clipboard_timeout);
}

#[cfg(windows)]
#[test]
fn web_keyboard_control_prefixes_follow_profile_only() {
    assert_eq!(
        web_keyboard_control_prefix("web-keyboard-selection", WebKeyboardProfile::Standard),
        "web-keyboard-selection"
    );
    assert_eq!(
        web_keyboard_control_prefix("web-keyboard-selection", WebKeyboardProfile::Fast),
        "web-keyboard-fast-selection"
    );
    assert_eq!(
        web_keyboard_control_prefix("web-keyboard-line-selection", WebKeyboardProfile::Fast),
        "web-keyboard-fast-line-selection"
    );
    assert_eq!(
        web_keyboard_control_prefix("web-keyboard-selection", WebKeyboardProfile::RocketSearch),
        "web-keyboard-rocket-fast-selection"
    );
    assert_eq!(
        web_keyboard_control_prefix(
            "web-keyboard-line-selection",
            WebKeyboardProfile::RocketSearch
        ),
        "web-keyboard-rocket-fast-line-selection"
    );
}

#[cfg(windows)]
#[test]
fn web_keyboard_technical_target_does_not_expand_unknown_runtime_stack() {
    let target = ForegroundTarget {
        app_class: String::from("SomeCustomWindow"),
        focused_class: String::from("SomeCustomControl"),
        title: String::from("Custom"),
        process_name: Some(String::from("custom")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert!(!is_web_keyboard_technical_target(&target));
    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();
    assert_eq!(
        method_ids,
        vec![
            MethodId::UiAutomationEditableText,
            MethodId::UiAutomationDocumentText,
            MethodId::UiAutomationText,
        ]
    );
    let plan = probe_plan_for(&target);
    assert!(plan
        .suppressed_methods
        .contains(&MethodId::ClipboardSelection));
    assert!(plan.suppressed_methods.contains(&MethodId::SendInput));
    assert!(plan
        .suppressed_methods
        .contains(&MethodId::WebKeyboardSelection));
}

#[cfg(windows)]
#[test]
fn excel_cell_editor_gets_only_the_explicit_keyboard_selection_stack() {
    let editor = ForegroundTarget {
        app_class: String::from("XLMAIN"),
        focused_class: String::from("EXCEL6"),
        title: String::from("Book1 - Excel"),
        process_name: Some(String::from("EXCEL")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert!(is_web_keyboard_technical_target(&editor));
    let editor_methods = windows_method_probes(&editor)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();
    assert_eq!(editor_methods, vec![MethodId::WebKeyboardSelection]);

    let workbook = ForegroundTarget {
        focused_class: String::from("EXCEL7"),
        ..editor
    };
    assert!(!is_web_keyboard_technical_target(&workbook));
    assert!(!windows_method_probes(&workbook)
        .iter()
        .any(|probe| probe.method_id == MethodId::WebKeyboardSelection));
}

#[cfg(windows)]
#[test]
fn hotkey_failure_trace_summary_includes_probe_and_resolver_boundaries() {
    let target = ForegroundTarget {
        app_class: String::from("SomeCustomWindow"),
        focused_class: String::from("SomeCustomControl"),
        title: String::from("Custom"),
        process_name: Some(String::from("custom")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let summary = diagnostics::hotkey_failure_trace_summary_for_target(
        &target,
        stepler_core::CorrectionMode::Pause,
        "Platform(ReplacementUnavailable)",
    );

    assert!(summary.contains("surface=Unknown"));
    assert!(summary.contains("mode=Pause"));
    assert!(summary.contains("probe_plan=["));
    assert!(summary.contains("runtime=["));
    assert!(summary.contains("probes=["));
    assert!(summary.contains("probe_none=["));
    assert!(summary.contains("suppressed=["));
    assert!(summary.contains("policy_skipped=["));
    assert!(summary.contains("final=operation_failed:Platform(ReplacementUnavailable)"));
}

#[cfg(windows)]
#[test]
fn web_keyboard_rejects_browser_document_dump_as_field_text() {
    assert!(is_plausible_web_field_text("gjkt"));
    assert!(is_plausible_web_field_text("secure OTP"));
    assert!(!is_plausible_web_field_text(
        "2 unread messages - general\nSkip to main content\ngit"
    ));
    assert!(!is_plausible_web_field_text(&"a".repeat(513)));
}

#[cfg(windows)]
#[test]
fn shifted_web_selection_prefix_accepts_safe_editor_prefixes() {
    assert_eq!(
        shifted_web_selection_prefix(" ghbqltncz ", "ghbqltncz "),
        Some(" ")
    );
    assert_eq!(
        shifted_web_selection_prefix("1. ыуьпкфз", "ыуьпкфз"),
        Some("1. ")
    );
    assert_eq!(
        shifted_web_selection_prefix("  12. ыуьпкфз", "ыуьпкфз"),
        Some("  12. ")
    );
    assert_eq!(
        shifted_web_selection_prefix("xghbqltncz ", "ghbqltncz "),
        Some("x")
    );
    assert_eq!(
        shifted_web_selection_prefix(" ghbqltncz !", "ghbqltncz "),
        None
    );
    assert_eq!(
        shifted_web_selection_prefix("openVAS - ыуьпкфз", "ыуьпкфз"),
        Some("openVAS - ")
    );
    assert_eq!(
        shifted_web_selection_prefix("jo, Api rk.x ", "rk.x "),
        Some("jo, Api ")
    );
    assert_eq!(
        shifted_web_selection_prefix("строка выше\nыуьпкфз", "ыуьпкфз"),
        None
    );
}

#[cfg(windows)]
#[test]
fn fast_web_selection_prefix_preserves_safe_editor_prefixes() {
    assert_eq!(
        accepted_fast_web_selection_prefix(Some(" (c,jh "), "(c,jh "),
        Some(String::from(" "))
    );
    assert_eq!(
        accepted_fast_web_selection_prefix(Some("1. ыуьпкфз"), "ыуьпкфз"),
        Some(String::from("1. "))
    );
    assert_eq!(
        accepted_fast_web_selection_prefix(Some("jo, Api rk.x "), "rk.x "),
        Some(String::from("jo, Api "))
    );
    assert_eq!(
        accepted_fast_web_selection_prefix(Some("(c,jh "), "(c,jh "),
        Some(String::new())
    );
    assert_eq!(
        accepted_fast_web_selection_prefix(Some("x(c,jh "), "(c,jh "),
        Some(String::from("x"))
    );
}

#[cfg(windows)]
#[test]
fn yandex_chrome_widget_is_browser_like() {
    let target = ForegroundTarget {
        app_class: String::from("Chrome_Yandex_WidgetWin_1"),
        focused_class: String::from("Chrome_Yandex_WidgetWin_1"),
        title: String::from("OneDrive"),
        process_name: Some(String::from("browser")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert!(is_browser_like_target(&target));
    assert!(WebKeyboardSelectionMethod.probe(&target).is_some());
    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();
    assert!(!method_ids.contains(&MethodId::ClipboardSelection));
    assert!(!method_ids.contains(&MethodId::SendInput));
}

#[cfg(windows)]
#[test]
fn telegram_qt_window_uses_keyboard_selection_probe() {
    let target = ForegroundTarget {
        app_class: String::from("Qt51518QWindowIcon"),
        focused_class: String::from("Qt51518QWindowIcon"),
        title: String::from("Contact @ username"),
        process_name: Some(String::from("Telegram")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert!(is_telegram_target(&target));
    assert!(WebKeyboardSelectionMethod.probe(&target).is_some());
    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();
    assert!(!method_ids.contains(&MethodId::ClipboardSelection));
    assert!(!method_ids.contains(&MethodId::SendInput));
}

#[cfg(windows)]
#[test]
fn uia_text_method_does_not_probe_known_special_controls() {
    let edit = ForegroundTarget {
        app_class: String::from("Notepad"),
        focused_class: String::from("Edit"),
        title: String::new(),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };
    let terminal = ForegroundTarget {
        app_class: String::from("CASCADIA_HOSTING_WINDOW_CLASS"),
        focused_class: String::from("Windows.UI.Input.InputSite.WindowClass"),
        title: String::new(),
        process_name: None,
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert!(UiAutomationTextMethod.probe(&edit).is_none());
    assert!(UiAutomationTextMethod.probe(&terminal).is_none());
}

#[cfg(windows)]
#[test]
fn generic_risky_methods_do_not_probe_browser_like_controls() {
    let target = ForegroundTarget {
        app_class: String::from("Chrome_WidgetWin_1"),
        focused_class: String::from("Chrome_RenderWidgetHostHWND"),
        title: String::from("Confluence"),
        process_name: Some(String::from("chrome")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();

    assert!(!method_ids.contains(&MethodId::UiAutomationText));
    assert!(!method_ids.contains(&MethodId::ClipboardSelection));
    assert!(!method_ids.contains(&MethodId::SendInput));
}

#[cfg(windows)]
#[test]
fn browser_like_document_text_selection_is_safe_but_caret_fallback_is_blocked() {
    let target = ForegroundTarget {
        app_class: String::from("Chrome_WidgetWin_1"),
        focused_class: String::from("Chrome_WidgetWin_1"),
        title: String::from("Browser-like editor"),
        process_name: Some(String::from("chrome")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert_eq!(
        UiAutomationDocumentTextMethod
            .probe(&target)
            .map(|probe| probe.method_id),
        Some(MethodId::UiAutomationDocumentText)
    );
    assert!(!allow_uia_document_caret_fallback(&target));
    let method_ids = windows_method_probes(&target)
        .iter()
        .map(|probe| probe.method_id)
        .collect::<Vec<_>>();
    assert!(!method_ids.contains(&MethodId::UiAutomationText));
    assert!(!method_ids.contains(&MethodId::ClipboardSelection));
    assert!(!method_ids.contains(&MethodId::SendInput));
}

#[cfg(windows)]
#[test]
fn sticky_notes_document_text_allows_caret_fallback() {
    let target = ForegroundTarget {
        app_class: String::from("ApplicationFrameWindow"),
        focused_class: String::from("Windows.UI.Input.InputSite.WindowClass"),
        title: String::from("Sticky Notes"),
        process_name: Some(String::from("Microsoft.Notes")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert_eq!(
        UiAutomationDocumentTextMethod
            .probe(&target)
            .map(|probe| probe.method_id),
        Some(MethodId::UiAutomationDocumentText)
    );
    assert!(allow_uia_document_caret_fallback(&target));
}

#[cfg(windows)]
#[test]
fn word_com_method_probes_word_windows() {
    let target = ForegroundTarget {
        app_class: String::from("OpusApp"),
        focused_class: String::from("_WwG"),
        title: String::from("Document1 - Word"),
        process_name: Some(String::from("WINWORD")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = WordComMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::WordCom);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
    assert!(!probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn word_com_method_probes_outlook_word_editor_windows() {
    let target = ForegroundTarget {
        app_class: String::from("rctrl_renwnd32"),
        focused_class: String::from("_WwG"),
        title: String::from("Untitled - Message"),
        process_name: Some(String::from("OUTLOOK")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    let probe = WordComMethod.probe(&target).unwrap();

    assert_eq!(probe.method_id, MethodId::WordCom);
    assert_eq!(probe.safety, stepler_platform::ProbeSafety::Safe);
    assert!(!probe.requires_clipboard);
}

#[cfg(windows)]
#[test]
fn word_com_method_does_not_probe_outlook_explorer_windows() {
    let target = ForegroundTarget {
        app_class: String::from("rctrl_renwnd32"),
        focused_class: String::from("SUPERGRID"),
        title: String::from("Inbox - Outlook"),
        process_name: Some(String::from("OUTLOOK")),
        window_id: String::from("hwnd:1"),
        control_id: String::from("hwnd:2"),
    };

    assert!(WordComMethod.probe(&target).is_none());
}

#[test]
fn word_com_control_id_carries_absolute_base() {
    assert_eq!(parse_word_com_base("word-com:42:hwnd:ABC"), Some(42));
    assert_eq!(
        parse_word_com_base("outlook-word-com:42:hwnd:ABC"),
        Some(42)
    );
    assert_eq!(parse_word_com_base("word-com:nope:hwnd:ABC"), None);
}

#[test]
fn utf16le_base64_round_trips_word_text() {
    let encoded = encode_utf16le_base64("любовь");

    assert_eq!(encoded, "OwROBDEEPgQyBEwE");
    assert_eq!(decode_utf16le_base64(&encoded).unwrap(), "любовь");
}

#[test]
fn unsupported_control_error_keeps_diagnostic_classes() {
    let error = PlatformError::UnsupportedControl {
        app_class: String::from("Chrome_WidgetWin_1"),
        focused_class: String::from("Chrome_RenderWidgetHostHWND"),
    };

    assert_eq!(
            format!("{error:?}"),
            "UnsupportedControl { app_class: \"Chrome_WidgetWin_1\", focused_class: \"Chrome_RenderWidgetHostHWND\" }"
        );
}

#[test]
fn slice_by_range_uses_byte_offsets_and_checks_boundaries() {
    let text = "привет мир";

    assert_eq!(
        slice_by_range(text, TextRange::new(0, "привет".len())),
        Some("привет")
    );
    assert_eq!(slice_by_range(text, TextRange::new(1, 3)), None);
}

#[test]
fn replace_range_text_preserves_terminal_prefix() {
    let text = "echo ghbdtn vbh";
    let start = text.find("ghbdtn").unwrap();
    let end = text.len();

    assert_eq!(
        replace_range_text(text, TextRange::new(start, end), "привет мир"),
        Some(String::from("echo привет мир"))
    );
}

#[test]
fn console_prompt_line_parser_extracts_input() {
    assert_eq!(
        console_input_from_prompt_line("PS C:\\Users\\User> пше      "),
        "пше"
    );
    assert_eq!(console_input_from_prompt_line("ghbdtn vbh"), "ghbdtn vbh");
}

#[test]
fn converts_offsets_between_utf16_and_utf8_boundaries() {
    let text = "a привет 🌍";
    let byte_offset = "a привет".len();
    let edit_offset = byte_offset_to_edit_offset(text, byte_offset).unwrap();

    assert_eq!(
        edit_offset_to_byte_offset(text, edit_offset),
        Some(byte_offset)
    );
    assert_eq!(edit_offset_to_byte_offset(text, 999), None);
    assert_eq!(byte_offset_to_edit_offset(text, 3), None);
}

#[test]
fn converts_edit_offsets_with_crlf_counted_as_one_position() {
    let text = "one\r\ntwo\r\nвальс поле long ghbdtn vbh";
    let ghbdtn_start = text.find("ghbdtn").unwrap();
    let ghbdtn_end = ghbdtn_start + "ghbdtn".len();

    let edit_start = byte_offset_to_edit_offset(text, ghbdtn_start).unwrap();
    let edit_end = byte_offset_to_edit_offset(text, ghbdtn_end).unwrap();

    assert!(edit_start < ghbdtn_start);
    assert!(edit_end < ghbdtn_end);
    assert_eq!(
        edit_offset_to_byte_offset(text, edit_start),
        Some(ghbdtn_start)
    );
    assert_eq!(edit_offset_to_byte_offset(text, edit_end), Some(ghbdtn_end));
    assert_eq!(
        byte_offset_to_edit_offset(text, text.find('\n').unwrap()),
        None
    );
}

#[test]
fn clipboard_wide_string_round_trips_with_nul_terminator() {
    let wide = string_to_null_terminated_utf16("тест");

    assert_eq!(wide.last(), Some(&0));
    assert_eq!(utf16_until_nul_to_string(&wide), "тест");
}

#[test]
fn global_memory_bytes_round_up_to_even_utf16_size() {
    let wide = string_to_null_terminated_utf16("ab");
    let bytes = utf16_to_le_bytes(&wide);

    assert_eq!(bytes.len(), wide.len() * 2);
    assert_eq!(le_bytes_to_utf16(&bytes), wide);
}

#[test]
fn clipboard_snapshot_can_hold_multiple_formats() {
    let snapshot = ClipboardSnapshot {
        text: Some(String::from("hello")),
        sequence_number: Some(42),
        formats: vec![
            ClipboardFormatSnapshot {
                format: 1,
                bytes: vec![1, 2, 3],
            },
            ClipboardFormatSnapshot {
                format: CF_UNICODETEXT,
                bytes: utf16_to_le_bytes(&string_to_null_terminated_utf16("hello")),
            },
        ],
    };

    assert_eq!(snapshot.formats.len(), 2);
    assert_eq!(snapshot.text.as_deref(), Some("hello"));
}

#[cfg(windows)]
#[test]
fn text_probe_restore_does_not_restore_non_text_clipboard_formats() {
    let snapshot = ClipboardSnapshot {
        text: None,
        sequence_number: Some(42),
        formats: vec![ClipboardFormatSnapshot {
            format: 8,
            bytes: vec![1, 2, 3, 4],
        }],
    };

    assert!(clipboard_snapshot_for_text_probe_restore(&snapshot).is_none());
}

#[cfg(windows)]
#[test]
fn text_probe_restore_rebuilds_unicode_text_only_snapshot() {
    let snapshot = ClipboardSnapshot {
        text: Some(String::from("hello")),
        sequence_number: Some(42),
        formats: vec![
            ClipboardFormatSnapshot {
                format: CF_UNICODETEXT,
                bytes: utf16_to_le_bytes(&string_to_null_terminated_utf16("hello")),
            },
            ClipboardFormatSnapshot {
                format: 8,
                bytes: vec![1, 2, 3, 4],
            },
        ],
    };

    let restore_snapshot = clipboard_snapshot_for_text_probe_restore(&snapshot).unwrap();

    assert_eq!(restore_snapshot.text.as_deref(), Some("hello"));
    assert_eq!(restore_snapshot.formats.len(), 1);
    assert_eq!(restore_snapshot.formats[0].format, CF_UNICODETEXT);
}

#[cfg(windows)]
#[test]
fn clipboard_hglobal_filter_skips_gdi_handle_formats() {
    assert!(!clipboard_format_uses_hglobal(CF_BITMAP));
    assert!(!clipboard_format_uses_hglobal(CF_ENHMETAFILE));
    assert!(clipboard_format_uses_hglobal(CF_UNICODETEXT));
}

#[test]
fn keyboard_control_action_message_ids_round_trip() {
    for action in [
        KeyboardControlAction::SwitchToRussian,
        KeyboardControlAction::SwitchToEnglish,
        KeyboardControlAction::SwitchToNext,
    ] {
        assert_eq!(
            KeyboardControlAction::from_message_id(action.message_id()),
            Some(action)
        );
    }
    assert_eq!(KeyboardControlAction::from_message_id(99), None);
}

#[test]
fn keyboard_control_state_switches_only_on_single_ctrl() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(
        state.handle_key(VK_LCONTROL, false, true),
        Some(KeyboardControlAction::SwitchToRussian)
    );

    assert_eq!(state.handle_key(VK_RCONTROL, true, false), None);
    assert_eq!(state.handle_key(0x43, true, false), None);
    assert_eq!(state.handle_key(VK_RCONTROL, false, true), None);
}

#[test]
fn keyboard_control_state_ignores_orphan_ctrl_up() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LCONTROL, false, true), None);
    assert_eq!(state.handle_key(VK_RCONTROL, false, true), None);
}

#[test]
fn keyboard_control_state_accepts_plain_ctrl_after_short_human_pause() {
    let mut state = KeyboardControlHookState::default();
    state.last_layout_control_action_at = Some(Instant::now() - Duration::from_millis(300));

    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(
        state.handle_key(VK_LCONTROL, false, true),
        Some(KeyboardControlAction::SwitchToRussian)
    );
}

#[test]
fn keyboard_control_state_ignores_layout_controls_during_win_combo() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LWIN, true, false), None);
    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(state.handle_key(VK_LCONTROL, false, true), None);
    assert_eq!(state.handle_key(VK_LWIN, false, true), None);
    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(state.handle_key(VK_LCONTROL, false, true), None);

    state.suspend_layout_controls_until = Some(Instant::now() - Duration::from_millis(1));
    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(
        state.handle_key(VK_LCONTROL, false, true),
        Some(KeyboardControlAction::SwitchToRussian)
    );
}

#[test]
fn keyboard_control_state_recovers_from_missing_win_key_up() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LWIN, true, false), None);
    state.suspend_layout_controls_until = Some(Instant::now() - Duration::from_millis(1));
    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(
        state.handle_key(VK_LCONTROL, false, true),
        Some(KeyboardControlAction::SwitchToRussian)
    );
}

#[test]
fn keyboard_control_state_emits_correction_hotkey_once_until_key_up() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(
        state.handle_correction_hotkey(VK_PAUSE, true, false),
        Some(stepler_core::CorrectionMode::Pause)
    );
    assert_eq!(state.handle_correction_hotkey(VK_PAUSE, false, true), None);
    let mut state = KeyboardControlHookState::default();
    assert_eq!(
        state.handle_correction_hotkey(VK_CANCEL, true, false),
        Some(stepler_core::CorrectionMode::Pause)
    );
}

#[test]
fn keyboard_control_state_recovers_from_missing_pause_key_up() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(
        state.handle_correction_hotkey(VK_PAUSE, true, false),
        Some(stepler_core::CorrectionMode::Pause)
    );
    state.pause_down_at = Some(Instant::now() - Duration::from_millis(800));
    state.last_pause_at = Some(Instant::now() - Duration::from_millis(800));

    assert_eq!(
        state.handle_correction_hotkey(VK_PAUSE, true, false),
        Some(stepler_core::CorrectionMode::Pause)
    );
}

#[test]
fn keyboard_control_state_maps_ctrl_pause_to_scrolllock_mode() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(state.handle_correction_hotkey(VK_PAUSE, true, false), None);
    assert_eq!(state.handle_correction_hotkey(VK_PAUSE, false, true), None);
    assert_eq!(state.handle_key(VK_LCONTROL, false, true), None);
    assert_eq!(
        state.take_pending_scroll_lock_if_released(),
        Some(stepler_core::CorrectionMode::ScrollLock)
    );

    let mut state = KeyboardControlHookState::default();
    assert_eq!(state.handle_key(VK_RCONTROL, true, false), None);
    assert_eq!(state.handle_correction_hotkey(VK_CANCEL, true, false), None);
    assert_eq!(state.handle_correction_hotkey(VK_CANCEL, false, true), None);
    assert_eq!(state.handle_key(VK_RCONTROL, false, true), None);
    assert_eq!(
        state.take_pending_scroll_lock_if_released(),
        Some(stepler_core::CorrectionMode::ScrollLock)
    );
}

#[test]
fn keyboard_control_state_marks_ctrl_pause_as_used_when_terminal_handles_it() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(
        state.handle_terminal_pause_key(VK_PAUSE, true, false),
        TerminalPauseHandling::TranslateToF14
    );
    assert_eq!(
        state.handle_terminal_pause_key(VK_PAUSE, false, true),
        TerminalPauseHandling::Suppress
    );
    assert_eq!(state.handle_key(VK_LCONTROL, false, true), None);

    let mut state = KeyboardControlHookState::default();
    assert_eq!(state.handle_key(VK_RCONTROL, true, false), None);
    assert_eq!(
        state.handle_terminal_pause_key(VK_CANCEL, true, false),
        TerminalPauseHandling::TranslateToF14
    );
    assert_eq!(
        state.handle_terminal_pause_key(VK_CANCEL, false, true),
        TerminalPauseHandling::Suppress
    );
    assert_eq!(state.handle_key(VK_RCONTROL, false, true), None);
}

#[test]
fn keyboard_control_state_maps_classic_console_ctrl_pause_immediately() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(
        state.handle_classic_console_pause_key(VK_CANCEL, true, false),
        Some(stepler_core::CorrectionMode::ScrollLock)
    );
    assert_eq!(
        state.handle_classic_console_pause_key(VK_CANCEL, false, true),
        None
    );
    assert_eq!(state.handle_key(VK_LCONTROL, false, true), None);
    assert_eq!(state.take_pending_scroll_lock_if_released(), None);
}

#[test]
fn keyboard_control_state_maps_classic_console_plain_pause_immediately() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(
        state.handle_classic_console_pause_key(VK_PAUSE, true, false),
        Some(stepler_core::CorrectionMode::Pause)
    );
    assert_eq!(
        state.handle_classic_console_pause_key(VK_PAUSE, false, true),
        None
    );
}

#[test]
fn keyboard_control_state_maps_plain_terminal_pause_to_psreadline_chord() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(
        state.handle_terminal_pause_key(VK_PAUSE, true, false),
        TerminalPauseHandling::TranslateToF13
    );
    assert_eq!(
        state.handle_terminal_pause_key(VK_PAUSE, false, true),
        TerminalPauseHandling::Suppress
    );
}

#[test]
fn keyboard_control_state_suppresses_scrolllock_companion_c_briefly() {
    let mut state = KeyboardControlHookState::default();

    assert_eq!(state.handle_key(VK_LCONTROL, true, false), None);
    assert_eq!(state.handle_correction_hotkey(VK_PAUSE, true, false), None);
    assert!(state.should_suppress_companion_key(VK_C));
    assert!(state.should_suppress_companion_key(VK_C));
    assert!(state.should_suppress_companion_key(VK_HOME));
    assert!(state.should_suppress_companion_key(VK_RIGHT));
    assert!(!state.should_suppress_companion_key(VK_LCONTROL));
}

#[cfg(windows)]
#[test]
fn injected_keyboard_events_are_not_interpreted_as_user_controls() {
    let event = KbdLlHookStruct {
        vk_code: VK_CONTROL,
        flags: LLKHF_INJECTED,
        ..KbdLlHookStruct::default()
    };

    assert!(should_ignore_keyboard_hook_event(event));
}

#[cfg(windows)]
#[test]
fn send_input_keyboard_struct_has_windows_x64_size() {
    assert_eq!(std::mem::size_of::<Input>(), 40);
}

#[cfg(windows)]
#[test]
fn send_input_uses_scan_codes_for_keyboard_events() {
    let input = Input::keyboard_scan_code(VK_C, false, 0);
    let keyboard = unsafe { input.input.ki };

    assert_eq!(keyboard.vk, 0);
    assert_ne!(keyboard.scan, 0);
    assert_eq!(keyboard.flags & KEYEVENTF_SCANCODE, KEYEVENTF_SCANCODE);
}

#[cfg(windows)]
#[test]
fn send_input_can_use_virtual_keys_for_terminal_shortcuts() {
    let input = Input::keyboard_virtual_key(VK_C, false, 0);
    let keyboard = unsafe { input.input.ki };

    assert_eq!(keyboard.vk, VK_C as u16);
    assert_eq!(keyboard.scan, 0);
    assert_eq!(keyboard.flags & KEYEVENTF_SCANCODE, 0);
}

#[cfg(windows)]
#[test]
fn web_navigation_events_use_virtual_keys() {
    for vk in [VK_CONTROL, VK_LSHIFT, VK_HOME, VK_LEFT] {
        let input = keyboard_input_from_event(web_navigation_input(vk, false));
        let keyboard = unsafe { input.input.ki };

        assert_eq!(keyboard.vk, vk as u16);
        assert_eq!(keyboard.scan, 0);
        assert_eq!(keyboard.flags & KEYEVENTF_SCANCODE, 0);
    }
}

#[cfg(windows)]
#[test]
fn send_input_can_emit_unicode_units() {
    let input = Input::keyboard_unicode('я' as u16, false);
    let keyboard = unsafe { input.input.ki };

    assert_eq!(keyboard.vk, 0);
    assert_eq!(keyboard.scan, 'я' as u16);
    assert_eq!(keyboard.flags & KEYEVENTF_UNICODE, KEYEVENTF_UNICODE);
}

#[test]
fn hotkeyhandler_markers_are_not_user_selection_text() {
    assert!(looks_like_hotkeyhandler_marker(
        "__HKH_SELECTED_MARKER_cc58bf97238446389051bab0525c89da__"
    ));
    assert!(looks_like_hotkeyhandler_marker(
        "__HKH_LEFT_TEXT_MARKER_cc58bf97238446389051bab0525c89da__"
    ));
    assert!(!looks_like_hotkeyhandler_marker("k.,jdm"));
}

#[cfg(windows)]
#[test]
fn send_input_marks_navigation_keys_as_extended() {
    for vk in [VK_HOME, VK_END, VK_INSERT] {
        let input = Input::keyboard_scan_code(vk, false, 0);
        let keyboard = unsafe { input.input.ki };

        assert_eq!(
            keyboard.flags & KEYEVENTF_EXTENDEDKEY,
            KEYEVENTF_EXTENDEDKEY,
            "vk=0x{vk:X} must not be sent as a numpad key"
        );
    }
}

#[cfg(windows)]
#[test]
fn uia_apply_preflight_reports_each_failed_guard_before_writing() {
    // Run the real production guards and output parser with synthetic UIA objects.
    // No desktop focus or keyboard input is changed.
    let guards = UIA_APPLY_SCRIPT
        .split_once("$element = Find-ElementByRuntimeId $env:STEPLER_UIA_RUNTIME_ID")
        .unwrap()
        .1;
    let prefix = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$case = $env:STEPLER_TEST_UIA_CASE
$element = if ($case -eq 'missing') { $null } else { [pscustomobject]@{} }
function Runtime-Id($e) { if ($case -eq 'identity') { 'changed' } else { 'expected' } }
function ConvertFrom-B64($value) { [System.Text.Encoding]::Unicode.GetString([Convert]::FromBase64String($value)) }
function ConvertTo-B64($value) { [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($value)) }
function Get-Pattern($e, $pattern) {
    if ($case -eq 'pattern' -or $pattern -eq [System.Windows.Automation.TextPattern]::Pattern) { return $null }
    $value = [pscustomobject]@{ Current = [pscustomobject]@{ IsReadOnly = ($case -eq 'readonly'); Value = $(if ($case -eq 'text') { 'PRIVATE ACTUAL' } else { 'PRIVATE EXPECTED' }) } }
    $value | Add-Member -MemberType ScriptMethod -Name SetValue -Value {
        param($replacement)
        if ($case -eq 'write') { throw 'PRIVATE WRITE EXCEPTION' }
        if ($case -ne 'success') { throw 'UNEXPECTED_WRITE' }
        $this.Current.Value = $replacement
    }
    return $value
}
"#;
    let script = format!("{prefix}\n{guards}");
    let mut context = TextContext::new("PRIVATE EXPECTED");
    context.control_id = "uia:expected:hwnd:1".into();
    context.window_id = "hwnd:1".into();
    let plan = ReplacementPlan {
        range: TextRange::new(0, context.text_snapshot.len()),
        expected_before_text: context.text_snapshot.clone(),
        replacement_text: "PRIVATE REPLACEMENT".into(),
        reason: "test".into(),
        confidence: 1.0,
    };
    for (case, reason) in [
        ("missing", "uia_apply_element_missing"),
        ("identity", "uia_apply_runtime_id_changed"),
        ("pattern", "uia_apply_value_pattern_unavailable"),
        ("readonly", "uia_apply_read_only"),
        ("text", "uia_apply_text_changed"),
        ("write", "uia_apply_write_failed"),
        ("success", "none"),
    ] {
        let mut logs = Vec::new();
        let result = apply_uia_text_replacement_with_runner(
            &context,
            &plan,
            MethodId::UiAutomationEditableText,
            |production_script, env| {
                assert_eq!(production_script, UIA_APPLY_SCRIPT);
                let mut env = env.to_vec();
                env.push(("STEPLER_TEST_UIA_CASE", case.into()));
                let output = run_powershell_script(&script, &env)?;
                if case != "success" {
                    let fields = parse_key_value_lines(&output);
                    assert_eq!(
                        fields.get("error").map(String::as_str),
                        Some(reason),
                        "case={case}"
                    );
                    assert!(!output.contains("PRIVATE"));
                }
                Ok(output)
            },
            |message| logs.push(message.to_owned()),
        );
        if case == "success" {
            assert_eq!(
                result.unwrap().actual_after_text.as_deref(),
                Some("PRIVATE REPLACEMENT")
            );
            assert!(logs.is_empty());
        } else {
            assert_eq!(
                result,
                Err(if case == "write" {
                    PlatformError::ReplacementUnavailable
                } else {
                    PlatformError::PreflightFailed
                }),
                "case={case}"
            );
            assert_eq!(logs.len(), 1);
            assert!(logs[0].contains(&format!(
                "method=uia_editable_text outcome=failed reason={reason}"
            )));
            assert!(!logs[0].contains("PRIVATE"));
        }
    }
}

#[cfg(windows)]
#[test]
fn uia_apply_local_and_execution_failures_are_distinct_and_private() {
    let mut context = TextContext::new("PRIVATE EXPECTED");
    context.control_id = "uia:expected:hwnd:1".into();
    context.window_id = "hwnd:1".into();
    let mut plan = ReplacementPlan {
        range: TextRange::new(0, context.text_snapshot.len()),
        expected_before_text: "PRIVATE WRONG".into(),
        replacement_text: "PRIVATE REPLACEMENT".into(),
        reason: "test".into(),
        confidence: 1.0,
    };
    let mut logs = Vec::new();
    let result = apply_uia_text_replacement_with_runner(
        &context,
        &plan,
        MethodId::UiAutomationEditableText,
        |_, _| panic!("invalid plan must never reach UIA"),
        |message| logs.push(message.to_owned()),
    );
    assert_eq!(result, Err(PlatformError::PreflightFailed));
    assert!(logs[0].contains("reason=uia_apply_plan_text_mismatch"));
    plan.expected_before_text = context.text_snapshot.clone();
    for (output, reason, error) in [
        (
            Ok("ok=0\nerror=PRIVATE UNKNOWN\n".into()),
            "uia_apply_unspecified_failure",
            PlatformError::PreflightFailed,
        ),
        (
            Err(PlatformError::ReplacementUnavailable),
            "uia_apply_script_execution_failed",
            PlatformError::ReplacementUnavailable,
        ),
    ] {
        let result = apply_uia_text_replacement_with_runner(
            &context,
            &plan,
            MethodId::UiAutomationEditableText,
            |_, _| output,
            |message| logs.push(message.to_owned()),
        );
        assert_eq!(result, Err(error));
        assert!(logs.last().unwrap().contains(reason));
    }
    assert!(logs.iter().all(|line| !line.contains("PRIVATE")));
}

#[test]
fn terminal_pane_profile_recognizes_powershell_without_using_tab_captions() {
    for title in [
        "Terminal",
        "Claude Code",
        "Тикет 21 в соседнем агенте",
        "Cassette audit",
        "a custom project name",
    ] {
        assert_eq!(
            terminal_profile::pane_profile_route("PowerShell", title),
            TerminalPassthrough::PsReadLine
        );
    }
    assert_eq!(
        terminal_profile::pane_profile_route("Windows PowerShell", "custom"),
        TerminalPassthrough::PsReadLine
    );
    assert_eq!(
        terminal_profile::pane_profile_route("Ubuntu", "PowerShell"),
        TerminalPassthrough::UnknownTerminal
    );
    assert_eq!(
        terminal_profile::pane_profile_route("Command Prompt", "PowerShell"),
        TerminalPassthrough::UnknownTerminal
    );
    assert_eq!(
        terminal_profile::pane_profile_route("PowerShell", "stepler-remote-ready user@host"),
        TerminalPassthrough::SshRemote
    );
    assert_eq!(
        terminal_profile::pane_profile_route("PowerShell", "stepler-terminal-app qwen"),
        TerminalPassthrough::TerminalApp
    );
}

#[test]
fn terminal_profile_handoff_rejects_changed_focus_and_stale_resolution() {
    use terminal_profile::handoff_allowed;
    assert!(handoff_allowed(1, 1, true, Duration::from_millis(100)));
    assert!(!handoff_allowed(1, 2, true, Duration::from_millis(100)));
    assert!(!handoff_allowed(1, 1, false, Duration::from_millis(100)));
    assert!(!handoff_allowed(0, 0, true, Duration::from_millis(100)));
    assert!(!handoff_allowed(1, 1, true, Duration::from_millis(251)));
}
