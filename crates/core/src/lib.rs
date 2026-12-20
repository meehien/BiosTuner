//! BiosTuner core: the settings catalogue of the BIOS, reading and writing its settings stores from Windows
//! (directly for AMD Overclocking, through ASUS's WMI interface for the Setup store), snapshots, profiles and what
//! the CPU uses now.

pub mod apply;
pub mod catalog;
pub mod cmo;
pub mod cond;
pub mod drives;
pub mod efi_compress;
pub mod efi_decompress;
pub mod firmware;
pub mod live;
pub mod nvram;
pub mod paths;
pub mod snapshot;
pub mod state;
pub mod sys;
pub mod wmi;
