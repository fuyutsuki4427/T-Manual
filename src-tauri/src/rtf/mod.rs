mod parser;
pub(crate) mod pictures;
mod wps;
pub use wps::prepare_clipboard;
pub mod replacer;

pub use parser::{parse, ParsedRtf, Segment};
pub use pictures::{extract_pictures, to_dto, ExtractedPicture};
#[cfg(any(windows, test))]
pub use parser::trim_clipboard_padding;

pub const PARSER_VERSION: i64 = 1;

#[cfg(test)]
mod tests;
