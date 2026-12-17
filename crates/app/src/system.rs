//! macOS glue for screen captures, copying the selection in another app and
//! the permissions both need. Every `unsafe` in the app outside GPUI lives here.

use jiff::ZonedDateTime;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSPasteboard, NSPasteboardItem, NSPasteboardTypeString, NSPasteboardWriting,
    NSRunningApplication,
};
use objc2_core_graphics::{
    CGDirectDisplayID, CGEvent, CGEventFlags, CGEventTapLocation, CGGetActiveDisplayList,
    CGGetDisplaysWithPoint, CGPreflightScreenCaptureAccess,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::{
    ffi::c_void,
    hash::{BuildHasher, RandomState},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    /// macOS draws a crosshair and the user drags a box.
    Area,
    /// The display under the pointer.
    Screen,
}

/// Runs `screencapture` and waits for it, so call it off the main thread.
/// `None` when the user pressed esc or the capture failed.
pub fn capture(kind: Capture, dir: &Path) -> Option<PathBuf> {
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!("nudge: cannot create {}: {e}", dir.display());
        return None;
    }
    let path = dir.join(shot_file_name());
    let mut command = Command::new("/usr/sbin/screencapture");
    match kind {
        Capture::Area => command.args(["-i", "-s", "-x"]),
        // screencapture counts displays from 1, in CoreGraphics' order.
        Capture::Screen => command.args(["-x", "-D", &display_number().to_string()]),
    };
    match command.arg(&path).status() {
        Ok(status) if status.success() && path.exists() => Some(path),
        Ok(_) => None,
        Err(e) => {
            eprintln!("nudge: screencapture failed: {e}");
            None
        }
    }
}

/// `2026-12-15-143205-3fa2.png`: sorts by time, and the suffix keeps two
/// captures in the same second apart.
fn shot_file_name() -> String {
    let suffix = RandomState::new().hash_one(Instant::now()) & 0xffff;
    let time = ZonedDateTime::now().strftime("%Y-%m-%d-%H%M%S");
    format!("{time}-{suffix:04x}.png")
}

/// The CoreGraphics id of the display under the pointer.
pub fn display_under_pointer() -> Option<CGDirectDisplayID> {
    let pointer = CGEvent::location(CGEvent::new(None).as_deref());
    let mut display = 0;
    let mut count = 0;
    // SAFETY: both out-pointers are valid locals and room is asked for one display.
    unsafe { CGGetDisplaysWithPoint(pointer, 1, &mut display, &mut count) };
    (count == 1).then_some(display)
}

/// 1-based position of the display under the pointer in the active list,
/// which is what `screencapture -D` takes. 1 is the main display.
fn display_number() -> usize {
    let mut displays = [0; 16];
    let mut count = 0;
    // SAFETY: the buffer holds 16 ids and `count` is a valid local.
    unsafe { CGGetActiveDisplayList(16, displays.as_mut_ptr(), &mut count) };
    let active = &displays[..(count as usize).min(displays.len())];
    display_under_pointer()
        .and_then(|id| active.iter().position(|d| *d == id))
        .map_or(1, |ix| ix + 1)
}

