//! The menu that Windows and other programs make for some files (7-Zip, editors, cloud
//! drives). It runs in a process of its own: their code is loaded in it, not in Ferret.

use std::io::{self, BufRead, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_NORMAL, CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu, IContextMenu2, ILFree, IShellFolder, SEE_MASK_UNICODE,
    SHBindToObject, SHBindToParent, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreatePopupMenu, DestroyMenu, DispatchMessageW, EnumWindows, GetMenuItemCount,
    GetMenuItemInfoW, GetWindowThreadProcessId, HMENU, IsWindowVisible, MENUITEMINFOW, MFS_DISABLED, MFT_SEPARATOR,
    MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, MSG, PM_REMOVE, PeekMessageW, SW_SHOWNORMAL,
    TranslateMessage, WM_INITMENUPOPUP,
};
use windows::core::{BOOL, Interface, PCSTR, PCWSTR, PSTR};

use crate::menu_wire::{Answer, Item, Order, Question};

/// The ids of the entries start here.
const FIRST: u32 = 1;
const LAST: u32 = 0x7FFF;
/// Menus at the side of menus at the side: no program goes further.
const DEEPEST: u8 = 3;

/// Lets the process that holds the menu put its windows in front. Only whoever is in front
/// can give that.
pub fn allow_foreground(process: u32) {
    // SAFETY: it takes a number and does nothing if there is no such process.
    let _ = unsafe { AllowSetForegroundWindow(process) };
}

