//! Single-use, memory-only BibTeX for the browser PDF worker.
//! The host creates a fresh Wasm instance for each bibliography.
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io::{Cursor, Write},
};
use tectonic_bridge_core::{CoreBridgeLauncher, MinimalDriver};
use tectonic_engine_bibtex::{BibtexEngine, BibtexOutcome};
use tectonic_io_base::{InputHandle, InputOrigin, IoProvider, OpenResult, OutputHandle};
use tectonic_status_base::{NoopStatusBackend, StatusBackend};

const LIMIT: usize = 8 << 20;

thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static INPUT: RefCell<BTreeMap<String, Vec<u8>>> = const { RefCell::new(BTreeMap::new()) };
}

/// Reserve a Wasm memory region for one input name and its payload.
/// Valid until the next call to this module.
#[unsafe(no_mangle)]
pub extern "C" fn reserve(size: usize) -> *mut u8 {
    if size > LIMIT {
        return std::ptr::null_mut();
    }
    BUFFER.with_borrow_mut(|buf| {
        buf.resize(size, 0);
        buf.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn add_file(name_len: usize) -> bool {
    BUFFER.with_borrow(|buf| {
        let Some((name, data)) = buf.split_at_checked(name_len) else {
            return false;
        };
        let Ok(name) = std::str::from_utf8(name) else {
            return false;
        };
        if name.is_empty() || name.contains(['/', '\\', '\0']) {
            return false;
        }
        INPUT.with_borrow_mut(|files| files.insert(name.into(), data.to_vec()).is_none())
    })
}

struct Bbl;
impl Write for Bbl {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        BUFFER.with_borrow_mut(|buf| {
            if buf.len() + data.len() > LIMIT {
                return Err(std::io::Error::other("bibliography too large"));
            }
            buf.extend_from_slice(data);
            Ok(data.len())
        })
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Memory;
impl IoProvider for Memory {
    fn input_open_name(
        &mut self,
        name: &str,
        _: &mut dyn StatusBackend,
    ) -> OpenResult<InputHandle> {
        INPUT.with_borrow(|files| match files.get(name) {
            Some(data) => OpenResult::Ok(InputHandle::new(
                name,
                Cursor::new(data.clone()),
                InputOrigin::Other,
            )),
            None => OpenResult::NotAvailable,
        })
    }

    fn output_open_name(&mut self, name: &str) -> OpenResult<OutputHandle> {
        match name {
            "texput.bbl" => OpenResult::Ok(OutputHandle::new(name, Bbl)),
            "texput.blg" => OpenResult::Ok(OutputHandle::new(name, std::io::sink())),
            _ => OpenResult::NotAvailable,
        }
    }

    fn output_open_stdout(&mut self) -> OpenResult<OutputHandle> {
        OpenResult::Ok(OutputHandle::new("", std::io::sink()))
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn bibliography() -> usize {
    BUFFER.with_borrow_mut(Vec::clear);
    let mut driver = MinimalDriver::new(Memory);
    let mut status = NoopStatusBackend::default();
    let mut launcher = CoreBridgeLauncher::new(&mut driver, &mut status);
    match BibtexEngine::default().process(&mut launcher, "texput.aux") {
        Ok(BibtexOutcome::Spotless | BibtexOutcome::Warnings) => BUFFER.with_borrow(Vec::len),
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    BUFFER.with_borrow(|buf| buf.as_ptr())
}

// Only the C engines use setjmp and report aborts through this function.
// The shared Rust driver retains its reference even on the Rust-only path.
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn _ttbc_get_error_message() -> *const std::ffi::c_char {
    c"BibTeX aborted".as_ptr()
}
