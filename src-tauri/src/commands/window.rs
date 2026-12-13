//! Window-level commands and drag-pasteboard access.

use crate::update_download;

/// macOS-only: read file paths from the drag pasteboard (`NSDragPboard`).
/// `WKWebView`'s HTML5 `DataTransfer` hides non-text types from JS, so we read
/// the OS pasteboard directly during a drop event to recover file paths
/// (e.g. `VSCode`'s tree-view drags put `public.file-url` + text here).
#[cfg(target_os = "macos")]
#[tauri::command]
#[allow(deprecated)] // NSFilenamesPboardType is deprecated but still the most reliable Finder signal
pub(crate) fn tauri_read_drag_pboard() -> Vec<String> {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::ClassType;
    use objc2_app_kit::{
        NSFilenamesPboardType, NSPasteboard, NSPasteboardNameDrag, NSPasteboardTypeString,
    };
    use objc2_foundation::{NSArray, NSString, NSURL};

    // SAFETY: extern statics (NSPasteboardNameDrag, NSFilenamesPboardType,
    // NSPasteboardTypeString) come from AppKit and are valid for the program's
    // lifetime; `readObjectsForClasses:options:` with `[NSURL]` is a safe read.
    unsafe {
        let pb = NSPasteboard::pasteboardWithName(NSPasteboardNameDrag);
        let mut paths: Vec<String> = Vec::new();

        // 1. NSURL via readObjectsForClasses:options: — works for any app that
        //    provides public.file-url / public.url items (Finder, VSCode, etc.).
        let classes: Retained<NSArray<AnyClass>> = NSArray::from_slice(&[NSURL::class()]);
        if let Some(arr) = pb.readObjectsForClasses_options(&classes, None) {
            for obj in arr.to_vec() {
                if let Ok(url) = obj.downcast::<NSURL>() {
                    if url.isFileURL() {
                        if let Some(path) = url.to_file_path() {
                            let s = path.to_string_lossy().into_owned();
                            if !s.is_empty() {
                                paths.push(s);
                            }
                        }
                    }
                }
            }
        }

        // 2. NSFilenamesPboardType (deprecated but still used by Finder as a
        //    property list of path strings).
        if paths.is_empty() {
            if let Some(plist) = pb.propertyListForType(NSFilenamesPboardType) {
                if let Ok(arr) = plist.downcast::<NSArray<AnyObject>>() {
                    for item in arr.to_vec() {
                        if let Ok(s) = item.downcast::<NSString>() {
                            let p = s.to_string();
                            if !p.is_empty() {
                                paths.push(p);
                            }
                        }
                    }
                }
            }
        }

        // 3. text/plain fallback (some apps write the absolute path here and
        //    nothing else; WKWebView also hides this from JS in some cases).
        if paths.is_empty() {
            if let Some(s) = pb.stringForType(NSPasteboardTypeString) {
                let p = s.to_string();
                if !p.is_empty() {
                    paths.push(p);
                }
            }
        }

        paths
    }
}

#[cfg(not(target_os = "macos"))]
#[tauri::command]
pub(crate) fn tauri_read_drag_pboard() -> Vec<String> {
    Vec::new()
}

#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub(crate) fn set_window_title(title: String, window: tauri::Window) -> Result<(), String> {
    window.set_title(&title).map_err(|e| e.to_string())
}

/// Opens an absolute local path from the terminal context menu. Unlike
/// `update_download::reveal_downloaded_file` this accepts directories too —
/// terminal output names both files and directories. A directory opens itself
/// (revealing it would only select it inside its parent); a file is revealed
/// selected in its containing folder.
#[tauri::command]
#[allow(
    clippy::needless_pass_by_value,
    reason = "tauri command arguments are deserialized by value"
)]
pub(crate) fn reveal_path(path: String) -> Result<(), String> {
    let path = std::path::Path::new(&path);
    if !path.is_absolute() || !path.exists() {
        return Err("not_found".into());
    }
    if path.is_dir() {
        return update_download::open_path(path).map_err(|e| e.to_string());
    }
    dinotty_server::workspace::reveal_in_file_manager(path).map_err(|e| e.to_string())
}
