//! Background runs: the editor opens without taking focus, keeps its settings and recovery
//! copies apart from the user's, can move its window to another Windows virtual desktop,
//! and can save a picture of its own window and close.
//!
//! `motif-editor --background [--desktop N] [--space анимация] [--size 1600x1000]
//!  [--shot окно.png] [--wait 3] сцена.msc`

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::workspace::Workspace;

/// What the command line asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Launch {
    pub path: Option<PathBuf>,
    pub link: Option<u16>,
    /// Open without focus, with settings and recovery copies of its own.
    pub background: bool,
    /// The virtual desktop to put the window on, counted from 1.
    pub desktop: Option<usize>,
    pub space: Option<Workspace>,
    pub size: Option<[f32; 2]>,
    /// Save a picture of the window here, then close.
    pub shot: Option<PathBuf>,
    /// Seconds to wait before the picture.
    pub wait: f64,
}

pub(crate) fn parse(args: impl Iterator<Item = String>, link_env: Option<String>) -> Result<Launch, String> {
    let mut l = Launch { link: link_env.and_then(|p| p.parse().ok()), wait: 2.0, ..Default::default() };
    let mut args = args.peekable();
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name}: нужно значение"));
        match a.as_str() {
            "--link" => l.link = Some(l.link.unwrap_or(motif_link::DEFAULT_PORT)),
            "--background" => l.background = true,
            "--desktop" => {
                let v = value("--desktop")?;
                l.desktop = Some(v.parse().ok().filter(|n| *n >= 1).ok_or_else(|| format!("--desktop {v}: нужен номер стола от 1"))?);
            }
            "--space" => {
                let v = value("--space")?;
                l.space = Some(space(&v).ok_or_else(|| format!("--space {v}: рисование, настройка или анимация"))?);
            }
            "--size" => {
                let v = value("--size")?;
                l.size = Some(size(&v).ok_or_else(|| format!("--size {v}: нужно ШxВ, например 1600x1000"))?);
            }
            "--shot" => l.shot = Some(PathBuf::from(value("--shot")?)),
            "--wait" => {
                let v = value("--wait")?;
                l.wait = v.parse().ok().filter(|s: &f64| s.is_finite() && *s >= 0.0).ok_or_else(|| format!("--wait {v}: нужны секунды"))?;
            }
            _ => {
                if let Some(port) = a.strip_prefix("--link=") {
                    l.link = port.parse().ok().or(Some(motif_link::DEFAULT_PORT));
                } else if a.starts_with("--") {
                    return Err(format!("{a}: неизвестный ключ"));
                } else if l.path.is_none() {
                    l.path = Some(PathBuf::from(a));
                }
            }
        }
    }
    Ok(l)
}

fn space(v: &str) -> Option<Workspace> {
    match v.to_lowercase().as_str() {
        "drawing" | "рисование" => Some(Workspace::Drawing),
        "setup" | "настройка" => Some(Workspace::Setup),
        "animate" | "анимация" => Some(Workspace::Animate),
        _ => None,
    }
}

fn size(v: &str) -> Option<[f32; 2]> {
    let (w, h) = v.split_once(['x', 'х', 'X'])?;
    let (w, h): (f32, f32) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w.is_finite() && h.is_finite() && w >= 300.0 && h >= 200.0 && w <= 8000.0 && h <= 8000.0).then_some([w, h])
}

/// Where a background run keeps its settings and recovery copies: a folder of its own,
/// so it never offers or overwrites the user's documents and layout.
pub(crate) fn state_dir() -> PathBuf {
    std::env::temp_dir().join(format!("motif-background-{}", std::process::id()))
}

/// The run in progress: the window move and the picture.
pub(crate) struct Run {
    launch: Launch,
    started: std::time::Instant,
    moved: bool,
    move_tries: u32,
    asked: bool,
    done: Arc<Mutex<Option<Result<(), String>>>>,
    pub notes: Vec<String>,
}

impl Run {
    pub fn new(launch: Launch) -> Self {
        let moved = !launch.background && launch.desktop.is_none();
        Self { launch, started: std::time::Instant::now(), moved, move_tries: 0, asked: false, done: Arc::default(), notes: Vec::new() }
    }

