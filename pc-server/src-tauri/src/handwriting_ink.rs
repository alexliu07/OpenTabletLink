//! Windows native handwriting recognition (WinRT `Windows.UI.Input.Inking`) and
//! Unicode text injection (`SendInput` with `KEYEVENTF_UNICODE`).
//!
//! Uses the built-in Windows InkRecognizerContainer so recognition is 100% offline,
//! low-latency (~20-40ms), zero extra bundle size, and supports multi-character Chinese,
//! English, Japanese, and mixed handwriting with Top-N candidate lists.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Deserialize)]
pub struct InkStrokePointDto {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecognizerInfoDto {
    pub name: String,
    pub short_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecognitionResultDto {
    pub candidates: Vec<String>,
    pub recognizer_name: String,
}

/// Short human-friendly badge label for a Windows recognizer name.
pub fn short_label_for_recognizer(name: &str) -> String {
    let lc = name.to_ascii_lowercase();
    if name.contains("中文") && (name.contains("繁") || lc.contains("traditional")) {
        "繁".into()
    } else if name.contains("中文") || lc.contains("chinese") {
        "中".into()
    } else if name.contains("日本") || lc.contains("japanese") {
        "日".into()
    } else if lc.contains("korean") || name.contains("한국") {
        "한".into()
    } else if lc.contains("english") {
        "EN".into()
    } else {
        name.chars().take(3).collect()
    }
}

/// Pick the best default recognizer (prefers Simplified Chinese if installed, then English, else first).
pub fn choose_default_recognizer(recognizers: &[RecognizerInfoDto]) -> String {
    if let Some(r) = recognizers
        .iter()
        .find(|r| r.name.contains("中文(简体)") || r.name.contains("中文（简体）"))
    {
        return r.name.clone();
    }
    if let Some(r) = recognizers.iter().find(|r| r.name.contains("中文")) {
        return r.name.clone();
    }
    if let Some(r) = recognizers
        .iter()
        .find(|r| r.name.to_ascii_lowercase().contains("english (us)"))
    {
        return r.name.clone();
    }
    recognizers
        .first()
        .map(|r| r.name.clone())
        .unwrap_or_default()
}

/// Combine per-segment recognition candidates into up to `max_candidates` full-line candidates.
pub fn assemble_line_candidates(segments: &[Vec<String>], max_candidates: usize) -> Vec<String> {
    let non_empty: Vec<&Vec<String>> = segments.iter().filter(|s| !s.is_empty()).collect();
    if non_empty.is_empty() {
        return Vec::new();
    }

    if non_empty.len() == 1 {
        let mut seen = HashSet::new();
        return non_empty[0]
            .iter()
            .filter(|s| !s.trim().is_empty())
            .filter(|s| seen.insert((*s).clone()))
            .take(max_candidates)
            .cloned()
            .collect();
    }

    let join_tokens = |tokens: &[&str]| -> String {
        let mut out = String::new();
        for tok in tokens {
            if tok.is_empty() {
                continue;
            }
            if !out.is_empty() {
                let prev_ascii = out
                    .chars()
                    .last()
                    .map(|c| c.is_ascii_alphanumeric())
                    .unwrap_or(false);
                let next_ascii = tok
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_alphanumeric())
                    .unwrap_or(false);
                if prev_ascii && next_ascii {
                    out.push(' ');
                }
            }
            out.push_str(tok);
        }
        out
    };

    let primary: Vec<&str> = non_empty.iter().map(|s| s[0].as_str()).collect();
    let mut results: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let first = join_tokens(&primary);
    if !first.trim().is_empty() && seen.insert(first.clone()) {
        results.push(first);
    }

    // Generate alternative full-line candidates by varying segments from right to left
    for alt_rank in 1..6 {
        for seg_idx in (0..non_empty.len()).rev() {
            if results.len() >= max_candidates {
                break;
            }
            if let Some(alt_word) = non_empty[seg_idx].get(alt_rank) {
                let mut combo = primary.clone();
                combo[seg_idx] = alt_word.as_str();
                let joined = join_tokens(&combo);
                if !joined.trim().is_empty() && seen.insert(joined.clone()) {
                    results.push(joined);
                }
            }
        }
        if results.len() >= max_candidates {
            break;
        }
    }

