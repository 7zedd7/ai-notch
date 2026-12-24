//! Puts the notch on a Windows PC and takes it away again, for this user only and without an administrator: the program
//! itself does both. A double click on a downloaded `ai-notch.exe` asks whether to install it, the installed one starts
//! the notch.
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, DETACHED_PROCESS};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::Shell::{FOLDERID_Programs, SHGetKnownFolderPath};
use windows_sys::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK, LoadIconW};
use windows_sys::core::{BOOL, GUID, HRESULT, IUnknown_Vtbl, PCWSTR};
use windows_sys::w;

use crate::{config, daemon, install};

#[derive(clap::Args)]
pub struct InstallArgs {
    /// Ask and show nothing.
    #[arg(long)]
    quiet: bool,
    /// Do not start it at login.
    #[arg(long)]
    no_login: bool,
}

#[derive(clap::Args)]
pub struct UninstallArgs {
    /// Ask and show nothing.
    #[arg(long)]
    quiet: bool,
    /// Also delete the settings, and pets.
    #[arg(long)]
    settings: bool,
}

const NAME: PCWSTR = w!("AI Notch");
/// Where Settings > Apps finds what is installed.
const LISTED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\AI Notch");
const LOGIN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Task Manager's page for these; it leaves the first one alone.
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
/// The Linux systems inside of Windows.
const WSL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Lxss");

fn text(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

/// What a double click does, the Start menu, and Windows at login.
pub fn open() -> ExitCode {
    let here = install::home().is_ok_and(|home| {
        let real = |path: PathBuf| path.canonicalize().ok();
        real(install::installed(&home)).is_some_and(|place| std::env::current_exe().ok().and_then(real) == Some(place))
    });
    if !here {
        return install(InstallArgs { quiet: false, no_login: false });
    }
    // one that runs already opens its drawer
    if daemon::open_running() {
        return ExitCode::SUCCESS;
    }
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => failed("AI Notch did not start", &e, false),
    }
}

/// Starts the installed notch, on its own: closing the terminal it was started from must not close it.
fn start() -> Result<(), String> {
    let bin = install::installed(&install::home()?);
    let mut notch = Command::new(&bin);
    // what it says about itself, for when something goes wrong
    let log = || File::options().append(true).create(true).open(bin.with_file_name("log.txt")).map_or_else(|_| Stdio::null(), Stdio::from);
    let _ = File::create(bin.with_file_name("log.txt"));
    notch.arg("daemon").creation_flags(DETACHED_PROCESS).stdin(Stdio::null()).stdout(log()).stderr(log());
    notch.spawn().map(drop).map_err(|e| format!("{}: {e}", bin.display()))
}

pub fn install(args: InstallArgs) -> ExitCode {
    let Ok(home) = install::home() else { return failed("AI Notch was not installed", "USERPROFILE is not set", args.quiet) };
    let place = install::installed(&home);
    let (again, linux) = (place.exists(), distros());
    let mut login = if again { starts_at_login() } else { !args.no_login };
    if !args.quiet {
        let inside = if linux.is_empty() { String::new() } else { format!(" It also connects the agents in {} (WSL).", linux.join(", ")) };
        let about = format!(
            "A small notch on the edge of your screen that shows what Claude, ChatGPT / Codex, Grok Build and Antigravity are doing.\n\n\
             It is installed only for you, and connects the agents you have by adding its hooks to their settings (each file is backed up first).{inside}"
        );
        let title = if again { "Update AI Notch?" } else { "Install AI Notch?" };
        let Some(ticked) = ask(title, &about, if again { "Update" } else { "Install" }, Some(("Start AI Notch when I sign in", login))) else {
            return ExitCode::SUCCESS;
        };
        login = ticked;
    }
    let done = move_in(&place).and_then(|()| {
        list(&place)?;
        shortcut(&place)?;
        start_at_login(login)
    });
    if let Err(e) = done {
        return failed("AI Notch was not installed", &e, args.quiet);
    }
    // a hook file we can't update (e.g. invalid JSON) must not keep the notch from starting
    let mut wrong: Vec<String> = install::connect(&home, &place, false, false).err().into_iter().collect();
    wrong.extend(start().err());
    for name in &linux {
        wrong.extend(in_wsl(name, &place).and_then(|(home, bin)| install::connect(&home, &bin, false, true)).err());
    }
    let agents = install::agents(&home);
    let found = if agents.is_empty() { "No agent is installed yet. ".into() } else { format!("Connected: {}. ", agents.join(", ")) };
    let mut says = format!("{found}An agent that you install later is connected by itself.\n\nRestart the agents that are open now. Right-click the notch for its settings.");
    if agents.contains(&"ChatGPT / Codex") {
        says += "\n\nCodex will ask you once whether to trust the notch's hook: say yes to see here when it needs your OK.";
    }
    if !wrong.is_empty() {
        says += &format!("\n\nThis did not work:\n{}", wrong.join("\n"));
    }
    println!("{says}");
    if !args.quiet {
        tell("AI Notch is ready", &says);
    }
    ExitCode::SUCCESS
}

