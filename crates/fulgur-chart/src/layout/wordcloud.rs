//! Word cloud layout (chartjs-chart-wordcloud on d3-cloud).
//!
//! The words are placed the way the Chart.js plugin places them: d3-cloud walks an
//! Archimedean spiral from a random start for each word, largest first, and takes the
//! first spot where the word's pixels overlap no other word's. The randomness is the
//! plugin's own seeded generator, so the same spec always gives the same cloud. When some
//! word finds no spot, the plugin starts over on an area 1.2 times as large, up to three
//! times (`autoGrow`), and drops the words that still do not fit.
//!
//! The integer arithmetic below keeps JavaScript's 32-bit truncation and shift rules,
//! because d3-cloud's results depend on them.

use super::common::{OUTER_PAD, TEXT_BASELINE_RATIO, TITLE_BAND, TITLE_FONT};
use crate::ir::{ChartKind, ChartSpec, LegendPos, WordCloudLayout, WordEntry};
use crate::scene::{Anchor, Prim, Scene};
use crate::text::TextMeasurer;
use tiny_skia::{FillRule, Mask, Path, Stroke, Transform};

/// Width and height of d3-cloud's sprite canvas (`cw << 5`, `ch`).
const SPRITE_CANVAS: i32 = 2048;
/// Widest box read back from the sprite canvas. A word past it is left out: its box is
/// already four canvases wide.
const MAX_SPRITE_WIDTH: i32 = 4 * SPRITE_CANVAS;
/// Most sprite canvases drawn for one chart. d3-cloud draws a new one whenever the words
/// fill the last; words past this many are left out, as if they did not fit.
const MAX_SPRITE_BATCHES: usize = 64;
/// Most 32-pixel cells of the collision board (134 MB for a 32768 px square). The area does
/// not grow past it.
const MAX_BOARD_CELLS: usize = 1 << 25;
/// Most spiral steps and compared board cells for one chart, over all words and tries.
const MAX_PLACE_WORK: u64 = 2_000_000_000;
/// Most remembered steps of the spiral.
const MAX_SPIRAL_CACHE: usize = 1 << 20;
/// Most work of painting the sprites of one chart: 30 plus the outlined size in pixels for
/// every segment of the glyphs' outlines. The words after that are left out.
const MAX_PAINT_WORK: f64 = 2e8;
/// Work of picking the start of one word, in compared cells.
const WORD_WORK: u64 = 100;
/// Work of one step along the spiral, in compared cells.
const STEP_WORK: u64 = 4;

/// JavaScript's `ToInt32` (`~~value`).
fn to_int32(value: f64) -> i32 {
    if value.is_finite() {
        value.trunc().rem_euclid(4_294_967_296.0) as u32 as i32
    } else {
        0
    }
}

/// The plugin's seeded generator (`rnd`).
struct Random(f64);

impl Random {
    fn next(&mut self) -> f64 {
        self.0 = (self.0 * 9301.0 + 49297.0) % 233_280.0;
        self.0 / 233_280.0
    }
}

/// `WordElement.computeRotation`.
fn rotation(options: &WordCloudLayout, random: &mut Random) -> f64 {
    if options.rotation_steps <= 1 {
        return 0.0;
    }
    if options.min_rotation == options.max_rotation {
        return options.min_rotation;
    }
    let steps = f64::from(options.rotation_steps);
    let base = steps.min((random.next() * steps).floor()) / (steps - 1.0);
    options.min_rotation + base * (options.max_rotation - options.min_rotation)
}

/// A word's pixels around its position, one bit each (d3-cloud's `sprite`).
#[derive(Clone, Debug)]
struct Sprite {
    /// Row width in 32-pixel cells.
    cells: i32,
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    bits: Vec<u32>,
}

/// A word handed to the layout.
struct Tag<'a> {
    text: &'a str,
    /// `~~size`.
    size: i32,
    rotate: f64,
    /// Position in the spec.
    index: usize,
}

