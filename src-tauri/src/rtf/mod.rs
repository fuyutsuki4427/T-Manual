mod parser;
mod wps;
pub use wps::prepare_clipboard;
pub mod replacer;

pub use parser::{parse, ParsedRtf, Segment};
#[cfg(any(windows, test))]
pub use parser::trim_clipboard_padding;

pub const PARSER_VERSION: i64 = 1;

#[cfg(test)]
mod tests;