    pub fn space(&self) -> Option<Workspace> {
        self.launch.space
    }

    /// Called every frame. Returns true when the editor should close now.
    pub fn frame(&mut self, ctx: &egui::Context, frame: &eframe::Frame, status: &str) -> bool {
        if !self.moved {
            self.move_tries += 1;
            match move_window(frame, self.launch.desktop) {
                Ok(Some(note)) => {
                    self.notes.push(note);
                    self.moved = true;
                }
                Ok(None) => {}
                Err(e) if self.move_tries > 30 => {
                    self.notes.push(format!("Окно не перенесено на другой стол: {e}"));
                    self.moved = true;
                }
                Err(_) => {}
            }
        }
        let Some(shot) = self.launch.shot.clone() else {
            return false;
        };
        if let Some(result) = self.done.lock().ok().and_then(|mut d| d.take()) {
            let mut report = String::new();
            match result {
                Ok(()) => report.push_str(&format!("снимок: {}\n", shot.display())),
                Err(e) => report.push_str(&format!("ошибка снимка: {e}\n")),
            }
            report.push_str(&format!("строка состояния: {status}\n"));
            for n in &self.notes {
                report.push_str(n);
                report.push('\n');
            }
            let _ = std::fs::write(shot.with_extension("txt"), report);
            return true;
        }
        if !self.asked && self.moved && self.started.elapsed().as_secs_f64() >= self.launch.wait {
            self.asked = true;
            let (done, path) = (self.done.clone(), shot);
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
                let result = save_png(&image, &path);
                if let Ok(mut d) = done.lock() {
                    *d = Some(result);
                }
            })));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        false
    }
}

fn save_png(image: &egui::ColorImage, path: &std::path::Path) -> Result<(), String> {
    let [w, h] = image.size;
    let data: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    let size = tiny_skia::IntSize::from_wh(w as u32, h as u32).ok_or("пустое окно")?;
    let pixmap = tiny_skia::Pixmap::from_vec(data, size).ok_or("неверный размер кадра")?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    pixmap.save_png(path).map_err(|e| e.to_string())
}

/// Puts the window on desktop `n` (from 1), or on the first desktop that is not the current
/// one. `Ok(None)` means the window is not ready yet: try again next frame.
#[cfg(windows)]
fn move_window(frame: &eframe::Frame, n: Option<usize>) -> Result<Option<String>, String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};

    let handle = frame.window_handle().map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return Err("не окно Windows".into());
    };
    let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
    let (desktops, current) = desktops()?;
    let target = match n {
        Some(n) => *desktops.get(n - 1).ok_or_else(|| format!("стола {n} нет, всего столов: {}", desktops.len()))?,
        None => match desktops.iter().copied().find(|d| Some(*d) != current) {
            Some(d) => d,
            None => return Ok(Some("Другого рабочего стола нет: окно осталось на этом, без фокуса".into())),
        },
    };
    // SAFETY: plain COM calls on the window this process owns; winit already initialized COM
    // on this thread.
    unsafe {
        let manager: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        if manager.GetWindowDesktopId(hwnd).map_err(|e| e.to_string())? == target {
            return Ok(Some(format!("Окно на столе {}", index_of(&desktops, target))));
        }
        manager.MoveWindowToDesktop(hwnd, &target).map_err(|e| e.to_string())?;
        if manager.GetWindowDesktopId(hwnd).map_err(|e| e.to_string())? != target {
            return Ok(None);
        }
    }
    Ok(Some(format!("Окно перенесено на стол {}", index_of(&desktops, target))))
}

#[cfg(windows)]
fn index_of(desktops: &[windows::core::GUID], d: windows::core::GUID) -> usize {
    desktops.iter().position(|x| *x == d).map_or(0, |i| i + 1)
}