pub fn uninstall(args: UninstallArgs) -> ExitCode {
    let Ok(home) = install::home() else { return failed("AI Notch was not removed", "USERPROFILE is not set", args.quiet) };
    let mut settings = args.settings;
    if !args.quiet {
        let about = "It closes the notch, takes its hooks out of the settings of your agents, and deletes the program.";
        let Some(ticked) = ask("Remove AI Notch?", about, "Remove", Some(("Also delete my settings and pets", false))) else {
            return ExitCode::SUCCESS;
        };
        settings = ticked;
    }
    let place = install::installed(&home);
    daemon::close_running();
    let mut wrong = install::disconnect(&home);
    for name in distros() {
        match in_wsl(&name, &place) {
            Ok((home, _)) => wrong.extend(install::disconnect(&home)),
            Err(e) => wrong.push(e),
        }
    }
    wrong.extend(start_at_login(false).err());
    if let Some(link) = link() {
        let _ = std::fs::remove_file(link);
    }
    // SAFETY: the text ends with a zero.
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, LISTED) };
    if let Some(folder) = config::folder().filter(|_| settings) {
        let _ = std::fs::remove_dir_all(folder);
    }
    if !args.quiet {
        let says = if wrong.is_empty() { "Its hooks are out of the settings of your agents. Restart the agents that are open now.".into() } else { format!("This did not work:\n{}", wrong.join("\n")) };
        tell("AI Notch is removed", &says);
    }
    if let Err(e) = delete(&place) {
        return failed("The program is still there", &e, args.quiet);
    }
    if wrong.is_empty() {
        return ExitCode::SUCCESS;
    }
    wrong.iter().for_each(|e| eprintln!("ai-notch: {e}"));
    ExitCode::FAILURE
}

/// Deletes the program that runs right now: Windows allows that only when it has ended, so another one has to wait for it.
fn delete(place: &Path) -> Result<(), String> {
    let folder = place.parent().and_then(|dir| Some((dir.parent()?, dir.file_name()?.to_str()?)));
    // the names in the command are ours, never one of the user's
    let Some((above, "ai-notch")) = folder else { return Ok(()) };
    let line = r#"/d /c "for /l %i in (1,1,20) do if exist ai-notch\ai-notch.exe (del /f /q ai-notch\ai-notch.exe ai-notch\ai-notch.old ai-notch\log.txt >nul 2>&1 & ping -n 2 127.0.0.1 >nul)" & rd ai-notch"#;
    let mut cmd = Command::new("cmd.exe");
    cmd.raw_arg(line).current_dir(above).creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map(drop).map_err(|e| e.to_string())
}