    results
}

#[cfg(windows)]
mod win_imp {
    use super::{
        assemble_line_candidates, short_label_for_recognizer, InkStrokePointDto,
        RecognitionResultDto, RecognizerInfoDto,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;
    use windows::core::{implement, Result as WinResult};
    use windows::Foundation::Collections::{IIterable, IIterable_Impl, IIterator, IIterator_Impl};
    use windows::Foundation::Point;
    use windows::UI::Input::Inking::{
        InkRecognitionTarget, InkRecognizerContainer, InkStrokeBuilder, InkStrokeContainer,
    };
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

    #[implement(IIterable<Point>)]
    struct PointIterable {
        points: Vec<Point>,
    }

    impl IIterable_Impl<Point> for PointIterable_Impl {
        fn First(&self) -> WinResult<IIterator<Point>> {
            let iter = PointIterator {
                points: self.points.clone(),
                index: AtomicUsize::new(0),
            };
            Ok(iter.into())
        }
    }

    #[implement(IIterator<Point>)]
    struct PointIterator {
        points: Vec<Point>,
        index: AtomicUsize,
    }

    impl IIterator_Impl<Point> for PointIterator_Impl {
        fn Current(&self) -> WinResult<Point> {
            let i = self.index.load(Ordering::Relaxed);
            Ok(self.points.get(i).copied().unwrap_or_default())
        }

        fn HasCurrent(&self) -> WinResult<bool> {
            let i = self.index.load(Ordering::Relaxed);
            Ok(i < self.points.len())
        }

        fn MoveNext(&self) -> WinResult<bool> {
            let next = self.index.fetch_add(1, Ordering::Relaxed) + 1;
            Ok(next < self.points.len())
        }

        fn GetMany(&self, items: &mut [Point]) -> WinResult<u32> {
            let start = self.index.load(Ordering::Relaxed);
            let avail = self.points.len().saturating_sub(start);
            let count = avail.min(items.len());
            items[..count].copy_from_slice(&self.points[start..start + count]);
            self.index.store(start + count, Ordering::Relaxed);
            Ok(count as u32)
        }
    }

    fn ensure_com_mta() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
    }

    pub fn list_recognizers() -> Vec<RecognizerInfoDto> {
        // Run WinRT MTA COM query on a short-lived worker thread so we NEVER initialize
        // the caller's thread (e.g. Tauri's main UI thread) as COINIT_MULTITHREADED,
        // which would break tao/WebView2's OleInitialize (STA) with RPC_E_CHANGED_MODE.
        std::thread::Builder::new()
            .name("otl-ink-enum".into())
            .spawn(list_recognizers_on_mta_thread)
            .ok()
            .and_then(|h| h.join().ok())
            .unwrap_or_default()
    }

    fn list_recognizers_on_mta_thread() -> Vec<RecognizerInfoDto> {
        ensure_com_mta();
        let Ok(container) = InkRecognizerContainer::new() else {
            return Vec::new();
        };
        let Ok(list) = container.GetRecognizers() else {
            return Vec::new();
        };
        let Ok(count) = list.Size() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(count as usize);
        for i in 0..count {
            if let Ok(rec) = list.GetAt(i) {
                if let Ok(name) = rec.Name() {
                    let s = name.to_string_lossy();
                    let short_label = short_label_for_recognizer(&s);
                    out.push(RecognizerInfoDto {
                        name: s,
                        short_label,
                    });
                }
            }
        }
        out
    }

