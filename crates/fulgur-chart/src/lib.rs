//! Render chart.js-compatible JSON specs to deterministic static SVG/PNG.

pub mod color;
pub mod d3format;
#[cfg_attr(not(feature = "vegalite"), allow(dead_code))]
pub mod d3time;
pub mod font;
pub mod frontend;
pub mod geoshape;
pub mod guard;
mod image_url;
pub mod ir;
#[cfg(feature = "vegalite")]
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
#[cfg_attr(not(feature = "vegalite"), allow(dead_code))]
pub mod symbol_path;
pub mod temporal;
pub mod text;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
