//! Backwards-compatibility shim for [`odynsscomp`].
//!
//! New code should depend on [`odynsscomp`] directly. This crate re-exports the
//! entire public API of `odynsscomp` so existing dependents using the legacy
//! `bionsscomp` crate name continue to compile unchanged.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![warn(missing_debug_implementations)]

pub use odynsscomp::*;
