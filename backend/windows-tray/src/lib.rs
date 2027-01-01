//! Rollcall's icon near the Windows clock. Rollcall itself is a service
//! (`backend/src/windows`), which has nothing to show: this small program,
//! one for each signed-in user, says whether it runs and opens it.
//!
//! It never runs as an administrator. What needs one, such as stopping the
//! service, is done by a second copy of it that Windows asks the user about.
//! [`text`] is what the icon says and [`place`] is where Rollcall is;
//! `windows` is the rest.

pub mod place;
pub mod text;
#[cfg(windows)]
pub mod windows;
