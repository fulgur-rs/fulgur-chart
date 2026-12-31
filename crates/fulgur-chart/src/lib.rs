//! Render chart.js-compatible JSON specs to deterministic static SVG/PNG.

pub mod color;
pub mod d3format;
pub mod d3time;
pub mod font;
pub mod frontend;
pub mod geoshape;
pub mod guard;
pub mod ir;
mod js_date;
pub mod layout;
pub mod model;
pub mod num;
pub mod palette;
pub mod raster_direct;
pub mod render;
pub mod scale;
pub mod scene;
pub mod schema;
pub mod svg;
pub mod symbol_path;
pub mod temporal;
pub mod text;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
