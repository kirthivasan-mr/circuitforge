//! Windows' own file dialogs, opened by this process so they are sharp at any
//! display scaling, follow the light or dark theme and belong to the window.
use anyhow::{Result, anyhow};
use std::{
    path::Path,
    sync::atomic::{AtomicIsize, Ordering},
};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Shell::{
                Common::COMDLG_FILTERSPEC, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog,
                FileSaveDialog, IFileDialog, IShellItem, SHCreateItemFromParsingName,
                SIGDN_FILESYSPATH,
            },
        },
    },
    core::{GUID, HSTRING, w},
};

/// The workspace window. Zero while the workspace runs in a browser window.
pub static OWNER: AtomicIsize = AtomicIsize::new(0);

pub enum Ask {
    /// A KiCad project, board or schematic.
    Open,
    /// The folder for a new project, starting at this one.
    Folder(String),
    /// Where to save a ZIP with this name.
    Save(String),
    /// A downloaded part file: symbol, footprint or model.
    Part(String),
}

/// Show the dialog and wait for it. None when the user cancels.
pub fn ask(what: Ask) -> Result<Option<String>> {
    // File dialogs need a COM apartment of their own kind, so give each its own thread.
    std::thread::spawn(move || unsafe {
        // The window has done this already. It matters for the browser fallback.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let picked = show(&what);
        CoUninitialize();
        picked
    })
    .join()
    .map_err(|_| anyhow!("The file dialog stopped working"))?
}

unsafe fn show(what: &Ask) -> Result<Option<String>> {
    unsafe {
        let class = match what {
            Ask::Save(_) => &FileSaveDialog,
            _ => &FileOpenDialog,
        };
        let d: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER)?;
        // Windows remembers the last folder separately for each of these.
        let memory = 0x6f1d_9a52_3c7e_4b08_a1c4_cf00_0004_0000;
        match what {
            Ask::Open => {
                d.SetClientGuid(&GUID::from_u128(memory + 1))?;
                d.SetTitle(w!("Open a KiCad project"))?;
                d.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("KiCad files"),
                    pszSpec: w!("*.kicad_pro;*.kicad_pcb;*.kicad_sch"),
                }])?;
                if let Some(home) = crate::active::documents().ok().and_then(|p| folder(&p)) {
                    d.SetDefaultFolder(&home)?;
                }
            }
            Ask::Part(kind) => {
                d.SetClientGuid(&GUID::from_u128(memory + 4))?;
                let (title, name, spec) = match kind.as_str() {
                    "zip" => (
                        w!("Choose the downloaded ZIP"),
                        w!("ZIP files"),
                        w!("*.zip"),
                    ),
                    "symbol" => (
                        w!("Choose the symbol file"),
                        w!("KiCad symbols"),
                        w!("*.kicad_sym;*.lib;*.zip"),
                    ),
                    "footprint" => (
                        w!("Choose the footprint file"),
                        w!("KiCad footprints"),
                        w!("*.kicad_mod;*.zip"),
                    ),
                    _ => (
                        w!("Choose the 3D model"),
                        w!("3D models"),
                        w!("*.step;*.stp;*.wrl;*.zip"),
                    ),
                };
                d.SetTitle(title)?;
                d.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: name,
                    pszSpec: spec,
                }])?;
            }
            Ask::Folder(start) => {
                d.SetClientGuid(&GUID::from_u128(memory + 2))?;
                d.SetTitle(w!("Choose a folder for the new project"))?;
                d.SetOkButtonLabel(w!("Choose folder"))?;
                d.SetOptions(d.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
                if let Some(start) = folder(Path::new(start)) {
                    d.SetFolder(&start)?;
                }
            }
            Ask::Save(name) => {
                d.SetClientGuid(&GUID::from_u128(memory + 3))?;
                d.SetTitle(w!("Save a copy of the manufacturing files"))?;
                d.SetFileTypes(&[COMDLG_FILTERSPEC {
                    pszName: w!("ZIP archive"),
                    pszSpec: w!("*.zip"),
                }])?;
                d.SetDefaultExtension(w!("zip"))?;
                d.SetFileName(&HSTRING::from(name))?;
            }
        }
        let owner = OWNER.load(Ordering::Relaxed);
        match d.Show((owner != 0).then_some(HWND(owner as _))) {
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => return Ok(None),
            shown => shown?,
        }
        let name = d.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as _));
        Ok(Some(path?))
    }
}

/// The folder itself, or its closest parent that exists.
fn folder(path: &Path) -> Option<IShellItem> {
    let path = path.ancestors().find(|p| p.is_dir())?;
    // The shell does not accept forward slashes.
    let path = path.to_string_lossy().replace('/', "\\");
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None).ok() }
}
