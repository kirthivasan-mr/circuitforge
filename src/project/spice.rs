//! Calculates a schematic at rest with the ngspice library that KiCad installs.
//! It runs in a process of its own: a crash or an endless search there never
//! reaches the editor, and nothing stays loaded afterwards.
use super::*;
use std::io::{Read, Write};

/// The library beside KiCad's command line.
fn library() -> Result<PathBuf> {
    let file = cli().with_file_name("ngspice.dll");
    ensure!(
        file.is_file(),
        "KiCad's simulator was not found at {}. Install KiCad 10 with its simulator",
        file.display()
    );
    Ok(file)
}
const SECONDS: u64 = 20;
fn run(deck: &str) -> Result<String> {
    let folder = tempfile::tempdir()?;
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg("--spice")
        .arg(library()?)
        .env_remove("CIRCUITFORGE_AI_KEY")
        // ngspice also reads settings from its working folder.
        .current_dir(folder.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn()?;
    let mut input = child.stdin.take().context("simulator input")?;
    let mut output = child.stdout.take().context("simulator output")?;
    // Read on another thread, so a full pipe cannot stop either side.
    let reader = std::thread::spawn(move || {
        let mut text = vec![];
        let _ = output.by_ref().take(16 << 20).read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    });
    let _ = input.write_all(deck.as_bytes());
    drop(input);
    let begin = Instant::now();
    let ended = loop {
        if child.try_wait()?.is_some() {
            break true;
        }
        if begin.elapsed() > Duration::from_secs(SECONDS) || board::router::stopped() {
            let _ = child.kill();
            let _ = child.wait();
            break false;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let text = reader.join().unwrap_or_default();
    ensure!(!board::router::stopped(), CANCELLED);
    ensure!(
        ended,
        "The simulator needed more than {SECONDS} s and was stopped"
    );
    Ok(text)
}

/// The child process: one circuit from the standard input, the answer to the
/// standard output.
#[cfg(windows)]
pub fn serve(library: &str) -> Result<()> {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW,
    };
    use windows::core::{HSTRING, s};
    type Print = unsafe extern "C" fn(*mut c_char, c_int, *mut c_void) -> c_int;
    type Exit = unsafe extern "C" fn(c_int, bool, bool, c_int, *mut c_void) -> c_int;
    type Init = unsafe extern "C" fn(
        Option<Print>,
        Option<Print>,
        Option<Exit>,
        *const c_void,
        *const c_void,
        *const c_void,
        *mut c_void,
    ) -> c_int;
    unsafe extern "C" fn print(text: *mut c_char, _: c_int, _: *mut c_void) -> c_int {
        if !text.is_null() {
            let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
            let text = text
                .strip_prefix("stdout ")
                .or_else(|| text.strip_prefix("stderr "))
                .unwrap_or(&text);
            let _ = writeln!(std::io::stdout(), "{text}");
        }
        0
    }
    unsafe extern "C" fn exit(code: c_int, _: bool, _: bool, _: c_int, _: *mut c_void) -> c_int {
        std::process::exit(code)
    }
    let mut deck = String::new();
    std::io::stdin().take(4 << 20).read_to_string(&mut deck)?;
    let lines = deck
        .lines()
        .map(CString::new)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let mut list: Vec<*mut c_char> = lines.iter().map(|l| l.as_ptr().cast_mut()).collect();
    list.push(std::ptr::null_mut());
    // SAFETY: the signatures are those of sharedspice.h, and every pointer
    // lives until the calls return. ngspice copies the lines.
    unsafe {
        let dll = LoadLibraryExW(&HSTRING::from(library), None, LOAD_WITH_ALTERED_SEARCH_PATH)
            .context("KiCad's simulator could not be loaded")?;
        let init = GetProcAddress(dll, s!("ngSpice_Init")).context("ngSpice_Init")?;
        let circ = GetProcAddress(dll, s!("ngSpice_Circ")).context("ngSpice_Circ")?;
        let command = GetProcAddress(dll, s!("ngSpice_Command")).context("ngSpice_Command")?;
        let init: Init = std::mem::transmute(init);
        let circ: unsafe extern "C" fn(*mut *mut c_char) -> c_int = std::mem::transmute(circ);
        let command: unsafe extern "C" fn(*const c_char) -> c_int = std::mem::transmute(command);
        let none = std::ptr::null();
        init(
            Some(print),
            None,
            Some(exit),
            none,
            none,
            none,
            std::ptr::null_mut(),
        );
        if circ(list.as_mut_ptr()) == 0 {
            command(c"run".as_ptr());
            command(c"print all".as_ptr());
        }
    }
    std::io::stdout().flush()?;
    // Leave without the library's own clean-up.
    std::process::exit(0)
}
#[cfg(not(windows))]
pub fn serve(_: &str) -> Result<()> {
    anyhow::bail!("The simulator only runs on Windows yet")
}

pub(super) fn calculate(list: &board::Netlist, given: &board::Conditions) -> Result<Value> {
    let circuit = board::circuit(list, given)?;
    circuit.report(&run(&circuit.deck())?)
}
impl Project {
    /// Voltages and currents of the saved schematic. New conditions replace the
    /// earlier ones, which are kept with the project's review state.
    pub fn simulate(&self, revision: &str, new: Option<board::Conditions>) -> Result<Value> {
        let list = self
            .saved_netlist(revision)?
            .context("This project has no schematic")?;
        let given = match new {
            Some(new) => {
                // Names are checked before they are kept.
                if let Err(e) = board::circuit(&list, &new)
                    && !e.to_string().starts_with("Nothing supplies")
                {
                    return Err(e);
                }
                self.keep_conditions(&new)?;
                new
            }
            None => self.conditions(),
        };
        let mut v = match calculate(&list, &given) {
            Ok(v) => v,
            // The page still needs the pins to ask for what is missing.
            Err(e) => json!({"problem":format!("{e:#}")}),
        };
        v["revision"] = json!(revision);
        v["conditions"] = json!(given);
        Ok(v)
    }
    /// Names for the input form: nets, pins of parts without a model, switches
    /// and diodes.
    pub fn simulation_names(&self, revision: &str) -> Result<Value> {
        let list = self
            .saved_netlist(revision)?
            .context("This project has no schematic")?;
        let named = |n: &str| !n.is_empty() && !n.starts_with("unconnected-");
        let nets: Vec<_> = list
            .signals
            .iter()
            .map(|s| s.name.as_str())
            .filter(|n| named(n))
            .collect();
        let pins: Vec<_> = list
            .signals
            .iter()
            .filter(|s| named(&s.name))
            .flat_map(|s| s.pins.iter().map(move |p| (s, p)))
            .filter(|(_, p)| p.reference.starts_with(['U', 'I', 'J', 'Q', 'K', 'M']))
            .map(|(s, p)| json!({"pin":format!("{}.{}", p.reference, p.number),"name":p.function,"net":s.name}))
            .collect();
        let start = |list_: &[&str]| -> Vec<&str> {
            list.components
                .iter()
                .map(|c| c.reference.as_str())
                .filter(|r| list_.iter().any(|p| r.starts_with(p)))
                .collect()
        };
        Ok(
            json!({"nets":nets,"pins":pins,"switches":start(&["SW","JP","SJ"]),"diodes":start(&["D"])}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_missing_simulator_is_explained() {
        // Found or not, the answer names the file.
        if let Err(e) = library() {
            assert!(e.to_string().contains("ngspice.dll"));
        }
    }
}