/// The virtual desktops in order and the current one, as Explorer records them.
#[cfg(windows)]
fn desktops() -> Result<(Vec<windows::core::GUID>, Option<windows::core::GUID>), String> {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";
    let ids = registry_binary(key, "VirtualDesktopIDs").ok_or("Windows не сообщает рабочие столы")?;
    let desktops: Vec<_> = ids.as_chunks::<16>().0.iter().map(|c| guid(c)).collect();
    let current = registry_binary(key, "CurrentVirtualDesktop").filter(|b| b.len() == 16).map(|b| guid(&b));
    Ok((desktops, current))
}

#[cfg(windows)]
fn guid(b: &[u8]) -> windows::core::GUID {
    let mut d4 = [0u8; 8];
    d4.copy_from_slice(&b[8..16]);
    windows::core::GUID {
        data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        data2: u16::from_le_bytes([b[4], b[5]]),
        data3: u16::from_le_bytes([b[6], b[7]]),
        data4: d4,
    }
}

#[cfg(windows)]
fn registry_binary(key: &str, value: &str) -> Option<Vec<u8>> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    use windows::core::HSTRING;
    let (key, value) = (HSTRING::from(key), HSTRING::from(value));
    let mut len = 0u32;
    // SAFETY: the first call asks only for the size, the second writes into a buffer of it.
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &key, &value, RRF_RT_REG_BINARY, None, None, Some(&mut len)).ok().ok()?;
        let mut buf = vec![0u8; len as usize];
        RegGetValueW(HKEY_CURRENT_USER, &key, &value, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)).ok().ok()?;
        buf.truncate(len as usize);
        Some(buf)
    }
}

#[cfg(not(windows))]
fn move_window(_: &eframe::Frame, n: Option<usize>) -> Result<Option<String>, String> {
    Ok(Some(match n {
        Some(_) => "Перенос на другой стол есть только в Windows".into(),
        None => "Окно открыто без фокуса".into(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> impl Iterator<Item = String> {
        s.split_whitespace().map(String::from).collect::<Vec<_>>().into_iter()
    }

    #[test]
    fn plain_launch_keeps_path_and_link() {
        let l = parse(args("--link=9000 a.msc b.msc"), None).unwrap();
        assert_eq!(l.path, Some(PathBuf::from("a.msc")));
        assert_eq!(l.link, Some(9000));
        assert!(!l.background && l.shot.is_none());
        assert_eq!(parse(args("a.msc"), Some("7000".into())).unwrap().link, Some(7000));
        assert_eq!(parse(args("--link"), None).unwrap().link, Some(motif_link::DEFAULT_PORT));
    }

    #[test]
    fn background_keys() {
        let l = parse(args("--background --desktop 2 --space анимация --size 1600х1000 --shot o.png --wait 0.5 s.msc"), None).unwrap();
        assert!(l.background);
        assert_eq!(l.desktop, Some(2));
        assert_eq!(l.space, Some(Workspace::Animate));
        assert_eq!(l.size, Some([1600.0, 1000.0]));
        assert_eq!(l.shot, Some(PathBuf::from("o.png")));
        assert_eq!(l.wait, 0.5);
        assert_eq!(l.path, Some(PathBuf::from("s.msc")));
        assert_eq!(parse(args("--space Setup"), None).unwrap().space, Some(Workspace::Setup));
    }

    #[test]
    fn bad_keys_are_named() {
        for bad in ["--desktop 0", "--desktop x", "--space кухня", "--size 10x10", "--size NaNx5", "--wait -1", "--wait inf", "--shot", "--frobnicate"] {
            let e = parse(args(bad), None).unwrap_err();
            assert!(e.starts_with(bad.split_whitespace().next().unwrap()), "{bad}: {e}");
        }
    }

    #[test]
    fn png_of_a_frame() {
        let dir = std::env::temp_dir().join(format!("motif-bg-test-{}", std::process::id()));
        let path = dir.join("shot.png");
        let image = egui::ColorImage::new([4, 3], vec![egui::Color32::from_rgb(10, 20, 30); 12]);
        save_png(&image, &path).unwrap();
        let back = tiny_skia::Pixmap::load_png(&path).unwrap();
        assert_eq!((back.width(), back.height()), (4, 3));
        assert_eq!(back.pixel(1, 1).unwrap().red(), 10);
        let _ = std::fs::remove_dir_all(dir);
    }
}