/// Copies this program to `target`, unless that is what is there. Hooks must not break when a download is tidied away.
fn move_in(target: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("cannot copy the notch to {}: {e}", target.display());
    let new = std::env::current_exe().and_then(std::fs::read).map_err(failed)?;
    daemon::close_running();
    if std::fs::read(target).is_ok_and(|old| old == new) {
        return Ok(());
    }
    std::fs::create_dir_all(target.parent().unwrap()).map_err(failed)?;
    // a hook may be running it right now: Windows lets that be renamed, but not written
    let old = target.with_extension("old");
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::rename(target, &old);
    std::fs::write(target, new).map_err(|e| {
        let _ = std::fs::rename(&old, target);
        failed(e)
    })?;
    let _ = std::fs::remove_file(&old);
    Ok(())
}

fn good(failed: u32) -> Result<(), String> {
    if failed == 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(failed as i32).to_string()) }
}

/// A key of this user's part of the registry, open for as long as this is there.
struct Key(HKEY);

impl Key {
    fn new(name: PCWSTR) -> Result<Key, String> {
        let mut key = null_mut();
        // SAFETY: `name` ends with a zero.
        good(unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, name, 0, null(), 0, KEY_WRITE | KEY_READ, null(), &mut key, null_mut()) })?;
        Ok(Key(key))
    }

    fn set(&self, name: PCWSTR, value: &str) -> Result<(), String> {
        let value = text(value);
        // SAFETY: `value` is as long as we say, and ends with a zero.
        good(unsafe { RegSetValueExW(self.0, name, 0, REG_SZ, value.as_ptr().cast(), value.len() as u32 * 2) })
    }

    fn set_number(&self, name: PCWSTR, value: u32) -> Result<(), String> {
        // SAFETY: four bytes.
        good(unsafe { RegSetValueExW(self.0, name, 0, REG_DWORD, (&raw const value).cast(), 4) })
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: from `new`, and closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

/// Puts it into the list of installed apps.
fn list(place: &Path) -> Result<(), String> {
    let (key, bin) = (Key::new(LISTED)?, place.display());
    key.set(w!("DisplayName"), "AI Notch")?;
    key.set(w!("DisplayVersion"), env!("CARGO_PKG_VERSION"))?;
    key.set(w!("Publisher"), "7zedd7")?;
    key.set(w!("URLInfoAbout"), env!("CARGO_PKG_REPOSITORY"))?;
    key.set(w!("DisplayIcon"), &bin.to_string())?;
    key.set(w!("InstallLocation"), &place.parent().unwrap_or(place).display().to_string())?;
    key.set(w!("UninstallString"), &format!("\"{bin}\" uninstall"))?;
    key.set(w!("QuietUninstallString"), &format!("\"{bin}\" uninstall --quiet"))?;
    key.set_number(w!("EstimatedSize"), std::fs::metadata(place).map_or(0, |m| (m.len() / 1024) as u32))?;
    key.set_number(w!("NoModify"), 1)?;
    key.set_number(w!("NoRepair"), 1)
}

/// Whether the notch starts at login: it is in the user's list, and not switched off in Task Manager.
pub fn starts_at_login() -> bool {
    let read = |key| {
        let (mut value, mut len) = ([0u8; 1024], 1024);
        // SAFETY: `value` is as long as we say.
        let failed = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, NAME, RRF_RT_ANY, null_mut(), value.as_mut_ptr().cast(), &mut len) };
        (failed == 0).then_some(value)
    };
    // an odd first byte there means "off"
    read(LOGIN).is_some() && read(APPROVED).is_none_or(|state| state[0] & 1 == 0)
}

pub fn start_at_login(on: bool) -> Result<(), String> {
    let bin = install::binary(&install::home()?)?;
    // SAFETY: the texts end with a zero.
    let gone = unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
        if on { 0 } else { RegDeleteKeyValueW(HKEY_CURRENT_USER, LOGIN, NAME) }
    };
    match on {
        // like the Start menu: the notch then runs without a console
        true => Key::new(LOGIN)?.set(NAME, &format!("\"{}\"", bin.display())),
        false if gone == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND => Ok(()),
        false => good(gone),
    }
}

