//! BiosTuner core: the settings catalogue of the BIOS (and how it is made from ASUS's .CAP), reading and writing its settings stores from Windows
//! (directly for AMD Overclocking, through ASUS's WMI interface for the Setup store), snapshots, profiles and what
//! the CPU uses now.

pub mod advice;
pub mod apply;
pub mod carry;
pub mod catalog;
pub mod classify;
pub mod cmo;
pub mod cond;
pub mod drives;
pub mod efi_compress;
pub mod efi_decompress;
pub mod firmware;
pub mod ifr;
pub mod live;
pub mod make_catalog;
pub mod nvar;
pub mod nvram;
pub mod paths;
pub mod profile_check;
pub mod snapshot;
pub mod state;
pub mod sys;
pub mod uefi;
pub mod wmi;