/// Draws the words' sprites (`cloudSprite`). `None` marks a word that is too large for the
/// sprite canvas; d3-cloud never places it.
fn sprites(
    tags: &[Tag<'_>],
    padding: f64,
    max_paint_work: f64,
    m: &TextMeasurer,
) -> Vec<Option<Sprite>> {
    let mut sprites: Vec<Option<Sprite>> = vec![None; tags.len()];
    let Some(mut canvas) = Mask::new(SPRITE_CANVAS as u32, SPRITE_CANVAS as u32) else {
        return sprites;
    };
    let (mut next, mut batches) = (0, 0);
    let mut painted = 0.0;
    while next < tags.len() && batches < MAX_SPRITE_BATCHES && painted <= max_paint_work {
        // Lay the words out in rows until the canvas is full.
        let mut boxes = Vec::new();
        let (mut x, mut y, mut row_height) = (0_i32, 0_i32, 0_i32);
        for tag in &tags[next..] {
            if tag.size < 0 {
                // Wrapped around: too large, like a word that overflows the canvas.
                break;
            }
            // Casts stop at the largest integer, so that no huge word wraps into a small box.
            let font_size = tag.size.saturating_add(1);
            let text_width = f64::from(m.width(tag.text, font_size as f32));
            let mut width = text_width + 1.0;
            let mut height = tag.size.saturating_mul(2);
            if tag.rotate != 0.0 {
                let (sin, cos) = tag.rotate.to_radians().sin_cos();
                let (width_cos, width_sin) = (width * cos, width * sin);
                let (height_cos, height_sin) = (f64::from(height) * cos, f64::from(height) * sin);
                width = (width_cos + height_sin)
                    .abs()
                    .max((width_cos - height_sin).abs());
                height = (width_sin + height_cos)
                    .abs()
                    .max((width_sin - height_cos).abs()) as i32;
            }
            let width = ((width + 31.0) as i32 >> 5) << 5;
            row_height = row_height.max(height);
            if x.saturating_add(width) >= SPRITE_CANVAS {
                x = 0;
                y = y.saturating_add(row_height);
                row_height = 0;
            }
            if y.saturating_add(height) >= SPRITE_CANVAS || width > MAX_SPRITE_WIDTH {
                break;
            }
            if painted > max_paint_work {
                break;
            }
            painted += draw_word(
                &mut canvas,
                tag,
                font_size,
                -(text_width / 2.0).floor(),
                padding,
                (x + (width >> 1), y + (height >> 1)),
                m,
            );
            boxes.push((x, y, width, height));
            x += width;
        }
        if boxes.is_empty() {
            // The word alone overflows the canvas. d3-cloud goes on with the next one.
            next += 1;
            continue;
        }
        for (x, y, width, height) in boxes {
            sprites[next] = Some(read_sprite(canvas.data(), x, y, width, height));
            next += 1;
        }
        canvas.data_mut().fill(0);
        batches += 1;
    }
    sprites
}

/// Fills the word at `center` on the sprite canvas and strokes it `2 * padding` wide.
/// Returns the work it took, in the unit of [`MAX_PAINT_WORK`].
fn draw_word(
    canvas: &mut Mask,
    tag: &Tag<'_>,
    font_size: i32,
    start: f64,
    padding: f64,
    center: (i32, i32),
    m: &TextMeasurer,
) -> f64 {
    let side = (f64::from(font_size) + 2.0 * padding).min(f64::from(SPRITE_CANVAS));
    let mut segments = 0;
    let place = Transform::from_translate(center.0 as f32, center.1 as f32)
        .pre_concat(Transform::from_rotate((tag.rotate % 360.0) as f32));
    let stroke = Stroke {
        // A wider outline fills the whole sprite canvas all the same.
        width: 2.0 * padding.min(f64::from(SPRITE_CANVAS)) as f32,
        miter_limit: 10.0,
        ..Stroke::default()
    };
    for path in glyph_paths(tag.text, font_size as f32, start as f32, m) {
        segments += path.len();
        canvas.fill_path(&path, FillRule::Winding, true, place);
        if padding > 0.0
            && let Some(outline) = path.stroke(&stroke, 1.0)
        {
            canvas.fill_path(&outline, FillRule::Winding, true, place);
        }
    }
    segments as f64 * (side + 30.0)
}

/// The glyph outlines of `text` with its baseline starting at `(start, 0)`.
fn glyph_paths(text: &str, size: f32, start: f32, m: &TextMeasurer) -> Vec<Path> {
    use skrifa::MetadataProvider;
    let shaped = m.shape(text, size);
    let mut paths = Vec::new();
    for run in &shaped.runs {
        let Ok(font) = skrifa::FontRef::from_index(run.font.data.data(), run.font.index) else {
            continue;
        };
        let units_per_em = font
            .metrics(
                skrifa::instance::Size::unscaled(),
                skrifa::instance::LocationRef::default(),
            )
            .units_per_em;
        if units_per_em == 0 {
            continue;
        }
        let scale = run.font_size / f32::from(units_per_em);
        for &(glyph, x, y) in &run.glyphs {
            let place = Transform::from_row(scale, 0.0, 0.0, scale, start + x, y);
            paths.extend(
                crate::raster_direct::build_canonical_glyph_path(&run.font, glyph, &run.coords)
                    .and_then(|path| path.transform(place)),
            );
        }
    }
    paths
}

/// Reads the word's box back as bits, without the empty rows above it. Like d3-cloud's, the
/// sprite leaves out the last row with a pixel.
fn read_sprite(pixels: &[u8], x: i32, y: i32, width: i32, height: i32) -> Sprite {
    let cells = width >> 5;
    let (x1, y1) = (width >> 1, height >> 1);
    let rows = 2 * y1;
    let mut bits = Vec::with_capacity((rows.max(0) * cells.max(0)) as usize);
    let mut top = 0;
    let mut last_row = -1;
    let mut row = 0;
    while top + row < rows {
        let start = bits.len();
        bits.resize(start + cells.max(0) as usize, 0_u32);
        // A box wider than the canvas runs on into the next row, as the flat index does in
        // d3-cloud; past the end there is no pixel.
        let first = i64::from(y + top + row) * i64::from(SPRITE_CANVAS) + i64::from(x);
        for i in 0..width {
            let index = usize::try_from(first + i64::from(i)).ok();
            if index.and_then(|index| pixels.get(index)).copied() > Some(0) {
                bits[start + (i >> 5) as usize] |= 1 << (31 - (i % 32));
            }
        }
        if last_row >= 0 || bits[start..].iter().any(|cell| *cell != 0) {
            // d3-cloud's `seen` never resets, so every row from the first pixel on counts.
            last_row = row;
            row += 1;
        } else {
            bits.truncate(start);
            top += 1;
        }
    }
    let y0 = -y1 + top;
    let y1 = y0 + last_row;
    bits.truncate(((y1 - y0).max(0) * cells.max(0)) as usize);
    Sprite {
        cells,
        x0: -x1,
        x1,
        y0,
        y1,
        bits,
    }
}

/// The occupied pixels, 32 to a cell (d3-cloud's `board`).
struct Board {
    /// Cells of one row.
    stride: i64,
    cells: Vec<u32>,
}

impl Board {
    /// `None` when the area is too large to track.
    fn new(size: [f64; 2]) -> Option<Self> {
        let stride = i64::from(to_int32(size[0]) >> 5);
        let cells = stride as f64 * size[1].ceil();
        // A little room on the right: a word may reach past the last whole cell.
        (cells.is_finite() && cells >= 0.0 && cells <= MAX_BOARD_CELLS as f64).then(|| Self {
            stride,
            cells: vec![0; cells as usize + 128],
        })
    }

    /// Calls `visit` with the board index and the bits of every cell that rows `rows` of the
    /// sprite cover at `(x, y)`, until it returns `false`. The shifts wrap at 32 like
    /// JavaScript's, and the shift runs to 127 because d3-cloud masks with `0x7f`.
    fn cover(
        &self,
        sprite: &Sprite,
        (x, y): (i32, i32),
        rows: std::ops::Range<usize>,
        mut visit: impl FnMut(usize, usize, u32) -> bool,
    ) {
        let left = x - (sprite.cells << 4);
        let shift = (left & 0x7f) as u32;
        let carry_shift = 32_u32.wrapping_sub(shift);
        let first = i64::from(y + sprite.y0) * self.stride + i64::from(left >> 5);
        if sprite.cells <= 0 {
            return;
        }
        let cells = sprite.bits.chunks_exact(sprite.cells as usize);
        for (index, row) in cells.enumerate().take(rows.end).skip(rows.start) {
            let start = first + index as i64 * self.stride;
            let mut last = 0_u32;
            for i in 0..=row.len() {
                let mut bits = last.wrapping_shl(carry_shift);
                if let Some(cell) = row.get(i) {
                    last = *cell;
                    bits |= cell.wrapping_shr(shift);
                }
                if let Ok(cell) = usize::try_from(start + i as i64)
                    && !visit(index, cell, bits)
                {
                    return;
                }
            }
        }
    }

    /// Whether the sprite covers an occupied pixel at `at`. `hint` is the row that did last
    /// time: the next place is close, so looking there first mostly settles it.
    fn collides(
        &self,
        sprite: &Sprite,
        at: (i32, i32),
        hint: &mut Option<usize>,
        work: &mut u64,
    ) -> bool {
        let likely = hint.map(|row| row..row + 1);
        for rows in likely.into_iter().chain(std::iter::once(0..usize::MAX)) {
            let mut hit = None;
            self.cover(sprite, at, rows, |row, index, bits| {
                *work += 1;
                if self.cells.get(index).is_some_and(|cell| cell & bits != 0) {
                    hit = Some(row);
                }
                hit.is_none()
            });
            if hit.is_some() {
                *hint = hit;
                return true;
            }
        }
        false
    }

    fn occupy(&mut self, sprite: &Sprite, x: i32, y: i32) {
        let mut covered = Vec::with_capacity(sprite.bits.len());
        self.cover(sprite, (x, y), 0..usize::MAX, |_, index, bits| {
            covered.push((index, bits));
            true
        });
        for (index, bits) in covered {
            if let Some(cell) = self.cells.get_mut(index) {
                *cell |= bits;
            }
        }
    }
}

/// A placed word: its center from the middle of the area.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    /// Position in the sorted tags.
    tag: usize,
    x: i32,
    y: i32,
}