/// Its place in the Start menu.
fn link() -> Option<PathBuf> {
    let mut folder = null_mut();
    // SAFETY: Windows allocates the text, which ends with a zero, and gets it back.
    let programs = unsafe {
        if SHGetKnownFolderPath(&FOLDERID_Programs, 0, null_mut(), &mut folder) < 0 {
            return None;
        }
        let len = (0..).take_while(|i| *folder.add(*i) != 0).count();
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(folder, len));
        CoTaskMemFree(folder.cast());
        text
    };
    Some(Path::new(&programs).join("AI Notch.lnk"))
}

type Object = *mut std::ffi::c_void;

/// The n-th function of a COM object, counted from 0. `windows-sys` has none of these.
/// SAFETY: `object` is one, and `F` is the type of that function in Microsoft's header.
unsafe fn method<F: Copy>(object: Object, n: usize) -> F {
    // SAFETY: every COM object begins with a pointer to the table of its functions.
    unsafe { *(*(object as *const *const F)).add(n) }
}

fn shortcut(place: &Path) -> Result<(), String> {
    const SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
    const I_SHELL_LINK: GUID = GUID::from_u128(0x000214f9_0000_0000_c000_000000000046);
    const I_PERSIST_FILE: GUID = GUID::from_u128(0x0000010b_0000_0000_c000_000000000046);
    type Set = unsafe extern "system" fn(Object, PCWSTR) -> HRESULT;
    type Save = unsafe extern "system" fn(Object, PCWSTR, BOOL) -> HRESULT;
    const SET_DESCRIPTION: usize = 7;
    const SET_PATH: usize = 20;
    const SAVE: usize = 6;

    let at = link().ok_or("there is no Start menu")?;
    let (target, at) = (path(place), path(&at));
    let (mut made, mut file) = (null_mut(), null_mut());
    // SAFETY: as in Microsoft's `shobjidl_core.h` and `objidl.h`. Each object is used only after it was made, and given
    // back once.
    let result = unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut result = CoCreateInstance(&SHELL_LINK, null_mut(), CLSCTX_INPROC_SERVER, &I_SHELL_LINK, &mut made);
        if result >= 0 {
            method::<Set>(made, SET_PATH)(made, target.as_ptr());
            method::<Set>(made, SET_DESCRIPTION)(made, w!("Shows what your AI agents are doing"));
            let table = *(made as *const *const IUnknown_Vtbl);
            result = ((*table).QueryInterface)(made, &I_PERSIST_FILE, &mut file);
            if result >= 0 {
                result = method::<Save>(file, SAVE)(file, at.as_ptr(), 1);
                ((**(file as *const *const IUnknown_Vtbl)).Release)(file);
            }
            ((*table).Release)(made);
        }
        result
    };
    if result >= 0 { Ok(()) } else { Err(format!("cannot add it to the Start menu: {}", std::io::Error::from_raw_os_error(result))) }
}

/// The names of the Linux systems inside of Windows that a user works in.
fn distros() -> Vec<String> {
    let (mut all, mut key) = (Vec::new(), null_mut());
    // SAFETY: the buffers are as long as we say, and the key is closed once.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, WSL, 0, KEY_READ, &mut key) != 0 {
            return all;
        }
        for i in 0.. {
            let (mut id, mut len) = ([0u16; 256], 256);
            if RegEnumKeyExW(key, i, id.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) != 0 {
                break;
            }
            let (mut name, mut len) = ([0u16; 256], 512);
            if RegGetValueW(key, id.as_ptr(), w!("DistributionName"), RRF_RT_REG_SZ, null_mut(), name.as_mut_ptr().cast(), &mut len) == 0 {
                all.push(String::from_utf16_lossy(&name).trim_end_matches('\0').to_string());
            }
        }
        RegCloseKey(key);
    }
    all.retain(|name| !name.starts_with("docker-desktop"));
    all
}