/// Answers on `out` the question read from the input, runs what is then asked, and returns
/// when what it opened is closed, or when Ferret goes away.
pub fn serve(input: impl BufRead + Send + 'static, mut out: impl Write) -> io::Result<()> {
    let (lines, asked) = mpsc::channel();
    // Read aside: this thread must go on answering the messages of Windows.
    std::thread::spawn(move || {
        for line in input.lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let Ok(line) = asked.recv() else {
        return Ok(());
    };
    let question: Question = serde_json::from_str(&line)?;
    let menu = Menu::of(&question);
    let answer = match &menu {
        Ok(menu) => Answer::Items(menu.items(menu.handle, 0)),
        Err(e) => Answer::Failed(e.to_string()),
    };
    writeln!(out, "{}", serde_json::to_string(&answer)?)?;
    out.flush()?;
    let Ok(menu) = menu else {
        return Ok(());
    };
    loop {
        pump();
        match asked.recv_timeout(Duration::from_millis(20)) {
            Ok(line) => {
                let order: Order = serde_json::from_str(&line)?;
                menu.run(order.run)?;
                stay_while_it_shows();
                return Ok(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

struct Menu {
    context: IContextMenu,
    handle: HMENU,
    /// Where an entry is run: the folder of what the menu is about.
    folder: Vec<u16>,
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and is not used after this.
        let _ = unsafe { DestroyMenu(self.handle) };
    }
}

/// The path as Windows reads it, ending in zero.
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// An item of the shell, freed when dropped.
struct Id(*mut ITEMIDLIST);

impl Id {
    fn of(path: &Path) -> windows::core::Result<Self> {
        let name = wide(path);
        let mut id = std::ptr::null_mut();
        // SAFETY: `name` ends in zero and lives over the call, which writes one pointer.
        unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &raw mut id, 0, None)? };
        Ok(Self(id))
    }
}

impl Drop for Id {
    fn drop(&mut self) {
        // SAFETY: it was made by the shell for us and nothing keeps it.
        unsafe { ILFree(Some(self.0)) };
    }
}

impl Menu {
    fn of(question: &Question) -> windows::core::Result<Self> {
        // SAFETY: once, in the thread that uses the shell until the process ends.
        unsafe { OleInitialize(None)? };
        let context = match question.paths.first() {
            Some(folder) if question.background => Self::of_background(folder)?,
            _ => Self::of_files(&question.paths)?,
        };
        // SAFETY: a new menu, destroyed when `Self` is dropped.
        let handle = unsafe { CreatePopupMenu()? };
        let folder = question.paths.first().and_then(|first| {
            if question.background {
                Some(first.as_path())
            } else {
                first.parent()
            }
        });
        let folder = folder.map_or_else(Vec::new, wide);
        let menu = Self {
            context,
            handle,
            folder,
        };
        // SAFETY: the menu is empty and ours.
        unsafe {
            menu.context
                .QueryContextMenu(menu.handle, 0, FIRST, LAST, CMF_NORMAL)
                .ok()?;
        }
        Ok(menu)
    }

    /// That of the empty space of a folder: "New" and what is added to folders.
    fn of_background(path: &Path) -> windows::core::Result<IContextMenu> {
        let id = Id::of(path)?;
        // SAFETY: a whole item, that lives over both calls.
        let folder: IShellFolder = unsafe { SHBindToObject(None, id.0, None)? };
        // SAFETY: no window owns what it shows.
        unsafe { folder.CreateViewObject(Default::default()) }
    }

    fn of_files(paths: &[PathBuf]) -> windows::core::Result<IContextMenu> {
        let ids: Vec<Id> = paths.iter().map(|p| Id::of(p)).collect::<Result<_, _>>()?;
        let mut folder: Option<IShellFolder> = None;
        let mut children: Vec<*const ITEMIDLIST> = Vec::with_capacity(ids.len());
        for id in &ids {
            let mut child = std::ptr::null_mut();
            // SAFETY: `id` is a whole item; `child` points inside it, and `ids` outlives its use.
            let parent: IShellFolder = unsafe { SHBindToParent(id.0, Some(&raw mut child))? };
            folder.get_or_insert(parent);
            children.push(child.cast_const());
        }
        let folder = folder.ok_or_else(windows::core::Error::empty)?;
        // SAFETY: the children are of this folder and live until the end of this function.
        unsafe { folder.GetUIObjectOf(Default::default(), &children, None) }
    }

    fn items(&self, handle: HMENU, depth: u8) -> Vec<Item> {
        // SAFETY: a menu of this process.
        let count = unsafe { GetMenuItemCount(Some(handle)) };
        let count = u32::try_from(count).unwrap_or(0);
        (0..count).filter_map(|at| self.item(handle, at, depth)).collect()
    }

    fn item(&self, handle: HMENU, at: u32, depth: u8) -> Option<Item> {
        let mut text = [0u16; 260];
        let mut info = MENUITEMINFOW {
            cbSize: u32::try_from(size_of::<MENUITEMINFOW>()).ok()?,
            fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
            dwTypeData: windows::core::PWSTR(text.as_mut_ptr()),
            cch: 259,
            ..Default::default()
        };
        // SAFETY: `info` says how long `text` is, and both live over the call.
        unsafe { GetMenuItemInfoW(handle, at, true, &raw mut info).ok()? };
        if info.fType.contains(MFT_SEPARATOR) {
            return Some(Item {
                line: true,
                ..Item::default()
            });
        }
        let length = text.iter().position(|c| *c == 0).unwrap_or(0);
        let children = if info.hSubMenu.is_invalid() || depth >= DEEPEST {
            Vec::new()
        } else {
            self.fill(info.hSubMenu, at);
            self.items(info.hSubMenu, depth + 1)
        };
        Some(Item {
            id: info.wID,
            label: String::from_utf16_lossy(text.get(..length)?),
            verb: self.verb(info.wID),
            enabled: !info.fState.contains(MFS_DISABLED),
            line: false,
            children,
        })
    }

    /// Many menus at the side are only filled when they are about to be shown.
    fn fill(&self, handle: HMENU, at: u32) {
        if let Ok(more) = self.context.cast::<IContextMenu2>() {
            let wparam = WPARAM(handle.0 as usize);
            let lparam = LPARAM(isize::try_from(at).unwrap_or(0));
            // SAFETY: what Windows sends when that menu opens, with the menu it is about.
            let _ = unsafe { more.HandleMenuMsg(WM_INITMENUPOPUP, wparam, lparam) };
        }
    }

    fn verb(&self, id: u32) -> String {
        if !(FIRST..=LAST).contains(&id) {
            return String::new();
        }
        let mut name = [0u16; 128];
        // SAFETY: asked for wide letters, it writes at most the 127 that are said.
        let told = unsafe {
            self.context.GetCommandString(
                (id - FIRST) as usize,
                GCS_VERBW,
                None,
                PSTR(name.as_mut_ptr().cast()),
                127,
            )
        };
        if told.is_err() {
            return String::new();
        }
        let length = name.iter().position(|c| *c == 0).unwrap_or(0);
        name.get(..length).map(String::from_utf16_lossy).unwrap_or_default()
    }

    fn run(&self, id: u32) -> windows::core::Result<()> {
        if !(FIRST..=LAST).contains(&id) {
            return Ok(());
        }
        // A number in place of a name, as Windows wants it.
        let verb = (id - FIRST) as usize;
        let mut order = CMINVOKECOMMANDINFOEX {
            cbSize: u32::try_from(size_of::<CMINVOKECOMMANDINFOEX>()).unwrap_or(0),
            lpVerb: PCSTR(verb as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // Without it, what is added to the empty space of a folder is not run.
        if !self.folder.is_empty() {
            order.fMask = SEE_MASK_UNICODE;
            order.lpVerbW = PCWSTR(verb as *const u16);
            order.lpDirectoryW = PCWSTR(self.folder.as_ptr());
        }
        // SAFETY: the structure says its size, and it and `folder` live over the call.
        unsafe { self.context.InvokeCommand((&raw const order).cast()) }
    }
}

fn pump() {
    let mut message = MSG::default();
    // SAFETY: the messages of this thread, into a structure of ours.
    unsafe {
        while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// Some programs open their window inside this process: it must live while one is in sight.
fn stay_while_it_shows() {
    let mut last = Instant::now();
    while last.elapsed() < Duration::from_secs(3) {
        pump();
        if shows_a_window() {
            last = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn shows_a_window() -> bool {
    unsafe extern "system" fn look(window: windows::Win32::Foundation::HWND, found: LPARAM) -> BOOL {
        let mut owner = 0;
        // SAFETY: Windows gives a window; `found` is the flag that the caller passed.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut owner));
            if owner == std::process::id() && IsWindowVisible(window).as_bool() {
                *(found.0 as *mut bool) = true;
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut found = false;
    // SAFETY: `found` lives over the call, which is the only one that uses the pointer.
    let _ = unsafe { EnumWindows(Some(look), LPARAM((&raw mut found) as isize)) };
    found
}