/// The box around the placed words, in the area's coordinates.
#[derive(Clone, Copy, Debug)]
struct Bounds {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

/// One run of d3-cloud over an area of `size`. `None` when the area is too large to track.
fn run(
    sprites: &[Option<Sprite>],
    size: [f64; 2],
    random: &mut Random,
    work: &mut u64,
) -> Option<(Vec<Placed>, Option<Bounds>)> {
    let mut board = Board::new(size)?;
    // Every run costs something, also when no word fits: `maxTries` is unlimited.
    *work += 10_000 + board.cells.len() as u64 / 4 + sprites.len() as u64 * WORD_WORK;
    let mut placed = Vec::new();
    let mut bounds: Option<Bounds> = None;
    let [width, height] = size;
    let ratio = width / height;
    let max_delta = width.hypot(height);
    // Steps of the spiral for `step` 1; -1 mirrors `dx`.
    let mut spiral: Vec<(i32, i32)> = Vec::new();
    for (tag, sprite) in sprites.iter().enumerate() {
        let start_x = to_int32(width * (random.next() + 0.5)) >> 1;
        let start_y = to_int32(height * (random.next() + 0.5)) >> 1;
        let Some(sprite) = sprite else { continue };
        let step = if random.next() < 0.5 { 1.0 } else { -1.0 };
        if f64::from(sprite.x1) - f64::from(sprite.x0) > width
            || f64::from(sprite.y1) - f64::from(sprite.y0) > height
        {
            continue;
        }
        // d3-cloud walks the spiral until both steps exceed `max_delta`. Past this angle
        // `|dx|` or `|dy|` already takes the word out of the area, so nothing can change.
        let reach = |start: i32, before: i32, after: i32, size: f64| {
            let start = f64::from(start);
            (start + f64::from(before))
                .max(size - start - f64::from(after))
                .max(0.0)
                + 2.0
        };
        let mut hint = None;
        let last_angle = (reach(start_x, sprite.x0, sprite.x1, width) / ratio)
            .hypot(reach(start_y, sprite.y0, sprite.y1, height));
        for turn in 0_usize.. {
            if *work >= MAX_PLACE_WORK {
                break;
            }
            *work += STEP_WORK;
            let (dx, dy) = match spiral.get(turn) {
                Some(place) => *place,
                None => {
                    let angle = turn as f64 * 0.1;
                    let place = (
                        to_int32(ratio * angle * angle.cos()),
                        to_int32(angle * angle.sin()),
                    );
                    if turn < MAX_SPIRAL_CACHE {
                        spiral.push(place);
                    }
                    place
                }
            };
            let dx = if step > 0.0 { dx } else { dx.wrapping_neg() };
            if turn as f64 * 0.1 > last_angle
                || f64::from(dx.unsigned_abs().min(dy.unsigned_abs())) >= max_delta
            {
                break;
            }
            let (x, y) = (start_x.saturating_add(dx), start_y.saturating_add(dy));
            let (x0, y0) = (x.saturating_add(sprite.x0), y.saturating_add(sprite.y0));
            let (x1, y1) = (x.saturating_add(sprite.x1), y.saturating_add(sprite.y1));
            if x0 < 0 || y0 < 0 || f64::from(x1) > width || f64::from(y1) > height {
                continue;
            }
            // The words after the first have to touch the box around the others.
            if bounds.is_some_and(|b| x1 <= b.x0 || x0 >= b.x1 || y1 <= b.y0 || y0 >= b.y1) {
                continue;
            }
            if board.collides(sprite, (x, y), &mut hint, work) {
                continue;
            }
            board.occupy(sprite, x, y);
            bounds = Some(match bounds {
                None => Bounds { x0, y0, x1, y1 },
                Some(b) => Bounds {
                    x0: b.x0.min(x0),
                    y0: b.y0.min(y0),
                    x1: b.x1.max(x1),
                    y1: b.y1.max(y1),
                },
            });
            placed.push(Placed {
                tag,
                x: x - (to_int32(width) >> 1),
                y: y - (to_int32(height) >> 1),
            });
            break;
        }
    }
    Some((placed, bounds))
}

/// A word ready to draw.
struct Word<'a> {
    entry: &'a WordEntry,
    x: f64,
    y: f64,
    rotate: f64,
    scale: f64,
}