    pub fn recognize_strokes(
        strokes: &[Vec<InkStrokePointDto>],
        preferred_recognizer: Option<&str>,
    ) -> Result<RecognitionResultDto, String> {
        ensure_com_mta();
        if strokes.is_empty() {
            return Ok(RecognitionResultDto {
                candidates: Vec::new(),
                recognizer_name: preferred_recognizer.unwrap_or_default().to_string(),
            });
        }

        let container =
            InkRecognizerContainer::new().map_err(|e| format!("InkRecognizerContainer: {e}"))?;
        let recognizers = container
            .GetRecognizers()
            .map_err(|e| format!("GetRecognizers: {e}"))?;
        let rec_count = recognizers.Size().unwrap_or(0);
        if rec_count == 0 {
            return Err("No Windows handwriting recognizers installed".into());
        }

        let mut active_name = String::new();
        let preferred = preferred_recognizer.unwrap_or("").trim();
        let mut chosen = None;

        if !preferred.is_empty() {
            for i in 0..rec_count {
                if let Ok(rec) = recognizers.GetAt(i) {
                    if let Ok(n) = rec.Name() {
                        let s = n.to_string_lossy();
                        if s == preferred {
                            active_name = s;
                            chosen = Some(rec);
                            break;
                        }
                    }
                }
            }
        }
        if chosen.is_none() {
            // Fallback to Simplified Chinese or first installed recognizer
            for i in 0..rec_count {
                if let Ok(rec) = recognizers.GetAt(i) {
                    if let Ok(n) = rec.Name() {
                        let s = n.to_string_lossy();
                        if s.contains("中文") {
                            active_name = s;
                            chosen = Some(rec);
                            break;
                        }
                    }
                }
            }
        }
        if chosen.is_none() {
            if let Ok(rec) = recognizers.GetAt(0) {
                active_name = rec.Name().map(|n| n.to_string_lossy()).unwrap_or_default();
                chosen = Some(rec);
            }
        }

        if let Some(rec) = chosen {
            let _ = container.SetDefaultRecognizer(&rec);
        }

        let stroke_container =
            InkStrokeContainer::new().map_err(|e| format!("InkStrokeContainer: {e}"))?;
        let stroke_builder =
            InkStrokeBuilder::new().map_err(|e| format!("InkStrokeBuilder: {e}"))?;

        let mut added = 0usize;
        for raw_stroke in strokes {
            if raw_stroke.is_empty() {
                continue;
            }
            let mut pts: Vec<Point> = raw_stroke
                .iter()
                .map(|p| Point { X: p.x, Y: p.y })
                .collect();
            // Ensure single-dot taps (e.g. periods / Chinese dot strokes) form a valid stroke
            if pts.len() == 1 {
                let p0 = pts[0];
                pts.push(Point {
                    X: p0.X + 0.5,
                    Y: p0.Y + 0.5,
                });
            }
            let iterable: IIterable<Point> = PointIterable { points: pts }.into();
            if let Ok(ink_stroke) = stroke_builder.CreateStroke(&iterable) {
                let _ = stroke_container.AddStroke(&ink_stroke);
                added += 1;
            }
        }

        if added == 0 {
            return Ok(RecognitionResultDto {
                candidates: Vec::new(),
                recognizer_name: active_name,
            });
        }

        let async_op = container
            .RecognizeAsync(&stroke_container, InkRecognitionTarget::All)
            .map_err(|e| format!("RecognizeAsync: {e}"))?;
        let results = async_op
            .get()
            .map_err(|e| format!("RecognizeAsync.get: {e}"))?;

        let seg_count = results.Size().unwrap_or(0);
        let mut segments: Vec<Vec<String>> = Vec::with_capacity(seg_count as usize);
        for i in 0..seg_count {
            if let Ok(res) = results.GetAt(i) {
                if let Ok(cands) = res.GetTextCandidates() {
                    let cand_count = cands.Size().unwrap_or(0);
                    let mut seg_vec = Vec::with_capacity(cand_count as usize);
                    for j in 0..cand_count {
                        if let Ok(text) = cands.GetAt(j) {
                            let s = text.to_string_lossy();
                            if !s.is_empty() {
                                seg_vec.push(s);
                            }
                        }
                    }
                    if !seg_vec.is_empty() {
                        segments.push(seg_vec);
                    }
                }
            }
        }

        let candidates = assemble_line_candidates(&segments, 6);
        Ok(RecognitionResultDto {
            candidates,
            recognizer_name: active_name,
        })
    }

