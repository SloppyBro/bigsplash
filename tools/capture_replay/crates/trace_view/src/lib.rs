//! Compare and visualise `wave_interp` instruction traces (`*.trace`).
//!
//! * [`first_difference`] aligns two traces per `(group, wave)` stream and reports the first
//!   point where they disagree.
//! * [`render_html`] produces one self-contained static HTML viewer (inline CSS, JS and data).

mod diff;
mod html;
mod json;
#[doc(hidden)]
pub mod sample;

pub use diff::{DiffKind, Difference, MemField, Side, StreamKey, first_difference, program_differs};
pub use html::{DEFAULT_MAX_RECORDS, HtmlOptions, render_html};
pub use wave_interp::trace::{Header, Record};

/// A parsed trace: header plus records in the interpreter's execution order.
pub type Trace = (Header, Vec<Record>);

/// Disassembly text of `pc` from the header listing, if present.
pub fn listing_text(h: &Header, pc: u32) -> Option<&str> {
    h.listing.iter().find(|(p, _)| *p == pc).map(|(_, t)| t.as_str())
}

#[cfg(test)]
mod tests;