/// Places the words in an area of `width` × `height` whose top left corner is the origin
/// (`WordCloudController.updateElements`), in the order of the spec.
fn place<'a>(
    entries: &'a [WordEntry],
    options: &WordCloudLayout,
    width: f64,
    height: f64,
    m: &TextMeasurer,
) -> Vec<Word<'a>> {
    if !(width > 0.0 && height > 0.0) {
        return Vec::new();
    }
    let mut random = Random(options.seed);
    let mut tags: Vec<Tag<'_>> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| Tag {
            text: &entry.text,
            size: to_int32(entry.size),
            rotate: rotation(options, &mut random),
            index,
        })
        .collect();
    tags.sort_by_key(|tag| std::cmp::Reverse(tag.size));
    let sprites = sprites(&tags, options.padding, MAX_PAINT_WORK, m);

    let mut factor = 1.0;
    let mut work = 0;
    let mut tries = options.max_tries;
    let mut result = (Vec::new(), None);
    while let Some(next) = run(
        &sprites,
        [width * factor, height * factor],
        &mut random,
        &mut work,
    ) {
        // A run cut short by the limit may have placed fewer words than the one before.
        if work < MAX_PLACE_WORK || next.0.len() >= result.0.len() {
            result = next;
        }
        if result.0.len() >= entries.len() || tries == 0 || work >= MAX_PLACE_WORK {
            break;
        }
        tries -= 1;
        factor *= options.scaling_factor;
    }

    let (placed, bounds) = result;
    let scale = match bounds {
        Some(b) if options.fit && b.x1 > b.x0 && b.y1 > b.y0 => {
            (width / f64::from(b.x1 - b.x0)).min(height / f64::from(b.y1 - b.y0))
        }
        _ => 1.0,
    };
    let mut words: Vec<(usize, Word<'a>)> = placed
        .iter()
        .map(|word| {
            let tag = &tags[word.tag];
            (
                tag.index,
                Word {
                    entry: &entries[tag.index],
                    x: scale * f64::from(word.x) + width / 2.0,
                    y: scale * f64::from(word.y) + height / 2.0,
                    rotate: tag.rotate,
                    scale,
                },
            )
        })
        .collect();
    words.sort_by_key(|(index, _)| *index);
    words.into_iter().map(|(_, word)| word).collect()
}

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let ChartKind::WordCloud { entries, layout } = &spec.kind else {
        unreachable!()
    };
    let ink = spec.theme.text_color;
    let mut items = Vec::new();
    // The plugin has no axes to leave room for, so the legend touches the canvas edge and
    // the words get the rest.
    let legend = (spec.legend != LegendPos::None
        && (super::common::has_named_legend_series(spec)
            || super::common::legend_title(spec).is_some()))
    .then(|| super::common::chartjs_series_legend(spec, m, spec.theme.font_size))
    .flatten();
    // Only specs built by hand have a plain title; Chart.js's are drawn around the chart.
    let title_band = match &spec.title {
        Some(title) => {
            items.push(Prim::Text {
                x: spec.width / 2.0,
                y: OUTER_PAD + TITLE_FONT,
                size: TITLE_FONT,
                anchor: Anchor::Middle,
                fill: ink,
                content: title.clone(),
                rotate_deg: None,
            });
            OUTER_PAD + TITLE_BAND
        }
        None => 0.0,
    };
    let (mut left, mut top, mut right, mut bottom) = (0.0, title_band, spec.width, spec.height);
    if let Some(legend) = &legend {
        let thickness = legend.thickness();
        let (inset_left, inset_top, inset_right, inset_bottom) = spec
            .legend_options
            .chartjs
            .as_deref()
            .filter(|_| legend.full_size())
            .map_or((0.0, 0.0, 0.0, 0.0), |options| options.canvas_inset);
        let across = (-inset_left, spec.width + inset_right);
        let down = (title_band - inset_top, spec.height + inset_bottom);
        let (start, span) = match spec.legend {
            LegendPos::Bottom => {
                bottom -= thickness;
                (bottom, across)
            }
            LegendPos::Left => {
                left = thickness;
                (0.0, down)
            }
            LegendPos::Right => {
                right -= thickness;
                (right, down)
            }
            LegendPos::Top | LegendPos::None => {
                top += thickness;
                (title_band, across)
            }
        };
        legend.draw(&mut items, start, span, ink, m);
    }

    for word in place(entries, layout, right - left, bottom - top, m) {
        let size = word.entry.size * word.scale;
        let mut x = left + word.x;
        let mut y = top + word.y;
        if legend.is_some() {
            // Drawing the legend leaves the canvas' `textBaseline` at `middle`, and the
            // plugin draws its words with whatever is set: they sit lower than placed.
            let shift = size * TEXT_BASELINE_RATIO;
            let (sin, cos) = word.rotate.to_radians().sin_cos();
            x -= shift * sin;
            y += shift * cos;
        }
        items.push(Prim::Text {
            x,
            y,
            size,
            anchor: Anchor::Middle,
            fill: word.entry.color.unwrap_or(ink),
            content: word.entry.text.clone(),
            rotate_deg: (word.rotate != 0.0).then_some(word.rotate),
        });
    }

    Scene {
        width: spec.width,
        height: spec.height,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT;
    use crate::frontend::chartjs;
    use serde_json::{Value, json};

    fn entries(words: &[(&str, f64)]) -> Vec<WordEntry> {
        words
            .iter()
            .map(|(text, size)| WordEntry {
                text: (*text).to_string(),
                size: *size,
                color: None,
            })
            .collect()
    }

    fn scene(spec: Value) -> Scene {
        let spec = chartjs::parse(&spec.to_string(), true).unwrap();
        build(&spec, &TextMeasurer::new(TEST_FONT).unwrap())
    }

    fn texts(scene: &Scene) -> Vec<(String, f64, f64, Option<f64>, f64)> {
        scene
            .items
            .iter()
            .filter_map(|item| match item {
                Prim::Text {
                    content,
                    x,
                    y,
                    rotate_deg,
                    size,
                    ..
                } => Some((content.clone(), *x, *y, *rotate_deg, *size)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn random_and_rotation_follow_the_plugin() {
        // Values of the plugin's `rnd(0)` in JavaScript.
        let mut random = Random(0.0);
        assert_eq!(random.next(), 49_297.0 / 233_280.0);
        assert_eq!(random.next(), 165_494.0 / 233_280.0);
        let options = WordCloudLayout::default();
        let mut random = Random(0.0);
        assert_eq!(rotation(&options, &mut random), -90.0);
        assert_eq!(rotation(&options, &mut random), 0.0);
        let still = WordCloudLayout {
            rotation_steps: 1,
            ..WordCloudLayout::default()
        };
        let mut random = Random(0.0);
        assert_eq!(rotation(&still, &mut random), 0.0);
        assert_eq!(random.0, 0.0, "no random number is spent");
    }

    #[test]
    fn to_int32_wraps_like_javascript() {
        assert_eq!(to_int32(-1.9), -1);
        assert_eq!(to_int32(2_147_483_648.0), i32::MIN);
        assert_eq!(to_int32(f64::NAN), 0);
    }

    #[test]
    fn placed_words_share_no_pixel() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let entries = entries(&[
            ("Rust", 60.0),
            ("SVG", 50.0),
            ("Chart", 40.0),
            ("Fast", 30.0),
            ("Safe", 30.0),
            ("Memory", 20.0),
        ]);
        let words = place(&entries, &WordCloudLayout::default(), 500.0, 300.0, &m);
        assert_eq!(words.len(), entries.len());
        let mut canvas = Mask::new(500, 300).unwrap();
        for word in &words {
            let mut own = Mask::new(500, 300).unwrap();
            let start = -m.width(&word.entry.text, word.entry.size as f32) / 2.0;
            for path in glyph_paths(&word.entry.text, word.entry.size as f32, start, &m) {
                own.fill_path(
                    &path,
                    FillRule::Winding,
                    false,
                    Transform::from_translate(word.x as f32, word.y as f32)
                        .pre_concat(Transform::from_rotate(word.rotate as f32)),
                );
            }
            for (all, own) in canvas.data_mut().iter_mut().zip(own.data()) {
                assert!(*all == 0 || *own == 0, "{} overlaps", word.entry.text);
                *all |= own;
            }
        }
    }

    #[test]
    fn words_that_never_fit_are_left_out() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let entries = entries(&[("Enormous", 5000.0), ("Wide enough", 300.0), ("ok", 12.0)]);
        let words = place(&entries, &WordCloudLayout::default(), 100.0, 80.0, &m);
        let texts: Vec<_> = words.iter().map(|word| word.entry.text.as_str()).collect();
        assert_eq!(texts, ["ok"]);
        assert!(place(&entries, &WordCloudLayout::default(), 0.0, 80.0, &m).is_empty());
        assert!(place(&[], &WordCloudLayout::default(), 100.0, 80.0, &m).is_empty());
    }

    #[test]
    fn endless_growth_stops() {
        // The word never gets a sprite, so nothing but the limit ends the tries.
        let scene = scene(json!({
            "type": "wordCloud",
            "data": {"labels": ["Huge"], "datasets": [{
                "data": [5000],
                "autoGrow": {"maxTries": u32::MAX, "scalingFactor": 1.0}
            }]}
        }));
        assert!(texts(&scene).is_empty());
    }

    #[test]
    fn words_without_room_or_size_end_quickly() {
        let words = entries(&[("A", 40.0), ("A", 2_147_483_648.0), ("A", 2_147_483_648.0)]);
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        // A sliver of an area makes the spiral nearly endless.
        for size in [(1e-8, 400.0), (400.0, 1e-8)] {
            let placed = place(&words, &WordCloudLayout::default(), size.0, size.1, &m);
            assert!(placed.is_empty());
        }
        // Turned words of a gigantic size must not wrap into a small box either.
        let turned = WordCloudLayout {
            min_rotation: 33.0,
            max_rotation: 33.0,
            padding: 1e8,
            ..WordCloudLayout::default()
        };
        let huge = entries(&[("abc", 1_073_741_824.0); 100]);
        assert!(place(&huge, &turned, 400.0, 300.0, &m).is_empty());
        // The wrapped sizes are left out.
        let placed = place(&words, &WordCloudLayout::default(), 400.0, 300.0, &m);
        assert_eq!(placed.len(), 1);
    }

    #[test]
    fn painting_the_words_is_bounded() {
        let long = "abcdefghij".repeat(20);
        let words = entries(&[(long.as_str(), 7.0); 500]);
        let tags: Vec<Tag<'_>> = words
            .iter()
            .enumerate()
            .map(|(index, word)| Tag {
                text: &word.text,
                size: 7,
                rotate: 0.0,
                index,
            })
            .collect();
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let drawn = |limit| sprites(&tags, 1.0, limit, &m).iter().flatten().count();
        let (few, more) = (drawn(1e6), drawn(2e6));
        assert!(0 < few && few < more && more < 100, "{few} {more}");
    }

    #[test]
    fn a_plain_title_takes_room() {
        let mut spec = crate::frontend::chartjs::parse(
            r#"{"type":"wordCloud","data":{"labels":["word"],"datasets":[{"data":[40]}]}}"#,
            true,
        )
        .unwrap();
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let plain = texts(&build(&spec, &m));
        spec.title = Some("Title".to_owned());
        let titled = texts(&build(&spec, &m));
        assert_eq!(titled[0].0, "Title");
        assert!(titled[1].2 > plain[0].2);
    }

    #[test]
    fn options_and_seed_reach_the_layout() {
        let spec = |dataset: Value, word: Value| {
            let mut data = json!({"data": [40, 30, 20]});
            data.as_object_mut()
                .unwrap()
                .extend(dataset.as_object().unwrap().clone());
            json!({
                "type": "wordCloud",
                "data": {"labels": ["one", "two", "three"], "datasets": [data]},
                "options": {"elements": {"word": word}},
            })
        };
        let base = texts(&scene(spec(json!({}), json!({}))));
        assert_eq!(base.len(), 3);
        let seeded = texts(&scene(spec(json!({"randomRotationSeed": 7}), json!({}))));
        assert_ne!(base, seeded);
        // A string seed is the sum of its character codes.
        let text = texts(&scene(spec(
            json!({"randomRotationSeed": "\u{3}\u{4}"}),
            json!({}),
        )));
        assert_eq!(seeded, text);
        let turned = texts(&scene(spec(
            json!({"minRotation": 45, "maxRotation": 45}),
            json!({}),
        )));
        assert!(turned.iter().all(|word| word.3 == Some(45.0)));
        let fitted = texts(&scene(spec(
            json!({"fit": true}),
            json!({"rotationSteps": 1}),
        )));
        assert!(fitted[0].4 > 40.0, "{fitted:?}");
        assert!((fitted[0].4 / fitted[1].4 - 40.0 / 30.0).abs() < 1e-9);
    }

    #[test]
    fn a_shown_legend_takes_room_and_lowers_the_words() {
        let spec = |legend: Value| {
            json!({
                "type": "wordCloud", "width": 400, "height": 300,
                "data": {"labels": ["word"], "datasets": [{
                    "label": "DS", "data": [40], "rotationSteps": 1,
                }]},
                "options": {"plugins": {"legend": legend}},
            })
        };
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let words = entries(&[("word", 40.0)]);
        let flat = WordCloudLayout {
            rotation_steps: 1,
            ..WordCloudLayout::default()
        };
        let hidden = texts(&scene(spec(json!({"display": false}))));
        let expected = &place(&words, &flat, 400.0, 300.0, &m)[0];
        assert_eq!((hidden[0].1, hidden[0].2), (expected.x, expected.y));
        // The box of a one-line legend: 12 px entry, 10 px padding, 10 px more.
        let shown = texts(&scene(spec(json!({}))));
        assert_eq!(shown[0].0, "DS");
        let expected = &place(&words, &flat, 400.0, 268.0, &m)[0];
        assert_eq!(shown[1].1, expected.x);
        assert!((shown[1].2 - (32.0 + expected.y + 40.0 * TEXT_BASELINE_RATIO)).abs() < 1e-9);
    }
}
