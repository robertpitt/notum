//! Type aliases and seek/error constants for the Rust-only BibTeX bridge.
//! No C library, file system or operating system calls are provided.
#![no_std]
#![allow(non_camel_case_types)]
#[cfg(not(target_family = "wasm"))]
compile_error!("This adapter is only for wasm32-unknown-unknown");
pub use core::ffi::*;
pub type size_t = usize;
pub type ssize_t = isize;
pub const EOF: c_int = -1;
pub const SEEK_SET: c_int = 0;
pub const SEEK_CUR: c_int = 1;
pub const SEEK_END: c_int = 2;
pub const EISDIR: c_int = 21;
pub const ENOTDIR: c_int = 20;