    /// Safety net: if WebView2 ever briefly stole foreground activation during a click/tap,
    /// restore foreground to the original target input window before injecting text.
    fn restore_target_focus_if_needed(target_hwnd: isize, pad_hwnd: isize) {
        if target_hwnd == 0 {
            return;
        }
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0 as isize == pad_hwnd && target_hwnd != pad_hwnd {
                let _ = SetForegroundWindow(HWND(target_hwnd as *mut _));
                std::thread::sleep(Duration::from_millis(18));
            }
        }
    }

    pub fn inject_unicode_text(text: &str, target_hwnd: isize, pad_hwnd: isize) {
        if text.is_empty() {
            return;
        }
        restore_target_focus_if_needed(target_hwnd, pad_hwnd);

        let mut inputs: Vec<INPUT> = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE,
                        ..Default::default()
                    },
                },
            });
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            });
        }
        if !inputs.is_empty() {
            unsafe {
                let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
            }
        }
    }

    pub fn inject_backspaces(count: usize, target_hwnd: isize, pad_hwnd: isize) {
        if count == 0 {
            return;
        }
        restore_target_focus_if_needed(target_hwnd, pad_hwnd);

        let mut inputs: Vec<INPUT> = Vec::with_capacity(count * 2);
        for _ in 0..count {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0x08), // VK_BACK
                        ..Default::default()
                    },
                },
            });
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0x08),
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            });
        }
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }

    pub fn inject_vk_tap(vk: u16, target_hwnd: isize, pad_hwnd: isize) {
        restore_target_focus_if_needed(target_hwnd, pad_hwnd);
        let inputs = [
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(vk),
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(vk),
                        dwFlags: KEYEVENTF_KEYUP,
                        ..Default::default()
                    },
                },
            },
        ];
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(not(windows))]
mod win_imp {
    use super::{InkStrokePointDto, RecognitionResultDto, RecognizerInfoDto};

    pub fn list_recognizers() -> Vec<RecognizerInfoDto> {
        Vec::new()
    }

    pub fn recognize_strokes(
        _strokes: &[Vec<InkStrokePointDto>],
        _preferred_recognizer: Option<&str>,
    ) -> Result<RecognitionResultDto, String> {
        Err("Windows Ink recognizer is only available on Windows".into())
    }

    pub fn inject_unicode_text(_text: &str, _target_hwnd: isize, _pad_hwnd: isize) {}
    pub fn inject_backspaces(_count: usize, _target_hwnd: isize, _pad_hwnd: isize) {}
    pub fn inject_vk_tap(_vk: u16, _target_hwnd: isize, _pad_hwnd: isize) {}
}

pub use win_imp::{
    inject_backspaces, inject_unicode_text, inject_vk_tap, list_recognizers, recognize_strokes,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assembles_chinese_and_english_line_candidates() {
        let zh = vec![
            vec!["你好".into(), "妳好".into()],
            vec!["世界".into(), "世纪".into()],
        ];
        let zh_out = assemble_line_candidates(&zh, 6);
        assert_eq!(zh_out[0], "你好世界");
        assert!(zh_out.contains(&"你好世纪".to_string()));
        assert!(zh_out.contains(&"妳好世界".to_string()));

        let en = vec![
            vec!["hello".into(), "helo".into()],
            vec!["world".into(), "would".into()],
        ];
        let en_out = assemble_line_candidates(&en, 6);
        assert_eq!(en_out[0], "hello world");
        assert!(en_out.contains(&"hello would".to_string()));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "Requires Windows Desktop Ink handwriting recognizer (crashes on headless Windows Server CI)"]
    fn windows_native_ink_recognizer_recognizes_horizontal_stroke() {
        let recs = list_recognizers();
        if recs.is_empty() {
            return;
        }
        let default_rec = choose_default_recognizer(&recs);
        // Horizontal line stroke ("一" in Chinese / "-" in English)
        let stroke: Vec<InkStrokePointDto> = (0..12)
            .map(|i| InkStrokePointDto {
                x: 40.0 + i as f32 * 12.0,
                y: 80.0,
            })
            .collect();
        let res = recognize_strokes(&[stroke], Some(&default_rec))
            .expect("Windows native InkRecognizer should recognize stroke");
        assert!(
            !res.candidates.is_empty(),
            "expected non-empty handwriting candidates from {}",
            res.recognizer_name
        );
    }
}