/// The home folder in such a system as Windows sees it, and where that finds the notch.
fn in_wsl(name: &str, place: &Path) -> Result<(PathBuf, PathBuf), String> {
    let mut wsl = Command::new("wsl.exe");
    let bin = place.display().to_string().replace('\\', "/"); // understood too, and no shell on the way takes it apart
    wsl.args(["-d", name, "--exec", "sh", "-c", r#"printf '%s\n' "$HOME"; wslpath -u "$1""#, "sh", &bin]);
    let said = wsl.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).output().map_err(|e| format!("{name}: {e}"))?;
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    wsl_paths(name, &said).ok_or_else(|| format!("{name}: it cannot see the files of Windows"))
}

fn wsl_paths(name: &str, said: &str) -> Option<(PathBuf, PathBuf)> {
    let mut lines = said.lines().filter(|l| l.starts_with('/'));
    let (home, bin) = (lines.next()?, lines.next()?);
    Some((PathBuf::from(format!(r"\\wsl$\{name}{}", home.replace('/', "\\"))), PathBuf::from(bin)))
}

/// A dialog of Windows with one button for it and one to cancel, and maybe something to tick. None if the user does not
/// want it; else whether it is ticked.
fn ask(title: &str, says: &str, button: &str, tick: Option<(&str, bool)>) -> Option<bool> {
    let name = text(button);
    let buttons = [TASKDIALOG_BUTTON { nButtonID: IDOK, pszButtonText: name.as_ptr() }];
    dialog(title, says, &buttons, tick)
}

fn tell(title: &str, says: &str) {
    dialog(title, says, &[], None);
}

fn failed(title: &str, why: &str, quiet: bool) -> ExitCode {
    eprintln!("ai-notch: {title}: {why}");
    if !quiet {
        tell(title, why);
    }
    ExitCode::FAILURE
}

fn dialog(title: &str, says: &str, buttons: &[TASKDIALOG_BUTTON], tick: Option<(&str, bool)>) -> Option<bool> {
    type Show = unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut BOOL) -> HRESULT;
    let (title, says, ticks) = (text(title), text(says), tick.map(|(says, _)| text(says)));
    let (mut pressed, mut ticked) = (0, 0);
    // SAFETY: all that the dialog is told about outlives it. The function is the one with that name in `commctrl.h`; it is
    // looked for only now, so that hooks do not have to load that library.
    unsafe {
        if GetConsoleProcessList(&mut 0, 1) == 1 {
            FreeConsole(); // it was opened only for us
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let show = GetProcAddress(LoadLibraryW(w!("comctl32.dll")), c"TaskDialogIndirect".as_ptr().cast())?;
        let show: Show = std::mem::transmute(show);
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_USE_HICON_MAIN | if tick.is_some_and(|(_, on)| on) { TDF_VERIFICATION_FLAG_CHECKED } else { 0 },
            dwCommonButtons: if buttons.is_empty() { TDCBF_OK_BUTTON } else { TDCBF_CANCEL_BUTTON },
            pszWindowTitle: NAME,
            Anonymous1: TASKDIALOGCONFIG_0 { hMainIcon: LoadIconW(GetModuleHandleW(null()), 1 as PCWSTR) },
            pszMainInstruction: title.as_ptr(),
            pszContent: says.as_ptr(),
            cButtons: buttons.len() as u32,
            pButtons: if buttons.is_empty() { null() } else { buttons.as_ptr() },
            nDefaultButton: IDOK,
            pszVerificationText: ticks.as_ref().map_or(null(), |t| t.as_ptr()),
            ..Default::default()
        };
        if show(&config, &mut pressed, null_mut(), &mut ticked) < 0 {
            return None;
        }
    }
    (pressed != IDCANCEL && pressed != 0).then_some(ticked != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_home_in_wsl() {
        let bin = "/mnt/c/Users/A B/AppData/Local/Programs/ai-notch/ai-notch.exe";
        let said = format!("Welcome!\n/home/me\n{bin}\n"); // a login shell may be chatty
        assert_eq!(wsl_paths("Ubuntu", &said), Some((PathBuf::from(r"\\wsl$\Ubuntu\home\me"), PathBuf::from(bin))));
        assert_eq!(wsl_paths("Ubuntu", "/home/me\n"), None, "Windows' disks are not there");
    }
}