/// The text selected in the frontmost app. Posts Cmd+C, reads the copy and
/// puts the clipboard back as it was. Without Accessibility permission macOS
/// drops the keystroke, so this returns the clipboard as it stands.
///
/// Call it before Nudge activates, so the other app still has focus. It can
/// wait about 300 ms, so call it off the main thread.
pub fn grab_selection() -> Option<String> {
    objc2::rc::autoreleasepool(|_| {
        let board = NSPasteboard::generalPasteboard();
        if !accessibility_allowed() {
            return clipboard_text(&board);
        }
        let before = board.changeCount();
        let saved = snapshot(&board);
        post_copy();

        let deadline = Instant::now() + Duration::from_millis(300);
        while board.changeCount() == before {
            if Instant::now() >= deadline {
                return clipboard_text(&board);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let text = clipboard_text(&board);
        board.clearContents();
        if !saved.is_empty() {
            let items: Vec<Retained<ProtocolObject<dyn NSPasteboardWriting>>> = saved
                .into_iter()
                .map(ProtocolObject::from_retained)
                .collect();
            board.writeObjects(&NSArray::from_retained_slice(&items));
        }
        text
    })
}

fn clipboard_text(board: &NSPasteboard) -> Option<String> {
    // SAFETY: a constant AppKit exports. Reading it has no side effects.
    let string_type = unsafe { NSPasteboardTypeString };
    board.stringForType(string_type).map(|s| s.to_string())
}

/// Copies of every item on the pasteboard, every type each one offers.
fn snapshot(board: &NSPasteboard) -> Vec<Retained<NSPasteboardItem>> {
    let Some(items) = board.pasteboardItems() else {
        return Vec::new();
    };
    items
        .iter()
        .map(|item| {
            let copy = NSPasteboardItem::new();
            for kind in item.types().iter() {
                if let Some(data) = item.dataForType(&kind) {
                    copy.setData_forType(&data, &kind);
                }
            }
            copy
        })
        .collect()
}

/// Cmd+C with the flags set to Command alone, so the modifiers still held
/// from the global shortcut don't turn it into another keystroke.
fn post_copy() {
    const KEY_C: u16 = 0x08;
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, KEY_C, down);
        CGEvent::set_flags(event.as_deref(), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, event.as_deref());
    }
}

/// Whether Nudge is the app the user is in.
pub fn app_is_active() -> bool {
    NSRunningApplication::currentApplication().isActive()
}

pub fn screen_recording_allowed() -> bool {
    CGPreflightScreenCaptureAccess()
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
}

pub fn accessibility_allowed() -> bool {
    // SAFETY: takes no arguments and only reads the process's trust state.
    unsafe { AXIsProcessTrusted() }
}

/// Shows the system prompt that sends the user to Accessibility settings.
pub fn ask_accessibility() {
    let key = NSString::from_str("AXTrustedCheckOptionPrompt");
    let options = NSDictionary::from_slices(&[&*key], &[&*NSNumber::new_bool(true)]);
    // SAFETY: NSDictionary is toll-free bridged to the CFDictionary it expects,
    // and `options` outlives the call.
    unsafe { AXIsProcessTrustedWithOptions(Retained::as_ptr(&options).cast()) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    ScreenRecording,
    Accessibility,
}

/// Asks for the permission, then opens its pane. macOS lists an app in these
/// panes only once it has asked, and its + button won't add one by hand.
pub fn open_privacy_pane(pane: Pane) {
    let anchor = match pane {
        Pane::ScreenRecording => {
            if !screen_recording_allowed() {
                list_for_screen_recording();
            }
            "Privacy_ScreenCapture"
        }
        Pane::Accessibility => {
            ask_accessibility();
            "Privacy_Accessibility"
        }
    };
    open(&format!(
        "x-apple.systempreferences:com.apple.preference.security?{anchor}"
    ));
}

/// macOS never prompts for Screen Recording and `CGRequestScreenCaptureAccess`
/// doesn't list the app. A refused capture does, so make one and discard it.
/// Refusal is immediate, so this barely blocks.
fn list_for_screen_recording() {
    let probe = std::env::temp_dir().join("nudge-screen-recording-probe.png");
    if let Err(e) = Command::new("/usr/sbin/screencapture")
        .arg("-x")
        .arg(&probe)
        .status()
    {
        eprintln!("nudge: screencapture failed: {e}");
    }
    std::fs::remove_file(&probe).ok();
}

/// Opens a file in its default app, Preview for screenshots.
pub fn open_file(path: &Path) {
    open(&path.to_string_lossy());
}

fn open(target: &str) {
    match Command::new("/usr/bin/open").arg(target).spawn() {
        // Reap it off the main thread so it never lingers as a zombie.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("nudge: cannot open {target}: {e}"),
    }
}
