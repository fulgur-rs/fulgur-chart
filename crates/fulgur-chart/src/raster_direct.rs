//! Scene → PNG の直接描画（SVG 文字列を経由しない）。
//! tiny-skia でプリミティブを直描きし、テキストは計測と同じ shodo のシェーピング結果の
//! グリフ配置で、skrifa から取ったグリフ輪郭をパスに変換して描く。
//!
//! ## SVG 経由との違い
//! - SVG 文字列と SVG パーサ（かつての usvg/resvg 経路）を排除。依存自体からも除去済みで、
//!   この経路は tiny-skia と shodo/skrifa のみに依存する。
//! - アンチエイリアスは tiny-skia 直描きの AA になるため、SVG 経由と画素単位では一致しない。
//! - テキスト描画品質は SVG パーサ経由と実用上同等（グリフ輪郭ベース）。
//!
//! ## 制約
//! - Prim::Path の d 文字列は M/L/C/A/Z コマンドのみを含む前提（レイアウト生成コードの不変条件）。
//! - 未知コマンドのパスは無描画でスキップ（エラー伝播しない）。

#[cfg(any(test, feature = "raster-metrics"))]
mod metrics;

use std::collections::HashMap;
use std::f64::consts::PI;

use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, ImageEncoder};
use skrifa::MetadataProvider;
use skrifa::outline::{DrawSettings, OutlinePen};
use tiny_skia::{
    self, FillRule, Mask, Paint, PathBuilder, PathSegment, Pixmap, Point, Rect, Stroke, Transform,
};

/// (font blob id, face index, glyph id, 可変軸の正規化座標)→ 正規化グリフパス。
type GlyphPaths = HashMap<(u64, u32, u32, Vec<i16>), Option<tiny_skia::Path>>;

/// Per-render text state: the glyph outline cache and what is left of the text shadow
/// budget.
struct GlyphCache {
    glyphs: GlyphPaths,
    /// Pixels the text shadow buffers of this render may still use.
    shadow_pixels: u64,
}

impl Default for GlyphCache {
    fn default() -> Self {
        Self {
            glyphs: HashMap::new(),
            shadow_pixels: MAX_TEXT_SHADOW_PIXELS,
        }
    }
}

/// Most pixels the text shadow buffers of one render may cover in total. Each shadow is
/// drawn and blurred in a buffer around its text; past the budget, further shadows are
/// left out, so many large blurs cannot make a render slow or memory hungry.
const MAX_TEXT_SHADOW_PIXELS: u64 = 64_000_000;

#[cfg(feature = "default-font")]
use crate::font::DEFAULT_FONT;
use crate::guard::MAX_SAFE_DEVICE_CIRCLE_COORD_PX;
use crate::ir::Color;
use crate::scene::{Anchor, ClipRect, LineCap, LineJoin, Prim, Scene, visit_prims};

type ClipMaskKey = (u64, u64, u64, u64, u32, u32);

/// PNG 出力の最大ピクセル面積(幅 × 高さ)。
/// scale 適用後のピクセル数がこれを超えると OOM のリスクがあるため Err とする。
/// 64M px ≒ 8000×8000 → raw RGBA で約 256 MB。PNG は demultiply を in-place で行い
/// 別バッファを確保しないため、ピークは pixmap 1 枚分(≈256 MB)に収まる
/// (→ [`demultiply_in_place`])。
const MAX_PNG_AREA_PIXELS: u64 = 64_000_000;

/// Maximum additional memory reserved for the clip masks one draw needs at once.
/// A tiny-skia mask stores one byte per output pixel, and nested clipped groups
/// retain their inherited masks while rendering their children. Clipped paths and
/// circles use one more cached mask (plus a combined mask under a clipped group), so
/// they are counted in the same budget (FCHART-19, FCHART-20).
///
/// The clipped-primitive mask cache may additionally retain up to
/// [`MAX_CLIP_MASK_CACHE_EXTRA_BYTES`] of masks for earlier clip rectangles, which is a
/// separate allowance. The clip masks this module retains therefore stay below
/// `MAX_GROUP_CLIP_MASK_BYTES + MAX_CLIP_MASK_CACHE_EXTRA_BYTES` (80 MB). This is a bound
/// on retained masks only, not on total memory: while a mask is being built, tiny-skia's
/// `Mask::intersect_path` briefly allocates a temporary mask of the same size, which is
/// not counted here.
const MAX_GROUP_CLIP_MASK_BYTES: u64 = 64_000_000;

/// Maximum distinct glyph outlines kept in the per-render raster glyph cache.
const MAX_GLYPH_CACHE_ENTRIES: usize = 2_048;

/// Glyph outlines with more points than this are drawn without being cached.
const MAX_CACHED_GLYPH_PATH_POINTS: usize = 4_096;

/// Extra bytes the clipped-primitive mask cache may keep beyond its first mask, on top of
/// [`MAX_GROUP_CLIP_MASK_BYTES`]. The cache is cleared once it would exceed this, so many
/// distinct clip rectangles cannot each retain a full-canvas mask.
const MAX_CLIP_MASK_CACHE_EXTRA_BYTES: u64 = 16_000_000;

/// WebP 出力の最大ピクセル面積(幅 × 高さ)。
///
/// WebP ロスレスのエンコードは、pixmap(in-place demultiply 済み, area×4)を生かした
/// まま `image_webp` 0.2.4 が次の 2 つをさらに確保するため、ピークは raw フレームの
/// 約 3 倍になりうる:
/// 1. 入力の可変複製 — `encode_frame` が `data.to_vec()` してロスレス変換を
///    in-place で行う(encoder.rs:443)。area×4。
/// 2. エンコード出力 — RIFF はチャンクサイズをデータの前に書くため、VP8L チャンク
///    全体を内部 Vec に貯めてから writer へ出す(encoder.rs:674-686)。圧縮しにくい
///    コンテンツでは output ≈ 入力サイズに迫る。最悪 area×4。
///
/// 実測(圧縮不能 RGBA): area=32M で約 369 MB。約 256 MB 予算に収めるには面積上限を
/// PNG の 1/3 にする(pixmap + 入力複製 + 出力 ≈ 3×area×4 ≦ 256 MB)。
/// 実測: area=21.3M で約 247 MB。21.3M px ≒ 4618×4618。
///
/// これはライブラリ既定の hard backstop。サーバ等が独自の(より厳しい)面積予算を
/// 設定する際の基準値として参照できるよう公開する。
pub const MAX_WEBP_AREA_PIXELS: u64 = MAX_PNG_AREA_PIXELS / 3;

/// WebP lossless の軸ごとの上限。
const MAX_WEBP_AXIS: u32 = 16_384;

/// ラスタ出力の上限(面積・軸)とエラーメッセージ接頭辞をフォーマットごとに束ねる。
///
/// PNG と WebP では許容できる面積予算が異なる(WebP はエンコーダ内部バッファぶん
/// 厳しい)。フォーマット固有の検証関数を別に持つとガードが 2 箇所に分かれてドリフト
/// するため、上限値をデータとして [`scene_to_pixmap`] の単一ガードへ渡し、pixmap
/// 確保前に同一ロジックで弾く。
struct RasterLimits {
    /// scale 適用後の最大ピクセル面積。
    max_area: u64,
    /// 軸ごとの最大ピクセル数。`None` なら軸チェックなし(PNG)。
    max_axis: Option<u32>,
    /// エラーメッセージ接頭辞("raster" / "WebP")。PNG/WebP 経路を区別する。
    output: &'static str,
}

/// PNG 経路の上限。軸制約はなく、面積のみ [`MAX_PNG_AREA_PIXELS`] で弾く。
const PNG_LIMITS: RasterLimits = RasterLimits {
    max_area: MAX_PNG_AREA_PIXELS,
    max_axis: None,
    output: "raster",
};

/// WebP 経路の上限。軸 [`MAX_WEBP_AXIS`]・面積 [`MAX_WEBP_AREA_PIXELS`] の両方で弾く。
const WEBP_LIMITS: RasterLimits = RasterLimits {
    max_area: MAX_WEBP_AREA_PIXELS,
    max_axis: Some(MAX_WEBP_AXIS),
    output: "WebP",
};

impl RasterLimits {
    /// scale 適用後の寸法を pixmap 確保前に検証する(軸 → 面積の順)。
    fn check(&self, w: u32, h: u32, area: u64) -> Result<(), String> {
        if let Some(max_axis) = self.max_axis
            && (w > max_axis || h > max_axis)
        {
            return Err(format!(
                "{} output {w}×{h} px exceeds the per-axis limit of {max_axis} px",
                self.output
            ));
        }
        if area > self.max_area {
            return Err(format!(
                "{} output {w}×{h} px ({area} pixels) exceeds the area limit of {} px",
                self.output, self.max_area
            ));
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// 公開エントリポイント
// ---------------------------------------------------------------------------

/// PNG エンコードの圧縮プリセット。速度↔サイズのトレードオフを選ぶ。
///
/// いずれも可逆(同一ピクセル)・決定的。既定は `Balanced`(高速のままサイズを大幅削減)で、
/// `render_chart_to_png` はこれを使う。`High` は tiny-skia の `encode_png()` と
/// 同じ設定で、出力もバイト一致する。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PngCompression {
    /// fdeflate(Fast) + Sub フィルタ。最速・最大サイズ。
    Fast,
    /// fdeflate(Fast) + 適応フィルタ。高速のままサイズを大幅に削減する(既定)。
    #[default]
    Balanced,
    /// zlib(Level 6) + 適応フィルタ。最小サイズ。最も遅い。tiny-skia 既定と同一出力。
    High,
}

impl PngCompression {
    /// `(DEFLATE 圧縮方式, フィルタ)` へ落とす。
    ///
    /// png の簡易設定(`png::Compression`)は版によって対応する方式とフィルタが変わるため、
    /// 方式を直接指定する。
    fn params(self) -> (png::DeflateCompression, png::Filter) {
        match self {
            Self::Fast => (png::DeflateCompression::FdeflateUltraFast, png::Filter::Sub),
            Self::Balanced => (
                png::DeflateCompression::FdeflateUltraFast,
                png::Filter::Adaptive,
            ),
            Self::High => (png::DeflateCompression::Level(6), png::Filter::Adaptive),
        }
    }
}

/// ChartSpec を PNG バイト列に直接ラスタライズする。
///
/// SVG 文字列を経由しないため、SVG 経由と画素単位では一致しない。
/// 決定論性（同一入力 → 同一出力）は保証する。圧縮は既定の
/// [`PngCompression::Balanced`]（高速のままサイズを大幅削減、ロスレス）。
/// 最速の `Fast` や最小サイズの `High` を選びたい場合は
/// [`render_chart_to_png_with`] を使う。
pub fn render_chart_to_png(
    spec: &crate::ir::ChartSpec,
    scale: f32,
    font_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    render_chart_to_png_with(spec, scale, font_bytes, PngCompression::default())
}

/// 圧縮プリセットを指定して ChartSpec を PNG バイト列にラスタライズする。
///
/// 全プリセットで描画ピクセルは同一(可逆)・決定的。サイズと速度のみ異なる。
pub fn render_chart_to_png_with(
    spec: &crate::ir::ChartSpec,
    scale: f32,
    font_bytes: &[u8],
    compression: PngCompression,
) -> Result<Vec<u8>, String> {
    render_chart_to_png_with_options(
        spec,
        scale,
        font_bytes,
        &crate::guard::InputLimits::default(),
        compression,
    )
}

/// 入力上限を指定して ChartSpec を PNG バイト列に直接ラスタライズする。
///
/// 描画前に、指定フォントの計測器で [`crate::guard::validate_spec_with_measurer`]
/// による全入力 policy の検証とマーカー半径安全性検証を行う。固定の PNG ピクセル面積
/// hard stop は別途必ず適用され、`limits` では緩和できない。
/// 圧縮は [`PngCompression::Balanced`] を使う。
pub fn render_chart_to_png_with_limits(
    spec: &crate::ir::ChartSpec,
    scale: f32,
    font_bytes: &[u8],
    limits: &crate::guard::InputLimits,
) -> Result<Vec<u8>, String> {
    render_chart_to_png_with_options(spec, scale, font_bytes, limits, PngCompression::default())
}

fn render_chart_to_png_with_options(
    spec: &crate::ir::ChartSpec,
    scale: f32,
    font_bytes: &[u8],
    limits: &crate::guard::InputLimits,
    compression: PngCompression,
) -> Result<Vec<u8>, String> {
    validate_raster_chart_kind(spec)?;
    // 計測と描画で同じコンテキスト(シェーピングキャッシュ)を使う。
    let measurer = crate::text::TextMeasurer::new(font_bytes)
        .map_err(|e| format!("font parse failed: {e}"))?;
    let selected_font_family = crate::font::family_name(font_bytes);
    validate_vega_text_font_families(spec, selected_font_family.as_deref())?;
    // 公開 render API は未検証の ChartSpec を受け得るため、CLI/bindings と同じ
    // 全入力 policy をここでも必ず適用する（FCHART-15）。
    crate::guard::validate_spec_before_layout(spec, limits, &measurer)?;
    crate::guard::validate_marker_radii(spec)?;
    let scene = crate::layout::build_scene_checked_with_limits(spec, &measurer, limits)?;
    let miter_limit = crate::layout::common::stroke_miter_limit(spec) as f32;
    scene_to_png_with_face(&scene, scale, &measurer, compression, miter_limit)
}

/// ChartSpec を PNG バイト列に直接ラスタライズする（デフォルトフォント）。
#[cfg(feature = "default-font")]
pub fn render_chart_to_png_default(
    spec: &crate::ir::ChartSpec,
    scale: f32,
) -> Result<Vec<u8>, String> {
    render_chart_to_png(spec, scale, DEFAULT_FONT)
}

/// ChartSpec を WebP バイト列に直接ラスタライズする（ロスレス）。
///
/// SVG 文字列を経由しない。決定論性（同一入力 → 同一出力）を保証する。
pub fn render_chart_to_webp(
    spec: &crate::ir::ChartSpec,
    scale: f32,
    font_bytes: &[u8],
) -> Result<Vec<u8>, String> {
    render_chart_to_webp_with_limits(
        spec,
        scale,
        font_bytes,
        &crate::guard::InputLimits::default(),
    )
}

/// 入力上限を指定して ChartSpec を WebP バイト列に直接ラスタライズする（ロスレス）。
///
/// 描画前に、指定フォントの計測器で [`crate::guard::validate_spec_with_measurer`]
/// による全入力 policy の検証とマーカー半径安全性検証を行う。固定の WebP
/// ピクセル面積・軸ごとの hard stop は別途必ず適用され、`limits` では緩和できない。
pub fn render_chart_to_webp_with_limits(
    spec: &crate::ir::ChartSpec,
    scale: f32,
    font_bytes: &[u8],
    limits: &crate::guard::InputLimits,
) -> Result<Vec<u8>, String> {
    validate_raster_chart_kind(spec)?;
    // 計測と描画で同じコンテキスト(シェーピングキャッシュ)を使う。
    let measurer = crate::text::TextMeasurer::new(font_bytes)
        .map_err(|e| format!("font parse failed: {e}"))?;
    let selected_font_family = crate::font::family_name(font_bytes);
    validate_vega_text_font_families(spec, selected_font_family.as_deref())?;
    // 公開 render API は未検証の ChartSpec を受け得るため、CLI/bindings と同じ
    // 全入力 policy をここでも必ず適用する（FCHART-15）。
    crate::guard::validate_spec_before_layout(spec, limits, &measurer)?;
    crate::guard::validate_marker_radii(spec)?;
    let scene = crate::layout::build_scene_checked_with_limits(spec, &measurer, limits)?;
    // WebP 専用の上限(軸・面積)で pixmap 確保前に弾き OOM を防ぐ(→ WEBP_LIMITS)。
    let miter_limit = crate::layout::common::stroke_miter_limit(spec) as f32;
    let mut pixmap = scene_to_pixmap_with(
        &scene,
        scale,
        &measurer,
        &WEBP_LIMITS,
        STAMP_MIN_RUN,
        miter_limit,
    )?;

    // WebPEncoder は straight alpha を要求する。全画素 α==255 が保証される
    // (不透明背景・完全被覆)ときは premult==straight のため demultiply を省く。
    // それ以外は in-place で straight 化する(別バッファを確保しない)。
    if !all_pixels_opaque(&scene, &pixmap, scale) {
        demultiply_in_place(&mut pixmap);
    }

    encode_pixmap_webp(&pixmap)
}

/// Raster text uses the supplied font face directly, so an explicit Vega-Lite font family must
/// identify that face. The bundled Noto Sans JP face also serves the conventional sans-serif alias.
fn validate_vega_text_font_families(
    spec: &crate::ir::ChartSpec,
    selected_family: Option<&str>,
) -> Result<(), String> {
    use crate::ir::{ChartKind, VegaCompositionNode, VegaTextData};

    fn validate_family(requested: Option<&str>, selected: Option<&str>) -> Result<(), String> {
        let Some(requested) = requested else {
            return Ok(());
        };
        let requested = requested.trim();
        let matches_face = selected.is_some_and(|selected| {
            requested.eq_ignore_ascii_case(selected)
                || (requested.eq_ignore_ascii_case("sans-serif")
                    && selected.eq_ignore_ascii_case(crate::font::DEFAULT_FAMILY))
        });
        if matches_face {
            Ok(())
        } else {
            Err(format!(
                "raster Vega-Lite text font family {requested:?} does not match supplied font family {:?}",
                selected.unwrap_or("unknown")
            ))
        }
    }

    fn validate_marks(data: &VegaTextData, selected: Option<&str>) -> Result<(), String> {
        for mark in &data.marks {
            validate_family(mark.font_family.as_deref(), selected)?;
        }
        Ok(())
    }

    let mut specs = vec![spec];
    let mut nodes = Vec::new();
    while let Some(spec) = specs.pop() {
        match &spec.kind {
            ChartKind::VegaText(data) => validate_marks(data, selected_family)?,
            ChartKind::VegaComposition(root) => {
                nodes.push(root.as_ref());
                while let Some(node) = nodes.pop() {
                    match node {
                        VegaCompositionNode::Unit(leaf) => specs.push(&leaf.spec),
                        VegaCompositionNode::Layer(layer) => nodes.extend(&layer.children),
                        VegaCompositionNode::Concat(concat) => nodes.extend(&concat.children),
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// straight RGBA8 の Pixmap をロスレス WebP バイト列へエンコードする。
/// `render_chart_to_webp` と回帰テストで共有する（DRY）。
fn encode_pixmap_webp(pixmap: &Pixmap) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    WebPEncoder::new_lossless(&mut buf)
        .write_image(
            pixmap.data(),
            pixmap.width(),
            pixmap.height(),
            ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("WebP encode failed: {e}"))?;
    Ok(buf)
}

/// Scene を PNG バイト列に直接ラスタライズする。
///
/// `scale` が 0 以下または非有限の場合は 1.0 にフォールバックする。
pub fn scene_to_png(scene: &Scene, scale: f32, font_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let face = crate::text::TextMeasurer::new(font_bytes)
        .map_err(|e| format!("font parse failed: {e}"))?;
    scene_to_png_with_face(
        scene,
        scale,
        &face,
        PngCompression::default(),
        SVG_MITER_LIMIT,
    )
}

// ---------------------------------------------------------------------------
// 内部実装
// ---------------------------------------------------------------------------

/// stamp cache を使う最小連続マーカー数。これ未満の uniform circle run は
/// per-prim 描画にフォールバックする。実測 break-even ~66(stroke込み)、tunable、
/// bench で再確認(Task 6)。`usize::MAX` で stamping を無効化(= pure fill_path)できる。
const STAMP_MIN_RUN: usize = 128;

/// stamp 化するマーカーの device 半径上限(px)。これを超える大きなマーカーは stamp 1 枚が
/// 巨大化して OOM/`Pixmap::new` 失敗を招くため per-prim にフォールバックする(per-prim は
/// 円をキャンバスにクリップして描くので安全)。通常マーカー(r_dev 3〜6)には無影響で、
/// 病的な巨大半径/スケールのみガードする。
const STAMP_MAX_DEVICE_R: f64 = 64.0;

fn validate_clipped_path_device_bounds(scene: &Scene, scale: f32) -> Result<(), String> {
    // A miter tip reaches half the stroke width times the miter limit, 10 at most (Chart.js).
    const MAX_MITER_STROKE_EXTENSION: f64 = 5.0;
    let scale = scale as f64;
    let mut error = None;
    visit_prims(
        &scene.items,
        0.0,
        0.0,
        &mut |prim, translate_x, translate_y| {
            if error.is_some() {
                return;
            }
            let mut check_extent = |extent: f64, subject: &str| {
                if !extent.is_finite() || extent > MAX_SAFE_DEVICE_CIRCLE_COORD_PX {
                    error = Some(format!(
                        "raster {subject} device bounds exceed safe coordinate limit of {:.0} px",
                        MAX_SAFE_DEVICE_CIRCLE_COORD_PX
                    ));
                }
            };
            match prim {
                Prim::ClippedPath {
                    d,
                    stroke,
                    stroke_width,
                    clip,
                    ..
                } => {
                    let Some(path) = parse_path_data(d) else {
                        return;
                    };
                    let bounds = path.bounds();
                    let path_extent = [
                        f64::from(bounds.left()) + translate_x,
                        f64::from(bounds.top()) + translate_y,
                        f64::from(bounds.right()) + translate_x,
                        f64::from(bounds.bottom()) + translate_y,
                    ]
                    .into_iter()
                    .map(f64::abs)
                    .fold(0.0_f64, f64::max);
                    let stroke_extent = if stroke.is_some() {
                        if !stroke_width.is_finite() {
                            check_extent(f64::INFINITY, "clipped path");
                            return;
                        }
                        stroke_width.max(0.0) * MAX_MITER_STROKE_EXTENSION
                    } else {
                        0.0
                    };
                    let clip_extent = [
                        clip.x + translate_x,
                        clip.y + translate_y,
                        clip.x + clip.w + translate_x,
                        clip.y + clip.h + translate_y,
                    ]
                    .into_iter()
                    .map(f64::abs)
                    .fold(0.0_f64, f64::max);
                    check_extent(
                        (path_extent + stroke_extent).max(clip_extent) * scale,
                        "clipped path",
                    );
                }
                Prim::Group {
                    clip: Some(clip), ..
                } => {
                    // Group clip rectangles are transformed with the group and are also sent to
                    // tiny-skia's scan converter as mask paths.
                    let clip_extent = [
                        clip.x + translate_x,
                        clip.y + translate_y,
                        clip.x + clip.w + translate_x,
                        clip.y + clip.h + translate_y,
                    ]
                    .into_iter()
                    .map(f64::abs)
                    .fold(0.0_f64, f64::max);
                    check_extent(clip_extent * scale, "group clip");
                }
                _ => {}
            }
        },
    );
    error.map_or(Ok(()), Err)
}

fn validate_circle_device_bounds(scene: &Scene, scale: f32) -> Result<(), String> {
    let scale = scale as f64;
    let mut error = None;
    visit_prims(
        &scene.items,
        0.0,
        0.0,
        &mut |prim, translate_x, translate_y| {
            if error.is_some() {
                return;
            }
            let (cx, cy, r, stroke_width, clip) = match prim {
                Prim::Circle {
                    cx,
                    cy,
                    r,
                    stroke_width,
                    ..
                } => (cx, cy, r, stroke_width, None),
                Prim::ClippedCircle {
                    cx,
                    cy,
                    r,
                    stroke_width,
                    clip,
                    ..
                } => (cx, cy, r, stroke_width, Some(clip.as_ref())),
                _ => return,
            };
            // tiny-skia の from_circle が従来どおり無描画にする入力はここでは policy
            // error に変えない。r==0 は正の stroke で点を描き得るため検証対象。
            if !cx.is_finite() || !cy.is_finite() || !r.is_finite() || *r < 0.0 {
                return;
            }
            let half_stroke = if *stroke_width > 0.0 {
                *stroke_width / 2.0
            } else {
                0.0
            };
            let extent = *r + half_stroke;
            let clip_extent = clip.map_or(0.0, |clip| {
                [
                    clip.x + translate_x,
                    clip.y + translate_y,
                    clip.x + clip.w + translate_x,
                    clip.y + clip.h + translate_y,
                ]
                .into_iter()
                .map(f64::abs)
                .fold(0.0_f64, f64::max)
            });
            let max_device_coord =
                ((cx + translate_x).abs().max((cy + translate_y).abs()) + extent).max(clip_extent)
                    * scale;
            if !max_device_coord.is_finite() || max_device_coord > MAX_SAFE_DEVICE_CIRCLE_COORD_PX {
                error = Some(format!(
                    "raster circle device bounds exceed safe coordinate limit of {:.0} px",
                    MAX_SAFE_DEVICE_CIRCLE_COORD_PX
                ));
            }
        },
    );
    error.map_or(Ok(()), Err)
}

#[cfg(test)]
/// Scene を RGBA Pixmap にラスタライズする（PNG/WebP 共通）。
fn scene_to_pixmap(
    scene: &Scene,
    scale: f32,
    face: &crate::text::TextMeasurer<'_>,
    limits: &RasterLimits,
) -> Result<Pixmap, String> {
    scene_to_pixmap_with(scene, scale, face, limits, STAMP_MIN_RUN, SVG_MITER_LIMIT)
}

/// `scene_to_pixmap` の本体。`min_run` で stamp cache を使う最小 run 長を指定する。
/// `min_run = usize::MAX` で stamping を無効化し、全マーカーを per-prim
/// (`render_prim` → `fill_path`/`stroke_path`)で描く。テストはこれを参照出力に使う。
fn scene_to_pixmap_with(
    scene: &Scene,
    scale: f32,
    face: &crate::text::TextMeasurer<'_>,
    limits: &RasterLimits,
    min_run: usize,
    miter_limit: f32,
) -> Result<Pixmap, String> {
    validate_raster_supported_prims(&scene.items)?;
    // scale が 0 以下/非有限なら 1.0 にフォールバック。+Inf 等は u32 で飽和し、
    // 続く limits.check が pixmap を確保する前に弾く。
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let (w, h) = crate::layout::ChartSize {
        width: scene.width,
        height: scene.height,
    }
    .pixel_dimensions(scale);
    let area = w as u64 * h as u64;
    limits.check(w, h, area)?;
    check_group_clip_mask_budget(&scene.items, w, h, area, limits)?;
    validate_circle_device_bounds(scene, scale)?;
    validate_clipped_path_device_bounds(scene, scale)?;

    #[cfg(feature = "raster-metrics")]
    if std::env::var_os("FULGUR_RASTER_METRICS").is_some() {
        metrics::measure(&scene.items, w, h, scale, min_run, miter_limit).report();
    }

    let mut pixmap = Pixmap::new(w, h)
        .ok_or_else(|| format!("Pixmap allocation failed: invalid dimensions {w}x{h}"))?;

    let transform = Transform::from_scale(scale, scale);
    let mut glyph_cache = GlyphCache {
        // Shadow buffers may cover the canvas a few times over, never more than the cap.
        shadow_pixels: MAX_TEXT_SHADOW_PIXELS.min(4 * u64::from(w) * u64::from(h)),
        ..GlyphCache::default()
    };
    let mut clip_masks: HashMap<ClipMaskKey, Mask> = HashMap::new();
    render_items(
        &mut pixmap,
        &scene.items,
        transform,
        None,
        None,
        face,
        &mut glyph_cache,
        &mut clip_masks,
        min_run,
        StrokeCapJoin {
            miter_limit,
            ..StrokeCapJoin::default()
        },
    );

    Ok(pixmap)
}

fn validate_raster_supported_prims(items: &[Prim]) -> Result<(), String> {
    for item in items {
        match item {
            Prim::Image { .. } => {
                return Err(
                    "PNG and WebP rendering does not support Vega-Lite image marks; use SVG output"
                        .to_string(),
                );
            }
            Prim::Group { children, .. } | Prim::StrokeStyle { children, .. } => {
                validate_raster_supported_prims(children)?
            }
            Prim::Shadow(shadow) => validate_raster_supported_prims(&shadow.children)?,
            _ => {}
        }
    }
    Ok(())
}

fn check_group_clip_mask_budget(
    items: &[Prim],
    width: u32,
    height: u32,
    area: u64,
    limits: &RasterLimits,
) -> Result<(), String> {
    fn max_nested_clipped_group_depth(items: &[Prim]) -> u64 {
        items
            .iter()
            .map(|item| match item {
                Prim::Group { clip, children, .. } => {
                    let own_mask = u64::from(clip.is_some());
                    max_nested_clipped_group_depth(children).saturating_add(own_mask)
                }
                Prim::StrokeStyle { children, .. } => max_nested_clipped_group_depth(children),
                Prim::Shadow(shadow) => max_nested_clipped_group_depth(&shadow.children),
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }

    /// Returns (has clipped primitive, has clipped primitive under a clipped group).
    fn clipped_primitive_masks(items: &[Prim], under_group_clip: bool) -> (bool, bool) {
        let mut found = (false, false);
        for item in items {
            match item {
                Prim::ClippedPath { .. } | Prim::ClippedCircle { .. } => {
                    found.0 = true;
                    found.1 |= under_group_clip;
                }
                Prim::Group { clip, children, .. } => {
                    let child =
                        clipped_primitive_masks(children, under_group_clip || clip.is_some());
                    found.0 |= child.0;
                    found.1 |= child.1;
                }
                Prim::StrokeStyle { children, .. } => {
                    let child = clipped_primitive_masks(children, under_group_clip);
                    found.0 |= child.0;
                    found.1 |= child.1;
                }
                Prim::Shadow(shadow) => {
                    let child = clipped_primitive_masks(&shadow.children, under_group_clip);
                    found.0 |= child.0;
                    found.1 |= child.1;
                }
                _ => {}
            }
            if found.1 {
                break;
            }
        }
        found
    }

    let depth = max_nested_clipped_group_depth(items);
    let (has_clipped, has_combined) = clipped_primitive_masks(items, false);
    let mask_count = depth
        .saturating_add(u64::from(has_clipped))
        .saturating_add(u64::from(has_combined));
    let required_bytes = area.saturating_mul(mask_count);
    if required_bytes > MAX_GROUP_CLIP_MASK_BYTES {
        return Err(format!(
            "{} output {width}×{height} px with {depth} nested group clips requires {required_bytes} bytes of clip masks, exceeding the {MAX_GROUP_CLIP_MASK_BYTES}-byte limit",
            limits.output
        ));
    }
    Ok(())
}

/// Drops cached clip masks before adding a new one when the cache would exceed its budget.
fn evict_clip_masks_for(
    clip_masks: &mut HashMap<ClipMaskKey, Mask>,
    key: &ClipMaskKey,
    pixmap: &Pixmap,
) {
    if clip_masks.is_empty() || clip_masks.contains_key(key) {
        return;
    }
    let mask_bytes = u64::from(pixmap.width()) * u64::from(pixmap.height());
    let max_masks = 1 + clip_mask_cache_extra_bytes() / mask_bytes.max(1);
    if clip_masks.len() as u64 >= max_masks {
        clip_masks.clear();
        #[cfg(test)]
        CLIP_MASK_EVICTIONS.with(|count| count.set(count.get() + 1));
    }
}

#[cfg(not(test))]
fn clip_mask_cache_extra_bytes() -> u64 {
    MAX_CLIP_MASK_CACHE_EXTRA_BYTES
}

#[cfg(test)]
thread_local! {
    static CLIP_MASK_CACHE_EXTRA_OVERRIDE: std::cell::Cell<Option<u64>> =
        const { std::cell::Cell::new(None) };
    static CLIP_MASK_EVICTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
fn clip_mask_cache_extra_bytes() -> u64 {
    CLIP_MASK_CACHE_EXTRA_OVERRIDE
        .with(|value| value.get())
        .unwrap_or(MAX_CLIP_MASK_CACHE_EXTRA_BYTES)
}

fn validate_raster_chart_kind(spec: &crate::ir::ChartSpec) -> Result<(), String> {
    fn contains_image(node: &crate::ir::VegaCompositionNode) -> bool {
        match node {
            crate::ir::VegaCompositionNode::Unit(leaf) => {
                matches!(leaf.spec.kind, crate::ir::ChartKind::VegaImage(_))
            }
            crate::ir::VegaCompositionNode::Layer(layer) => {
                layer.children.iter().any(contains_image)
            }
            crate::ir::VegaCompositionNode::Concat(concat) => {
                concat.children.iter().any(contains_image)
            }
        }
    }
    if matches!(&spec.kind, crate::ir::ChartKind::VegaImage(_))
        || matches!(&spec.kind, crate::ir::ChartKind::VegaComposition(root) if contains_image(root))
    {
        return Err(
            "PNG and WebP rendering does not support Vega-Lite image marks; use SVG output"
                .to_string(),
        );
    }
    Ok(())
}

fn bold_weight(font_weight: Option<&str>) -> bool {
    font_weight.is_some_and(|weight| {
        weight.eq_ignore_ascii_case("bold")
            || weight.eq_ignore_ascii_case("bolder")
            || weight.parse::<f32>().is_ok_and(|weight| weight >= 600.0)
    })
}

fn clip_mask_key(clip: &ClipRect, transform: Transform) -> ClipMaskKey {
    (
        clip.x.to_bits(),
        clip.y.to_bits(),
        clip.w.to_bits(),
        clip.h.to_bits(),
        transform.tx.to_bits(),
        transform.ty.to_bits(),
    )
}

fn stampable_circle(item: &Prim, transform: Transform) -> bool {
    matches!(item, Prim::Circle {r,stroke_width,..} if *r > 0.0
        && (*r + stroke_width.max(0.0) / 2.0) * f64::from(transform.get_scale().0) <= STAMP_MAX_DEVICE_R)
}

#[allow(clippy::too_many_arguments)]
fn render_items(
    pixmap: &mut Pixmap,
    items: &[Prim],
    transform: Transform,
    inherited_clip: Option<&Mask>,
    inherited_clip_bounds: Option<DeviceClipBounds>,
    face: &crate::text::TextMeasurer<'_>,
    glyph_cache: &mut GlyphCache,
    clip_masks: &mut HashMap<ClipMaskKey, Mask>,
    min_run: usize,
    cap_join: StrokeCapJoin,
) {
    let mut index = 0;
    while index < items.len() {
        match &items[index] {
            Prim::StrokeStyle {
                cap,
                join,
                children,
            } => {
                render_items(
                    pixmap,
                    children,
                    transform,
                    inherited_clip,
                    inherited_clip_bounds,
                    face,
                    glyph_cache,
                    clip_masks,
                    min_run,
                    StrokeCapJoin {
                        cap: *cap,
                        join: *join,
                        ..cap_join
                    },
                );
                index += 1;
            }
            Prim::Group {
                translate_x,
                translate_y,
                clip,
                children,
            } => {
                let child_transform =
                    transform.pre_translate(*translate_x as f32, *translate_y as f32);
                if let Some(clip) = clip {
                    if let Some(mask) =
                        group_clip_mask(pixmap, clip, child_transform, inherited_clip)
                    {
                        let child_clip_bounds =
                            device_clip_bounds(clip, child_transform).and_then(|child| {
                                inherited_clip_bounds
                                    .map_or(Some(child), |parent| parent.intersection(child))
                            });
                        render_items(
                            pixmap,
                            children,
                            child_transform,
                            Some(&mask),
                            child_clip_bounds,
                            face,
                            glyph_cache,
                            clip_masks,
                            min_run,
                            cap_join,
                        );
                    }
                } else {
                    render_items(
                        pixmap,
                        children,
                        child_transform,
                        inherited_clip,
                        inherited_clip_bounds,
                        face,
                        glyph_cache,
                        clip_masks,
                        min_run,
                        cap_join,
                    );
                }
                index += 1;
            }
            Prim::Shadow(shadow) => {
                draw_shadow(
                    pixmap,
                    shadow,
                    transform,
                    inherited_clip,
                    face,
                    glyph_cache,
                    clip_masks,
                    min_run,
                    cap_join,
                );
                index += 1;
            }
            _ => {
                let run = uniform_circle_run_len(items, index);
                // Group clipping is applied per primitive. For an unclipped group, translated
                // centers still enter the existing stamp path in device coordinates.
                let stampable = inherited_clip.is_none()
                    && run >= min_run
                    && stampable_circle(&items[index], transform);
                if stampable {
                    if let Prim::Circle {
                        r,
                        fill,
                        stroke,
                        stroke_width,
                        ..
                    } = &items[index]
                    {
                        let key = MarkerKey {
                            r: *r,
                            fill: *fill,
                            stroke: *stroke,
                            stroke_width: *stroke_width,
                        };
                        let scale = transform.get_scale().0;
                        let set = build_stamp_set(&key, scale);
                        for item in &items[index..index + run] {
                            if let Prim::Circle { cx, cy, .. } = item {
                                let mut center = Point::from_xy(*cx as f32, *cy as f32);
                                transform.map_point(&mut center);
                                blit_stamp(&mut *pixmap, &set, center.x, center.y);
                            }
                        }
                    }
                    index += run;
                } else if run > 0 {
                    // Keep equal-appearance runs batched even if clipping prevents stamping.
                    for prim in &items[index..index + run] {
                        render_prim(
                            pixmap,
                            prim,
                            transform,
                            inherited_clip,
                            inherited_clip_bounds,
                            face,
                            glyph_cache,
                            clip_masks,
                            cap_join,
                        );
                    }
                    index += run;
                } else {
                    render_prim(
                        pixmap,
                        &items[index],
                        transform,
                        inherited_clip,
                        inherited_clip_bounds,
                        face,
                        glyph_cache,
                        clip_masks,
                        cap_join,
                    );
                    index += 1;
                }
            }
        }
    }
}

/// Builds the clip mask for a clipped group. The returned mask is counted in
/// [`MAX_GROUP_CLIP_MASK_BYTES`]; the same-sized temporary mask that
/// `Mask::intersect_path` allocates while building it is transient and not counted.
fn group_clip_mask(
    pixmap: &Pixmap,
    clip: &crate::scene::ClipRect,
    transform: Transform,
    inherited_clip: Option<&Mask>,
) -> Option<Mask> {
    let mut mask = if let Some(parent) = inherited_clip {
        parent.clone()
    } else {
        let mut mask = Mask::new(pixmap.width(), pixmap.height())?;
        mask.data_mut().fill(255);
        mask
    };
    let Some(rect) = Rect::from_xywh(clip.x as f32, clip.y as f32, clip.w as f32, clip.h as f32)
    else {
        mask.clear();
        return Some(mask);
    };
    let path = PathBuilder::from_rect(rect);
    mask.intersect_path(&path, FillRule::Winding, true, transform);
    Some(mask)
}

fn scene_to_png_with_face(
    scene: &Scene,
    scale: f32,
    face: &crate::text::TextMeasurer<'_>,
    compression: PngCompression,
    miter_limit: f32,
) -> Result<Vec<u8>, String> {
    let mut pixmap =
        scene_to_pixmap_with(scene, scale, face, &PNG_LIMITS, STAMP_MIN_RUN, miter_limit)?;
    let skip = all_pixels_opaque(scene, &pixmap, scale);
    encode_png_fast(&mut pixmap, compression, skip)
}

/// pixmap の全画素が α==255（部分α画素ゼロ）と **静的に保証**できるとき true。
///
/// 条件は 2 つ:
/// 1. `scene.has_opaque_background()` — 最背面に全面不透明 Rect が敷かれている。
///    背景 rect は非 AA（中心サンプリング）で描かれ部分αを作らず、その上の source-over は
///    opaque dest 上で α==255 を保つため、被覆された画素は必ず α==255 になる。
///    skip 正当性は全内容が source-over 合成である前提に依存する（本 crate は既定 source-over のみ）。
/// 2. pixmap が背景の device 矩形 `[0,width*scale]×[0,height*scale]` に**完全内包**される。
///    丸め上げ（`round(w*scale) > w*scale`）だと右/下端に未被覆の列/行が生じ、そこへ AA 内容が
///    届くと部分αが出る余地が残る。内包していれば未被覆画素が存在せず原理的に起きない。
///
/// 両立時のみ `demultiply_in_place`（部分α画素の書き換え）は no-op と確定するので省ける。
/// どちらか false でも安全側で従来スキャンへ fallback する（fail-safe）。
fn all_pixels_opaque(scene: &Scene, pixmap: &Pixmap, scale: f32) -> bool {
    if !scene.has_opaque_background() {
        return false;
    }
    // scene_to_pixmap と同一の scale フォールバック（<=0/非有限は 1.0）。
    let scale = if scale > 0.0 { scale } else { 1.0 };
    // f32 のまま比較するのは **意図的**。`pixmap.width()` は scene_to_pixmap が
    // `(scene.width as f32 * scale).round().max(1.0) as u32` で確保した値なので、
    // 右辺と同一の f32 式に対する `round(e) <= e`（丸め上げでない＝完全被覆）へ厳密に還元される。
    // `pixmap.width() as f32` は f32 由来整数の f32↔u32 往復ゆえ無損失で、64M px 上限
    // (>2^24) でも round down しない（round(e) は常に f32 表現可能な整数）。f64 化すると
    // 逆に「確保に使った f32 積」「tiny-skia が背景を描いた f32 変換」と判定がズレ、
    // 実 pixmap 幾何と乖離しうる。健全性は 8888 万組の掃引で unsound skip ゼロを確認済み。
    (pixmap.width() as f32) <= scene.width as f32 * scale
        && (pixmap.height() as f32) <= scene.height as f32 * scale
}

/// premultiplied RGBA な Pixmap を straight(非 premultiplied) RGBA へ **in-place** 変換する。
///
/// tiny-skia の `Pixmap::encode_png()` と WebP 経路は全画素を `demultiply()` するが、
/// その除算が PNG エンコード時間の大半(計測で ~95%)を占める。premultiplied の不変条件
/// (各チャンネル ≤ α)より、α==255(不透明)・α==0(透明)の画素は premultiplied 値が
/// そのまま straight 値に一致するため、これらは書き換え不要。除算が要るのは
/// AA 縁などの部分α画素のみで、それらの RGB だけを上書きする。出力は「全画素
/// demultiply」とバイト単位で一致する(`demultiply()` は α==255 で恒等、α==0 で 0)。
///
/// pixmap の buffer をそのまま書き換えるため、straight RGBA のフルフレームコピーを
/// 別途確保しない(OOM 対策: ピークメモリを 1 フレーム削減する)。変換後の pixmap は
/// premultiplied 不変条件を満たさなくなるが、本経路では encode 直前の最終処理であり
/// 以降 `pixels()` で読み直さないため問題ない。
fn demultiply_in_place(pixmap: &mut Pixmap) {
    // 部分α画素(AA縁)のみ raw バイトから premultiplied 値を復元して demultiply し、
    // 同じ 4 バイトへ書き戻す。α==255/α==0 はそのままで straight に一致するため触れない。
    for chunk in pixmap.data_mut().as_chunks_mut::<4>().0 {
        let a = chunk[3];
        if a != 0 && a != 255 {
            // pixmap data は常に有効な premultiplied(各チャンネル ≤ α)。万一不正
            // (r/g/b > a)なら from_rgba が None を返すが、その画素は据え置く。
            // .expect でパニックさせると本修正が塞ぐはずの DoS(プロセス終了)を逆に
            // 招くため、防御的に if let で握りクラッシュさせない。
            if let Some(px) =
                tiny_skia::PremultipliedColorU8::from_rgba(chunk[0], chunk[1], chunk[2], a)
            {
                // tiny-skia と同一の demultiply で straight 化（丸めも一致）。
                let c = px.demultiply();
                chunk[0] = c.red();
                chunk[1] = c.green();
                chunk[2] = c.blue();
                chunk[3] = c.alpha();
            }
        }
    }
}

/// Pixmap を PNG バイト列にエンコードする（tiny-skia `encode_png()` の高速等価版）。
///
/// `PngCompression::High` の設定は tiny-skia の png デフォルトと同値。straight 変換を
/// 高速化した点だけが異なり、`High` の出力は tiny-skia `encode_png()` とバイト一致する
/// （回帰: `encode_png_high_matches_tiny_skia_byte_for_byte`）。
///
/// `skip_demultiply == true`（呼び出し元が全画素 α==255 を保証: [`all_pixels_opaque`]）のときは
/// demultiply スキャンを丸ごと省き、premultiplied バッファ(`pixmap.data()`)をそのまま
/// straight としてエンコードする。追加バッファは確保しない（ピークメモリ不変）。
///
/// `pixmap` を in-place で straight 化するため `&mut` を取る(呼び出し元はこの直後に
/// pixmap を捨てる前提)。これにより straight のフルフレームコピーを確保しない。
fn encode_png_fast(
    pixmap: &mut Pixmap,
    compression: PngCompression,
    skip_demultiply: bool,
) -> Result<Vec<u8>, String> {
    if !skip_demultiply {
        demultiply_in_place(pixmap);
    }
    encode_rgba_png(pixmap.data(), pixmap.width(), pixmap.height(), compression)
        .map_err(|e| format!("PNG encode failed: {e}"))
}

/// straight RGBA8 バイト列を PNG にエンコードする。
///
/// `PngCompression::High` の (Level 6 + 適応フィルタ) は tiny-skia が用いる png の
/// デフォルトと同値で、出力バイト一致を保つ。Fast/Balanced は fdeflate で速度を優先する
/// (どの設定も可逆=同一ピクセル)。エラーは png 由来の
/// 型で返し、整形は呼び出し元の `encode_png_fast` に一本化する。
fn encode_rgba_png(
    rgba: &[u8],
    width: u32,
    height: u32,
    compression: PngCompression,
) -> Result<Vec<u8>, png::EncodingError> {
    let (deflate, filter) = compression.params();
    let mut data = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut data, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_deflate_compression(deflate);
        encoder.set_filter(filter);
        // writer は data を可変借用する。ブロック末尾で drop し IDAT/IEND を
        // 確定させてから data を返す（tiny-skia の encode_png と同じ構造）。
        let mut writer = encoder.write_header()?;
        writer.write_image_data(rgba)?;
    }
    Ok(data)
}

/// items[start] から始まる、同一 appearance(r/fill/stroke/stroke_width) の
/// 連続 Prim::Circle の個数を返す。items[start] が Circle でなければ 0。
///
/// # 事前条件
/// `start < items.len()` でなければならない（`items[start]` を直接添字するため）。
/// 防御的な境界チェックは置かない: 唯一の呼び出し元（後続タスクの描画ループ）が
/// in-bounds を保証する。
fn uniform_circle_run_len(items: &[Prim], start: usize) -> usize {
    let Prim::Circle {
        r,
        fill,
        stroke,
        stroke_width,
        ..
    } = &items[start]
    else {
        return 0;
    };
    let mut n = 0;
    for it in &items[start..] {
        match it {
            Prim::Circle {
                r: r2,
                fill: f2,
                stroke: s2,
                stroke_width: w2,
                ..
            }
                // r2 == r / w2 == stroke_width は f64 の厳密等価。これらは未加工の
                // レイアウト定数（演算結果ではない）なので、ビット単位一致こそが
                // 「同じ見た目」の正しい意味論であり、意図どおり。clippy::float_cmp は
                // 発火しない。
                if r2 == r && f2 == fill && s2 == stroke && w2 == stroke_width =>
            {
                n += 1
            }
            _ => break,
        }
    }
    n
}

const STAMP_B: u32 = 8; // サブピクセル分解能 (8x8=64 stamps/key)

/// stamp キャッシュのキー。マーカーの見た目(半径・塗り・線色・線幅)を表す。
#[derive(Clone, Copy, PartialEq)]
struct MarkerKey {
    r: f64,
    fill: Color,
    stroke: Color,
    stroke_width: f64,
}

/// 1 つの `MarkerKey` に対する B×B 個のサブピクセル stamp 集合。
struct StampSet {
    stamps: Vec<Pixmap>,
    pad: i32,
    b: u32,
}

/// key のマーカーを device 空間で B×B サブピクセル位置に焼いた stamp 集合を作る。
/// 各 stamp は per-point 描画(`Prim::Circle` arm)と同一エンジン:
/// `fill_path`(+ `stroke_width > 0` なら `stroke_path`)で焼く。
fn build_stamp_set(key: &MarkerKey, scale: f32) -> StampSet {
    let r_dev = key.r as f32 * scale;
    let stroke_dev = key.stroke_width as f32 * scale;
    // pad は描画範囲(stroke は r+sw/2 まで張り出す)+ AA/サブピクセル余白。負の r/stroke は
    // 描画されない(from_circle が r<0 で None、stroke は下で stroke_width>0 ガード)ので、
    // サイズ計算では max(0) でクランプし、pad>=2(size>=6 で Pixmap::new は常に Some)を保証する。
    // r_dev 自体は from_circle にそのまま渡す(r<0→None=透明 を per-point と一致させる)。
    let pad = ((r_dev.max(0.0) + stroke_dev.max(0.0) / 2.0).ceil() as i32 + 2).max(2);
    let size = (2 * pad + 2) as u32;
    let anchor = pad as f32;

    let mut stamps = Vec::with_capacity((STAMP_B * STAMP_B) as usize);
    for sy in 0..STAMP_B {
        for sx in 0..STAMP_B {
            // pad >= 2 のため size >= 6 で Pixmap::new は常に Some。
            let mut pm = Pixmap::new(size, size).expect("stamp pixmap サイズは正");
            let cx = anchor + sx as f32 / STAMP_B as f32;
            let cy = anchor + sy as f32 / STAMP_B as f32;
            // per-point の Prim::Circle arm と同一に処理する。from_circle は
            // r_dev<0 でのみ None(負半径=不正→何も焼かず完全透明)。r_dev==0 は
            // 退化円の Some(fill は面積0で無描画、stroke は微小点) を返す。
            // None のとき stamp は完全透明のまま push する(.expect() の panic 回避)。
            if let Some(path) = PathBuilder::from_circle(cx, cy, r_dev) {
                pm.fill_path(
                    &path,
                    &solid_paint(key.fill),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                if key.stroke_width > 0.0 {
                    pm.stroke_path(
                        &path,
                        &solid_paint(key.stroke),
                        &make_stroke(key.stroke_width * scale as f64),
                        Transform::identity(),
                        None,
                    );
                }
            }
            stamps.push(pm);
        }
    }

    StampSet {
        stamps,
        pad,
        b: STAMP_B,
    }
}

/// device 座標 (cx_dev,cy_dev) に対し、整数描画位置 (ix,iy) と
/// 選択するサブピクセル stamp の添字 idx を返す。
///
/// 小数部を B 段階に量子化して stamp を選ぶ。量子化が B に丸まった場合は
/// 次の整数画素に繰り上げる(kx==B → kx=0, ix+=1)。`blit_stamp` と
/// byte-identity テストの双方がこの pick を共有し、選択ロジックの一致を保証する。
fn pick_stamp(set: &StampSet, cx_dev: f32, cy_dev: f32) -> (i32, i32, usize) {
    let mut ix = cx_dev.floor() as i32;
    let mut kx = ((cx_dev - ix as f32) * set.b as f32).round() as i32;
    if kx as u32 == set.b {
        kx = 0;
        ix += 1;
    }
    let mut iy = cy_dev.floor() as i32;
    let mut ky = ((cy_dev - iy as f32) * set.b as f32).round() as i32;
    if ky as u32 == set.b {
        ky = 0;
        iy += 1;
    }
    // 通常の carry 後は [0, b-1] に収まるが、巨大/異常座標での丸め飽和に備えて
    // クランプし、idx が必ず stamps(長さ b*b) の範囲内になるようにする。
    let kx = kx.clamp(0, set.b as i32 - 1);
    let ky = ky.clamp(0, set.b as i32 - 1);
    let idx = (ky as u32 * set.b + kx as u32) as usize;
    (ix, iy, idx)
}

/// device 座標 (cx_dev,cy_dev) のマーカーを、サブピクセル stamp を選び整数位置に
/// premultiplied source-over で blit する。canvas 外はピクセル単位でクリップする。
///
/// `draw_pixmap`(identity + Nearest + SourceOver) とバイト一致するが、Pattern
/// シェーダ/パイプラインの再構築を避けるため手書きする(計測で ~7 倍速)。
/// premultiplied 同士の source-over: `out_c = s_c + (d_c*(255 - s_a) + 127) / 255`。
/// s_a==0 の画素はスキップ(恒等変換)。
fn blit_stamp(pm: &mut Pixmap, set: &StampSet, cx_dev: f32, cy_dev: f32) {
    // 非有限座標(NaN/±Inf)は描画しない。per-point の from_circle が非有限円を弾くのと
    // 同じ挙動に揃え、i32 への飽和キャストによる OOB index も防ぐ。
    if !cx_dev.is_finite() || !cy_dev.is_finite() {
        return;
    }
    let (ix, iy, idx) = pick_stamp(set, cx_dev, cy_dev);
    let stamp = &set.stamps[idx];
    let ss = stamp.width() as i32;
    let src = stamp.data();
    // 位置は i64 で計算する。巨大な有限座標(例 cx=1e38)で ix/iy が i32::MAX に飽和すると
    // `oy + sy` が i32 で桁あふれし、クリップ判定前に debug panic する(codex 指摘)。
    let ox = ix as i64 - set.pad as i64;
    let oy = iy as i64 - set.pad as i64;
    // pm.data_mut() で借用する前に寸法を確定させる。
    let w = pm.width() as i64;
    let h = pm.height() as i64;
    let dst = pm.data_mut();

    for sy in 0..ss {
        let dy = oy + sy as i64;
        if dy < 0 || dy >= h {
            continue;
        }
        for sx in 0..ss {
            let dx = ox + sx as i64;
            if dx < 0 || dx >= w {
                continue;
            }
            let si = ((sy * ss + sx) * 4) as usize;
            let s_a = src[si + 3];
            if s_a == 0 {
                continue;
            }
            let di = ((dy * w + dx) * 4) as usize;
            let inv = 255 - s_a as u32;
            for c in 0..4 {
                let s_c = src[si + c] as u32;
                let d_c = dst[di + c] as u32;
                dst[di + c] = (s_c + (d_c * inv + 127) / 255) as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_prim(
    pixmap: &mut Pixmap,
    prim: &Prim,
    transform: Transform,
    inherited_clip: Option<&Mask>,
    inherited_clip_bounds: Option<DeviceClipBounds>,
    face: &crate::text::TextMeasurer<'_>,
    cache: &mut GlyphCache,
    clip_masks: &mut HashMap<ClipMaskKey, Mask>,
    cap_join: StrokeCapJoin,
) {
    match prim {
        Prim::Rect { x, y, w, h, fill } => {
            let Some(rect) = Rect::from_xywh(*x as f32, *y as f32, *w as f32, *h as f32) else {
                return;
            };
            let path = PathBuilder::from_rect(rect);
            let mut paint = solid_paint(*fill);
            paint.anti_alias = false;
            pixmap.fill_path(&path, &paint, FillRule::Winding, transform, inherited_clip);
        }

        Prim::Image { .. } => (),

        Prim::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
            stroke_width,
            dash,
        } => {
            let mut b = PathBuilder::new();
            b.move_to(*x1 as f32, *y1 as f32);
            b.line_to(*x2 as f32, *y2 as f32);
            let Some(path) = b.finish() else { return };
            let mut stroke_style = make_styled_stroke(*stroke_width, cap_join);
            apply_stroke_dash(
                &mut stroke_style,
                dash,
                0.0,
                distance((*x1, *y1), (*x2, *y2)),
            );
            stroke_drawn(
                pixmap,
                &path,
                &solid_paint(*stroke),
                &stroke_style,
                transform,
                inherited_clip,
            );
        }

        Prim::Polyline {
            points,
            stroke,
            stroke_width,
        } => {
            if points.len() < 2 {
                return;
            }
            let mut b = PathBuilder::new();
            for (i, &(px, py)) in points.iter().enumerate() {
                if i == 0 {
                    b.move_to(px as f32, py as f32);
                } else {
                    b.line_to(px as f32, py as f32);
                }
            }
            let Some(path) = b.finish() else { return };
            stroke_drawn(
                pixmap,
                &path,
                &solid_paint(*stroke),
                &make_styled_stroke(*stroke_width, cap_join),
                transform,
                inherited_clip,
            );
        }

        Prim::StyledPolyline {
            points,
            stroke,
            stroke_width,
            dash,
            dash_offset,
        } => {
            if points.len() < 2 {
                return;
            }
            let mut b = PathBuilder::new();
            for (i, &(px, py)) in points.iter().enumerate() {
                if i == 0 {
                    b.move_to(px as f32, py as f32);
                } else {
                    b.line_to(px as f32, py as f32);
                }
            }
            let Some(path) = b.finish() else { return };
            let path_length = points
                .windows(2)
                .map(|pair| distance(pair[0], pair[1]))
                .sum();
            let mut stroke_style = make_styled_stroke(*stroke_width, cap_join);
            apply_stroke_dash(&mut stroke_style, dash, *dash_offset, path_length);
            stroke_drawn(
                pixmap,
                &path,
                &solid_paint(*stroke),
                &stroke_style,
                transform,
                inherited_clip,
            );
        }

        Prim::Path {
            d,
            fill,
            stroke,
            stroke_width,
        } => {
            let Some(path) = parse_path_data(d) else {
                return;
            };
            if let Some(fill_color) = fill {
                pixmap.fill_path(
                    &path,
                    &solid_paint(*fill_color),
                    FillRule::Winding,
                    transform,
                    inherited_clip,
                );
            }
            if let Some(stroke_color) = stroke {
                stroke_drawn(
                    pixmap,
                    &path,
                    &solid_paint(*stroke_color),
                    &make_styled_stroke(*stroke_width, cap_join),
                    transform,
                    inherited_clip,
                );
            }
        }

        Prim::ClippedPath {
            d,
            fill,
            stroke,
            stroke_width,
            clip,
        } => {
            let key = clip_mask_key(clip, transform);
            evict_clip_masks_for(clip_masks, &key, pixmap);
            if let std::collections::hash_map::Entry::Vacant(entry) = clip_masks.entry(key) {
                let Some(rect) =
                    Rect::from_xywh(clip.x as f32, clip.y as f32, clip.w as f32, clip.h as f32)
                else {
                    return;
                };
                let clip_path = PathBuilder::from_rect(rect);
                let Some(mut mask) = Mask::new(pixmap.width(), pixmap.height()) else {
                    return;
                };
                mask.fill_path(&clip_path, FillRule::Winding, true, transform);
                entry.insert(mask);
            }
            let Some(mask) = clip_masks.get(&key) else {
                return;
            };
            let combined_mask = match inherited_clip {
                Some(parent)
                    if !inherited_clip_bounds.is_some_and(|parent_bounds| {
                        device_clip_bounds(clip, transform)
                            .is_some_and(|local_bounds| parent_bounds.safely_contains(local_bounds))
                    }) =>
                {
                    Some(intersect_masks(mask, parent))
                }
                _ => None,
            };
            let mask = combined_mask.as_ref().unwrap_or(mask);
            let Some(path) = parse_path_data(d) else {
                return;
            };
            if let Some(fill_color) = fill {
                pixmap.fill_path(
                    &path,
                    &solid_paint(*fill_color),
                    FillRule::Winding,
                    transform,
                    Some(mask),
                );
            }
            if let Some(stroke_color) = stroke {
                stroke_drawn(
                    pixmap,
                    &path,
                    &solid_paint(*stroke_color),
                    &make_styled_stroke(*stroke_width, cap_join),
                    transform,
                    Some(mask),
                );
            }
        }

        Prim::StyledPath {
            d,
            stroke,
            stroke_width,
            dash,
            dash_offset,
        } => {
            let Some(path) = parse_path_data(d) else {
                return;
            };
            let mut stroke_style = make_styled_stroke(*stroke_width, cap_join);
            apply_stroke_dash(
                &mut stroke_style,
                dash,
                *dash_offset,
                path_length_upper_bound(&path),
            );
            stroke_drawn(
                pixmap,
                &path,
                &solid_paint(*stroke),
                &stroke_style,
                transform,
                inherited_clip,
            );
        }

        Prim::GradientPath {
            d,
            x0,
            x1,
            stop0,
            stop1,
        } => {
            let Some(path) = parse_path_data(d) else {
                return;
            };
            use tiny_skia::{GradientStop, LinearGradient, Point, Shader, SpreadMode};
            // x0/x1 はユーザ座標で、シェーダ変換は identity。tiny-skia は fill_path の
            // transform をシェーダ評価にも適用するため、これだけで --scale 時もグラデーションは
            // リボン全幅に正しく伸びる(ここで scale を二重に渡すと広がりすぎる)。
            // 回帰: tests/render_gradient.rs::gradient_png_scales_with_geometry_at_2x。
            let shader = LinearGradient::new(
                Point::from_xy(*x0 as f32, 0.0),
                Point::from_xy(*x1 as f32, 0.0),
                vec![
                    GradientStop::new(0.0, to_skia_color(stop0)),
                    GradientStop::new(1.0, to_skia_color(stop1)),
                ],
                SpreadMode::Pad,
                Transform::identity(),
            );
            // LinearGradient::new は縮退時(x0==x1)に None を返す。SVG 1.1 では
            // x1==x2 のグラデーションは最後の stop の色で塗るため、SVG 出力と
            // 揃えて stop1 で solid フォールバックする。
            let paint = Paint {
                shader: shader.unwrap_or_else(|| Shader::SolidColor(to_skia_color(stop1))),
                ..Default::default()
            };
            pixmap.fill_path(&path, &paint, FillRule::Winding, transform, inherited_clip);
        }

        Prim::EvenOddPath { d, fill } => {
            if let Some(path) = parse_path_data(d) {
                pixmap.fill_path(
                    &path,
                    &solid_paint(*fill),
                    FillRule::EvenOdd,
                    transform,
                    inherited_clip,
                );
            }
        }

        Prim::GradientShape(shape) => {
            use tiny_skia::{GradientStop, LinearGradient, Shader, SpreadMode};
            let Some(path) = parse_path_data(&shape.d) else {
                return;
            };
            // Curves count with their edges, not their control points. A box without a width
            // or height has no gradient, and SVG draws nothing then.
            let Some(bounds) = path
                .compute_tight_bounds()
                .filter(|bounds| bounds.width() > 0.0 && bounds.height() > 0.0)
            else {
                return;
            };
            let gradient = &shape.gradient;
            let point = |(x, y): (f64, f64)| Point::from_xy(x as f32, y as f32);
            let mut offset = 0.0_f32;
            let stops: Vec<_> = gradient
                .stops
                .iter()
                .map(|(at, color)| {
                    // A stop before the last one is moved to it, as in SVG.
                    offset = offset.max(*at as f32);
                    GradientStop::new(offset, to_skia_color(&color.faded(shape.opacity.into())))
                })
                .collect();
            let shader = LinearGradient::new(
                point(gradient.from),
                point(gradient.to),
                stops,
                SpreadMode::Pad,
                Transform::from_row(
                    bounds.width(),
                    0.0,
                    0.0,
                    bounds.height(),
                    bounds.left(),
                    bounds.top(),
                ),
            );
            let last = gradient.stops.last();
            let Some(shader) = shader.or_else(|| {
                let color = last?.1.faded(shape.opacity.into());
                Some(Shader::SolidColor(to_skia_color(&color)))
            }) else {
                return;
            };
            let paint = Paint {
                shader,
                ..Default::default()
            };
            pixmap.fill_path(&path, &paint, FillRule::Winding, transform, inherited_clip);
        }

        Prim::GradientRect(rect) => {
            use tiny_skia::{GradientStop, LinearGradient, SpreadMode};
            let Some(area) =
                Rect::from_xywh(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32)
            else {
                return;
            };
            let (from, to) = rect.ends();
            let stops = rect
                .offsets()
                .map(|(offset, color)| GradientStop::new(offset as f32, to_skia_color(color)))
                .collect();
            let Some(shader) = LinearGradient::new(
                Point::from_xy(from.0 as f32, from.1 as f32),
                Point::from_xy(to.0 as f32, to.1 as f32),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) else {
                return;
            };
            let paint = Paint {
                shader,
                ..Default::default()
            };
            pixmap.fill_path(
                &PathBuilder::from_rect(area),
                &paint,
                FillRule::Winding,
                transform,
                inherited_clip,
            );
        }

        Prim::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
            stroke_width,
        } => {
            let Some(path) = PathBuilder::from_circle(*cx as f32, *cy as f32, *r as f32) else {
                return;
            };
            pixmap.fill_path(
                &path,
                &solid_paint(*fill),
                FillRule::Winding,
                transform,
                inherited_clip,
            );
            if *stroke_width > 0.0 {
                stroke_drawn(
                    pixmap,
                    &path,
                    &solid_paint(*stroke),
                    &make_styled_stroke(*stroke_width, cap_join),
                    transform,
                    inherited_clip,
                );
            }
        }

        Prim::ClippedCircle {
            cx,
            cy,
            r,
            fill,
            stroke,
            stroke_width,
            clip,
        } => {
            let key = clip_mask_key(clip, transform);
            evict_clip_masks_for(clip_masks, &key, pixmap);
            if let std::collections::hash_map::Entry::Vacant(entry) = clip_masks.entry(key) {
                let Some(rect) =
                    Rect::from_xywh(clip.x as f32, clip.y as f32, clip.w as f32, clip.h as f32)
                else {
                    return;
                };
                let clip_path = PathBuilder::from_rect(rect);
                let Some(mut mask) = Mask::new(pixmap.width(), pixmap.height()) else {
                    return;
                };
                mask.fill_path(&clip_path, FillRule::Winding, true, transform);
                entry.insert(mask);
            }
            let Some(mask) = clip_masks.get(&key) else {
                return;
            };
            let combined_mask = match inherited_clip {
                Some(parent)
                    if !inherited_clip_bounds.is_some_and(|parent_bounds| {
                        device_clip_bounds(clip, transform)
                            .is_some_and(|local_bounds| parent_bounds.safely_contains(local_bounds))
                    }) =>
                {
                    Some(intersect_masks(mask, parent))
                }
                _ => None,
            };
            let mask = combined_mask.as_ref().unwrap_or(mask);
            let Some(path) = PathBuilder::from_circle(*cx as f32, *cy as f32, *r as f32) else {
                return;
            };
            pixmap.fill_path(
                &path,
                &solid_paint(*fill),
                FillRule::Winding,
                transform,
                Some(mask),
            );
            if *stroke_width > 0.0 {
                stroke_drawn(
                    pixmap,
                    &path,
                    &solid_paint(*stroke),
                    &make_styled_stroke(*stroke_width, cap_join),
                    transform,
                    Some(mask),
                );
            }
        }

        Prim::Text {
            x,
            y,
            size,
            anchor,
            fill,
            content,
            rotate_deg,
        } => {
            render_text(
                pixmap,
                *x,
                *y,
                *size,
                *anchor,
                *fill,
                content,
                *rotate_deg,
                crate::ir::TextBaseline::Alphabetic,
                None,
                None,
                face,
                transform,
                inherited_clip,
                cache,
            );
        }
        Prim::StyledText(text) => {
            render_stroked_text(
                pixmap,
                text.x,
                text.y,
                text.size,
                text.anchor,
                text.fill,
                text.stroke.as_deref(),
                text.shadow.as_deref(),
                &text.content,
                text.rotate_deg,
                text.baseline,
                text.font_weight.as_deref(),
                text.font_style.as_deref(),
                face,
                transform,
                inherited_clip,
                cache,
            );
        }
        Prim::Group { .. } | Prim::StrokeStyle { .. } | Prim::Shadow(_) => {
            unreachable!("groups are traversed by render_items")
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct DeviceClipBounds {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl DeviceClipBounds {
    fn intersection(self, other: Self) -> Option<Self> {
        let intersection = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (intersection.right > intersection.left && intersection.bottom > intersection.top)
            .then_some(intersection)
    }

    /// Require a one-device-pixel inset so antialiased edge pixels in the local mask are fully
    /// covered by the inherited mask. This lets the local mask stand in for their intersection.
    fn safely_contains(self, child: Self) -> bool {
        const AA_MARGIN: f32 = 1.0;
        child.left >= self.left + AA_MARGIN
            && child.top >= self.top + AA_MARGIN
            && child.right <= self.right - AA_MARGIN
            && child.bottom <= self.bottom - AA_MARGIN
    }
}

fn device_clip_bounds(clip: &ClipRect, transform: Transform) -> Option<DeviceClipBounds> {
    Rect::from_xywh(clip.x as f32, clip.y as f32, clip.w as f32, clip.h as f32)?;
    let x0 = clip.x as f32;
    let y0 = clip.y as f32;
    let x1 = x0 + clip.w as f32;
    let y1 = y0 + clip.h as f32;
    let mut top_left = Point::from_xy(x0, y0);
    let mut bottom_right = Point::from_xy(x1, y1);
    transform.map_point(&mut top_left);
    transform.map_point(&mut bottom_right);
    if !top_left.x.is_finite()
        || !top_left.y.is_finite()
        || !bottom_right.x.is_finite()
        || !bottom_right.y.is_finite()
    {
        return None;
    }
    Some(DeviceClipBounds {
        left: top_left.x.min(bottom_right.x),
        top: top_left.y.min(bottom_right.y),
        right: top_left.x.max(bottom_right.x),
        bottom: top_left.y.max(bottom_right.y),
    })
}

fn intersect_masks(first: &Mask, second: &Mask) -> Mask {
    let mut result = first.clone();
    for (first, second) in result.data_mut().iter_mut().zip(second.data()) {
        *first = ((*first as u16 * *second as u16 + 127) / 255) as u8;
    }
    result
}

// ---------------------------------------------------------------------------
// テキスト描画
// ---------------------------------------------------------------------------

/// グリフ輪郭を正規化パスとして PathBuilder に書き込む。
/// フォント座標 (Y 上向き) の Y 軸を反転するのみ（translate/scale は適用しない）。
/// キャッシュ済みパスは描画時に Transform で位置・スケールを合成する。
struct GlyphSinkNorm<'a> {
    builder: &'a mut PathBuilder,
}

impl OutlinePen for GlyphSinkNorm<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.builder.move_to(x, -y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.builder.line_to(x, -y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.builder.quad_to(x1, -y1, x, -y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.builder.cubic_to(x1, -y1, x2, -y2, x, -y);
    }
    fn close(&mut self) {
        self.builder.close();
    }
}

/// 正規化グリフパスを構築する（Y 反転・origin=0・scale=1）。
/// アウトラインを持たないグリフ（スペース等）は `None`。
pub(crate) fn build_canonical_glyph_path(
    font: &peniko::FontData,
    gid: u32,
    coords: &[skrifa::instance::NormalizedCoord],
) -> Option<tiny_skia::Path> {
    let font = skrifa::FontRef::from_index(font.data.data(), font.index).ok()?;
    let glyph = font.outline_glyphs().get(skrifa::GlyphId::new(gid))?;
    let mut builder = PathBuilder::new();
    {
        let mut sink = GlyphSinkNorm {
            builder: &mut builder,
        };
        glyph
            .draw(
                DrawSettings::unhinted(
                    skrifa::instance::Size::unscaled(),
                    skrifa::instance::LocationRef::new(coords),
                ),
                &mut sink,
            )
            .ok()?;
    }
    builder.finish()
}

/// ランのフォントがコンテキストに登録したバイト列そのものか。登録時の共有バッファを
/// 指すので、内容比較(フォント全体の memcmp)ではなくポインタと長さで判定する。
fn is_context_font(run: &crate::text::ShapedRun, context: &crate::text::FontContext) -> bool {
    let data = run.font.data.data();
    let bytes = context.font_bytes();
    data.len() == bytes.len() && std::ptr::eq(data.as_ptr(), bytes.as_ptr())
}

#[allow(clippy::too_many_arguments)]
fn render_text(
    pixmap: &mut Pixmap,
    x: f64,
    y: f64,
    size: f64,
    anchor: Anchor,
    fill: Color,
    content: &str,
    rotate_deg: Option<f64>,
    baseline: crate::ir::TextBaseline,
    font_weight: Option<&str>,
    font_style: Option<&str>,
    face: &crate::text::TextMeasurer<'_>,
    transform: Transform,
    clip: Option<&Mask>,
    cache: &mut GlyphCache,
) {
    render_stroked_text(
        pixmap,
        x,
        y,
        size,
        anchor,
        fill,
        None,
        None,
        content,
        rotate_deg,
        baseline,
        font_weight,
        font_style,
        face,
        transform,
        clip,
        cache,
    );
}

/// [`render_text`] with an optional outline, stroked under the fill as canvas
/// `strokeText` then `fillText` draw it. A transparent fill is skipped.
#[allow(clippy::too_many_arguments)]
fn render_stroked_text(
    pixmap: &mut Pixmap,
    x: f64,
    y: f64,
    size: f64,
    anchor: Anchor,
    fill: Color,
    stroke: Option<&crate::scene::TextStroke>,
    shadow: Option<&crate::scene::TextShadow>,
    content: &str,
    rotate_deg: Option<f64>,
    baseline: crate::ir::TextBaseline,
    font_weight: Option<&str>,
    font_style: Option<&str>,
    face: &crate::text::TextMeasurer<'_>,
    transform: Transform,
    clip: Option<&Mask>,
    cache: &mut GlyphCache,
) {
    if content.is_empty() {
        return;
    }

    let shaped = face.shape(content, size as f32);
    let total_width = shaped.width;

    let start_x = match anchor {
        Anchor::Start => x as f32,
        Anchor::Middle => x as f32 - total_width / 2.0,
        Anchor::End => x as f32 - total_width,
    };

    let primary = skrifa::FontRef::from_index(face.context().font_bytes(), 0).ok();
    // 先頭フェイスのランがあれば、その可変軸位置でメトリクスを取る(advance と揃える)。
    let primary_coords = shaped
        .runs
        .iter()
        .find(|run| run.font.index == 0 && is_context_font(run, face.context()))
        .map_or(&[][..], |run| run.coords.as_slice());
    let (ascender, descender) = primary.map_or((0.0, 0.0), |f| {
        let m = f.metrics(
            skrifa::instance::Size::new(size as f32),
            skrifa::instance::LocationRef::new(primary_coords),
        );
        (m.ascent, m.descent)
    });
    let baseline_offset = match baseline {
        crate::ir::TextBaseline::Alphabetic => 0.0,
        crate::ir::TextBaseline::Top => ascender,
        crate::ir::TextBaseline::Middle => (ascender + descender) / 2.0,
        crate::ir::TextBaseline::Bottom => descender,
    };
    let baseline_y = y as f32 + baseline_offset;
    let bold = bold_weight(font_weight);
    let italic = font_style.is_some_and(|style| {
        style.eq_ignore_ascii_case("italic") || style.eq_ignore_ascii_case("oblique")
    });
    let text_transform = rotate_deg
        .filter(|angle| angle.is_finite())
        .map(|angle| angle % 360.0)
        .filter(|angle| *angle != 0.0)
        .map_or(transform, |angle| {
            transform.pre_concat(Transform::from_rotate_at(angle as f32, x as f32, y as f32))
        });

    let stroke = stroke.filter(|stroke| stroke.width > 0.0 && stroke.width.is_finite());
    let filled = fill.a > 0.0;
    if stroke.is_none() && !filled {
        return;
    }
    let glyphs = GlyphRun {
        shaped: &shaped,
        start_x,
        baseline_y,
        italic,
        transform: text_transform,
    };
    // Draws the outline, or else the fill (with its bold emulation), in `color`.
    let draw_shape = |target: &mut Pixmap,
                      color: Color,
                      outline: bool,
                      offset: Transform,
                      clip: Option<&Mask>,
                      cache: &mut GlyphCache| {
        let paint = solid_paint(color);
        glyphs.each(cache, |path, glyph_transform, glyph_scale, upem| {
            let glyph_transform = glyph_transform.post_concat(offset);
            if outline {
                if let Some(stroke) = stroke {
                    // The width is in pixels; the path is in font units. A bold glyph is
                    // the regular one widened by a `upem * 0.035` stroke, so its outline
                    // reaches that much further out.
                    let bold_width = if bold { f64::from(upem) * 0.035 } else { 0.0 };
                    let stroke = Stroke {
                        width: (stroke.width / f64::from(glyph_scale) + bold_width) as f32,
                        line_join: tiny_skia::LineJoin::Round,
                        ..Stroke::default()
                    };
                    target.stroke_path(path, &paint, &stroke, glyph_transform, clip);
                }
                return;
            }
            target.fill_path(path, &paint, FillRule::Winding, glyph_transform, clip);
            if bold {
                target.stroke_path(
                    path,
                    &paint,
                    &make_stroke(f64::from(upem) * 0.035),
                    glyph_transform,
                    clip,
                );
            }
        });
    };
    // Canvas casts the shadow of the outline when there is one (the fill then drawing
    // without it), else of the fill.
    if let Some(shadow) =
        shadow.filter(|shadow| shadow.blur > 0.0 && shadow.blur.is_finite() && shadow.color.a > 0.0)
    {
        let extra = stroke.map_or(0.0, |stroke| stroke.width) + size * 0.05;
        draw_text_shadow(
            pixmap,
            &glyphs,
            shadow,
            extra,
            clip,
            cache,
            |target, offset, cache| {
                draw_shape(target, shadow.color, stroke.is_some(), offset, None, cache)
            },
        );
    }
    if let Some(stroke) = stroke {
        draw_shape(
            pixmap,
            stroke.color,
            true,
            Transform::identity(),
            clip,
            cache,
        );
    }
    if filled {
        draw_shape(pixmap, fill, false, Transform::identity(), clip, cache);
    }
}

/// The positioned glyphs of one text line.
struct GlyphRun<'a> {
    shaped: &'a crate::text::ShapedText,
    start_x: f32,
    baseline_y: f32,
    italic: bool,
    transform: Transform,
}

impl GlyphRun<'_> {
    /// Calls `f` with every glyph outline (in font units), its transform to device space,
    /// its scale from font units to pixels and its font's units per em.
    fn each(
        &self,
        cache: &mut GlyphCache,
        mut f: impl FnMut(&tiny_skia::Path, Transform, f32, f32),
    ) {
        for run in &self.shaped.runs {
            let upem = skrifa::FontRef::from_index(run.font.data.data(), run.font.index)
                .ok()
                .map(|f| {
                    f.metrics(
                        skrifa::instance::Size::unscaled(),
                        skrifa::instance::LocationRef::default(),
                    )
                    .units_per_em as f32
                })
                .unwrap_or(1000.0);
            let glyph_scale = run.font_size / upem;
            let coord_bits: Vec<i16> = run.coords.iter().map(|c| c.to_bits()).collect();
            for &(gid, gx, gy) in &run.glyphs {
                // カスタムフォントでは字形数・輪郭の複雑さが入力次第になるため、キャッシュの
                // エントリ数と 1 字形あたりの点数を制限し、巨大な輪郭は描画後に捨てる(FCHART-37)。
                let key = (run.font.data.id(), run.font.index, gid, coord_bits.clone());
                let mut uncached = None;
                let glyphs = &mut cache.glyphs;
                if !glyphs.contains_key(&key) {
                    if glyphs.len() >= MAX_GLYPH_CACHE_ENTRIES {
                        glyphs.clear();
                    }
                    let built = build_canonical_glyph_path(&run.font, gid, &run.coords);
                    if built
                        .as_ref()
                        .is_some_and(|path| path.points().len() > MAX_CACHED_GLYPH_PATH_POINTS)
                    {
                        uncached = built;
                    } else {
                        glyphs.insert(key.clone(), built);
                    }
                }
                let entry = uncached
                    .as_ref()
                    .or_else(|| glyphs.get(&key).and_then(Option::as_ref));
                if let Some(path) = entry {
                    let mut glyph_transform =
                        Transform::from_translate(self.start_x + gx, self.baseline_y + gy)
                            .pre_concat(Transform::from_scale(glyph_scale, glyph_scale));
                    if self.italic {
                        glyph_transform =
                            glyph_transform.pre_concat(Transform::from_skew(-0.2, 0.0));
                    }
                    f(
                        path,
                        self.transform.pre_concat(glyph_transform),
                        glyph_scale,
                        upem,
                    );
                }
            }
        }
    }
}

/// Draws a text shadow: `draw` paints the shape into a buffer around the glyphs (whose
/// device bounds, grown by `extra` pixels before the transform, the shape stays within),
/// which is blurred with a standard deviation of half the blur and composited under
/// `clip`. The blur scales with the transform, as an SVG filter's does.
fn draw_text_shadow(
    pixmap: &mut Pixmap,
    glyphs: &GlyphRun,
    shadow: &crate::scene::TextShadow,
    extra: f64,
    clip: Option<&Mask>,
    cache: &mut GlyphCache,
    draw: impl FnOnce(&mut Pixmap, Transform, &mut GlyphCache),
) {
    let t = glyphs.transform;
    let scale = f64::from((t.sx * t.sy - t.kx * t.ky).abs()).sqrt();
    let sigma = shadow.blur / 2.0 * scale;
    let mut bounds: Option<(f32, f32, f32, f32)> = None;
    glyphs.each(cache, |path, transform, _, _| {
        let b = path.bounds();
        let mut corners = [
            Point::from_xy(b.left(), b.top()),
            Point::from_xy(b.right(), b.top()),
            Point::from_xy(b.right(), b.bottom()),
            Point::from_xy(b.left(), b.bottom()),
        ];
        transform.map_points(&mut corners);
        for p in corners {
            let (l, t, r, b) = bounds.unwrap_or((p.x, p.y, p.x, p.y));
            bounds = Some((l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y)));
        }
    });
    let Some((left, top, right, bottom)) = bounds else {
        return;
    };
    let margin = (3.0 * sigma).ceil() + 1.0 + extra * scale;
    // Pixels past the canvas only matter within the blur's reach of it.
    let reach = (3.0 * sigma).ceil() + 1.0;
    let (w, h) = (f64::from(pixmap.width()), f64::from(pixmap.height()));
    let x0 = (f64::from(left) - margin).max(-reach).floor();
    let y0 = (f64::from(top) - margin).max(-reach).floor();
    let x1 = (f64::from(right) + margin).min(w + reach).ceil();
    let y1 = (f64::from(bottom) + margin).min(h + reach).ceil();
    // A shadow wholly off the canvas draws nothing.
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite())
        || x1 <= x0.max(0.0)
        || y1 <= y0.max(0.0)
        || x0 >= w
        || y0 >= h
    {
        return;
    }
    let area = (x1 - x0) * (y1 - y0);
    if area > cache.shadow_pixels as f64 {
        return;
    }
    let Some(mut buffer) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else {
        return;
    };
    cache.shadow_pixels -= area as u64;
    draw(
        &mut buffer,
        Transform::from_translate(-x0 as f32, -y0 as f32),
        cache,
    );
    gaussian_blur(&mut buffer, sigma);
    pixmap.draw_pixmap(
        x0 as i32,
        y0 as i32,
        buffer.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        Transform::identity(),
        clip,
    );
}

struct ShadowBuffer {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    ox: f64,
    oy: f64,
    sigma: f64,
}

fn shadow_buffer(
    shadow: &crate::scene::Shadow,
    transform: Transform,
    w: f64,
    h: f64,
) -> Option<ShadowBuffer> {
    let (left, top, right, bottom) = shadow.bounds;
    let (dx, dy) = shadow.offset;
    if shadow.color.a <= 0.0
        || ![left, top, right, bottom, dx, dy, shadow.blur]
            .iter()
            .all(|v| v.is_finite())
        || right < left
        || bottom < top
    {
        return None;
    }
    let t = transform;
    let scale = f64::from((t.sx * t.sy - t.kx * t.ky).abs()).sqrt();
    let sigma = shadow.blur.max(0.0) / 2.0 * scale;
    let mut corners = [
        Point::from_xy(left as f32, top as f32),
        Point::from_xy(right as f32, top as f32),
        Point::from_xy(right as f32, bottom as f32),
        Point::from_xy(left as f32, bottom as f32),
    ];
    transform.map_points(&mut corners);
    let fold = |pick: fn(f32, f32) -> f32, axis: fn(&Point) -> f32| {
        corners.iter().map(axis).fold(axis(&corners[0]), pick)
    };
    let (l, tp) = (fold(f32::min, |p| p.x), fold(f32::min, |p| p.y));
    let (r, b) = (fold(f32::max, |p| p.x), fold(f32::max, |p| p.y));
    // The offset in device pixels: the transform without its translation.
    let ox = f64::from(t.sx) * dx + f64::from(t.kx) * dy;
    let oy = f64::from(t.ky) * dx + f64::from(t.sy) * dy;
    let margin = (3.0 * sigma).ceil() + 2.0;

    // Only what lands within the blur's reach of the canvas matters.
    let x0 = (f64::from(l) - margin).max(-margin - ox).floor();
    let y0 = (f64::from(tp) - margin).max(-margin - oy).floor();
    let x1 = (f64::from(r) + margin).min(w + margin - ox).ceil();
    let y1 = (f64::from(b) + margin).min(h + margin - oy).ceil();
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite())
        || x1 <= x0
        || y1 <= y0
    {
        return None;
    }
    Some(ShadowBuffer {
        x0,
        y0,
        x1,
        y1,
        ox,
        oy,
        sigma,
    })
}

/// Draws a [`Prim::Shadow`]: the children are painted, unclipped, into a buffer around
/// their bounds, turned to the shadow color by their alpha, blurred and composited at the
/// offset under `clip`. The offset and blur scale with the transform, as an SVG filter's
/// do. Shadows share the text shadows' pixel budget.
#[allow(clippy::too_many_arguments)]
fn draw_shadow(
    pixmap: &mut Pixmap,
    shadow: &crate::scene::Shadow,
    transform: Transform,
    clip: Option<&Mask>,
    face: &crate::text::TextMeasurer<'_>,
    cache: &mut GlyphCache,
    clip_masks: &mut HashMap<ClipMaskKey, Mask>,
    min_run: usize,
    cap_join: StrokeCapJoin,
) {
    let Some(ShadowBuffer {
        x0,
        y0,
        x1,
        y1,
        ox,
        oy,
        sigma,
    }) = shadow_buffer(
        shadow,
        transform,
        f64::from(pixmap.width()),
        f64::from(pixmap.height()),
    )
    else {
        return;
    };
    let area = (x1 - x0) * (y1 - y0);
    if area > cache.shadow_pixels as f64 {
        return;
    }
    let Some(mut buffer) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else {
        return;
    };
    cache.shadow_pixels -= area as u64;
    render_items(
        &mut buffer,
        &shadow.children,
        transform.post_translate(-x0 as f32, -y0 as f32),
        None,
        None,
        face,
        cache,
        clip_masks,
        min_run,
        cap_join,
    );
    // Premultiplied: each pixel becomes the color at its own alpha times the color's.
    let color = shadow.color;
    let alpha = f64::from(color.a.clamp(0.0, 1.0));
    for pixel in buffer.data_mut().as_chunks_mut::<4>().0 {
        let a = f64::from(pixel[3]) / 255.0 * alpha;
        let channel = |c: u8| (f64::from(c) * a).round() as u8;
        pixel[0] = channel(color.r);
        pixel[1] = channel(color.g);
        pixel[2] = channel(color.b);
        pixel[3] = (a * 255.0).round() as u8;
    }
    gaussian_blur(&mut buffer, sigma);
    pixmap.draw_pixmap(
        0,
        0,
        buffer.as_ref(),
        &tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        },
        Transform::from_translate((x0 + ox) as f32, (y0 + oy) as f32),
        clip,
    );
}

/// Blurs premultiplied RGBA with a Gaussian of standard deviation `sigma`, as the SVG
/// `feGaussianBlur` definition does: an exact kernel below 2, else three box blurs.
fn gaussian_blur(pixmap: &mut Pixmap, sigma: f64) {
    if sigma.is_nan() || sigma <= 0.0 {
        return;
    }
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let weights = gaussian_weights(sigma);
    let data = pixmap.data_mut();
    for horizontal in [true, false] {
        let (lines, len) = if horizontal { (h, w) } else { (w, h) };
        let index = |line: usize, i: usize| {
            if horizontal {
                (line * w + i) * 4
            } else {
                (i * w + line) * 4
            }
        };
        let mut src = vec![0u8; len * 4];
        let mut dst = vec![0u8; len * 4];
        let mut prefix = vec![0u64; (len + 1) * 4];
        for line in 0..lines {
            for i in 0..len {
                let at = index(line, i);
                src[i * 4..i * 4 + 4].copy_from_slice(&data[at..at + 4]);
            }
            blur_line(&mut src, &mut dst, &mut prefix, &weights, sigma);
            for i in 0..len {
                let at = index(line, i);
                data[at..at + 4].copy_from_slice(&src[i * 4..i * 4 + 4]);
            }
        }
    }
}

/// The exact Gaussian kernel used below a standard deviation of 2 (empty from 2 up).
fn gaussian_weights(sigma: f64) -> Vec<f64> {
    if sigma >= 2.0 {
        return Vec::new();
    }
    let radius = (3.0 * sigma).ceil() as isize;
    (-radius..=radius)
        .map(|d| (-0.5 * (d as f64 / sigma).powi(2)).exp())
        .collect()
}

/// Blurs one line of RGBA pixels in place. `scratch` has the line's length and `prefix`
/// one more pixel; `weights` is [`gaussian_weights`] of `sigma`.
fn blur_line(line: &mut [u8], scratch: &mut [u8], prefix: &mut [u64], weights: &[f64], sigma: f64) {
    let len = line.len() / 4;
    if sigma < 2.0 {
        let radius = (weights.len() / 2) as isize;
        let total: f64 = weights.iter().sum();
        for i in 0..len {
            for c in 0..4 {
                let mut sum = 0.0;
                for (k, weight) in weights.iter().enumerate() {
                    let j = i as isize + k as isize - radius;
                    if j >= 0 && (j as usize) < len {
                        sum += weight * f64::from(line[j as usize * 4 + c]);
                    }
                }
                scratch[i * 4 + c] = (sum / total).round().clamp(0.0, 255.0) as u8;
            }
        }
        line.copy_from_slice(scratch);
        return;
    }
    let d = (sigma * 3.0 * (2.0 * PI).sqrt() / 4.0 + 0.5).floor() as isize;
    let half = d / 2;
    let windows: [(isize, isize); 3] = if d % 2 == 1 {
        [(-half, half); 3]
    } else {
        [(-half, half - 1), (-half + 1, half), (-half, half)]
    };
    for (lo, hi) in windows {
        for i in 0..len {
            for c in 0..4 {
                prefix[(i + 1) * 4 + c] = prefix[i * 4 + c] + u64::from(line[i * 4 + c]);
            }
        }
        let size = (hi - lo + 1) as u64;
        for i in 0..len as isize {
            let a = (i + lo).clamp(0, len as isize) as usize;
            let b = (i + hi + 1).clamp(0, len as isize) as usize;
            for c in 0..4 {
                let sum = prefix[b * 4 + c] - prefix[a * 4 + c];
                scratch[i as usize * 4 + c] = ((sum + size / 2) / size).min(255) as u8;
            }
        }
        line.copy_from_slice(scratch);
    }
}

// ---------------------------------------------------------------------------
// SVG パスパーサ（M/L/C/A/Z のみ）
// ---------------------------------------------------------------------------

/// SVG path data 文字列を tiny-skia Path に変換する。
/// 未知コマンドや解析失敗は `None` を返す。
pub(crate) fn parse_path_data(d: &str) -> Option<tiny_skia::Path> {
    let mut b = PathBuilder::new();
    let mut tokens = d.split_ascii_whitespace();
    // 円弧変換のために現在点を追跡する（M/L/C/A で更新）。
    let mut cur = [0.0_f64; 2];

    while let Some(tok) = tokens.next() {
        match tok {
            "M" => {
                let x = tokens.next()?.parse::<f64>().ok()?;
                let y = tokens.next()?.parse::<f64>().ok()?;
                b.move_to(x as f32, y as f32);
                cur = [x, y];
            }
            "L" => {
                let x = tokens.next()?.parse::<f64>().ok()?;
                let y = tokens.next()?.parse::<f64>().ok()?;
                b.line_to(x as f32, y as f32);
                cur = [x, y];
            }
            "C" => {
                let x1 = tokens.next()?.parse::<f64>().ok()?;
                let y1 = tokens.next()?.parse::<f64>().ok()?;
                let x2 = tokens.next()?.parse::<f64>().ok()?;
                let y2 = tokens.next()?.parse::<f64>().ok()?;
                let x = tokens.next()?.parse::<f64>().ok()?;
                let y = tokens.next()?.parse::<f64>().ok()?;
                b.cubic_to(
                    x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
                );
                cur = [x, y];
            }
            "A" => {
                let rx = tokens.next()?.parse::<f64>().ok()?;
                let ry = tokens.next()?.parse::<f64>().ok()?;
                let phi = tokens.next()?.parse::<f64>().ok()?;
                let laf_tok = tokens.next()?;
                let swf_tok = tokens.next()?;
                let laf = laf_tok.parse::<u8>().ok()?;
                let swf = swf_tok.parse::<u8>().ok()?;
                let x = tokens.next()?.parse::<f64>().ok()?;
                let y = tokens.next()?.parse::<f64>().ok()?;
                arc_to_bezier(
                    &mut b,
                    rx,
                    ry,
                    phi,
                    laf != 0,
                    swf != 0,
                    x,
                    y,
                    cur[0],
                    cur[1],
                );
                cur = [x, y];
            }
            "Z" => {
                b.close();
            }
            _ => return None,
        }
    }
    b.finish()
}

// ---------------------------------------------------------------------------
// SVG 弧 → cubic bézier 変換（W3C SVG 11 Appendix F.6）
// ---------------------------------------------------------------------------

/// SVG endpoint 弧パラメータを cubic bézier セグメント群に変換し PathBuilder に積む。
/// `sx, sy`: 弧開始点（現在点）。`ex, ey`: 弧終端点。
#[allow(clippy::too_many_arguments)]
fn arc_to_bezier(
    b: &mut PathBuilder,
    mut rx: f64,
    mut ry: f64,
    phi_deg: f64,
    large_arc: bool,
    sweep: bool,
    ex: f64,
    ey: f64,
    sx: f64,
    sy: f64,
) {
    // 半径ゼロや始終点同一は直線に縮退。
    if rx.abs() < 1e-10 || ry.abs() < 1e-10 {
        b.line_to(ex as f32, ey as f32);
        return;
    }
    if (sx - ex).abs() < 1e-10 && (sy - ey).abs() < 1e-10 {
        return;
    }

    let phi = phi_deg.to_radians();
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();

    // F.6.5.1: (x1', y1')
    let dx = (sx - ex) * 0.5;
    let dy = (sy - ey) * 0.5;
    let x1p = cos_phi * dx + sin_phi * dy;
    let y1p = -sin_phi * dx + cos_phi * dy;

    // F.6.6.3: 半径を最小限拡大して接続を保証する。
    rx = rx.abs();
    ry = ry.abs();
    let x1p2 = x1p * x1p;
    let y1p2 = y1p * y1p;
    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let lambda = x1p2 / rx2 + y1p2 / ry2;
    if lambda > 1.0 {
        let s = lambda.sqrt();
        rx *= s;
        ry *= s;
    }
    let rx2 = rx * rx;
    let ry2 = ry * ry;

    // F.6.5.2: (cx', cy')
    let num = (rx2 * ry2 - rx2 * y1p2 - ry2 * x1p2).max(0.0);
    let den = rx2 * y1p2 + ry2 * x1p2;
    let sq = if den < 1e-10 { 0.0 } else { (num / den).sqrt() };
    let sign = if large_arc == sweep {
        -1.0_f64
    } else {
        1.0_f64
    };
    let cxp = sign * sq * rx * y1p / ry;
    let cyp = sign * sq * -ry * x1p / rx;

    // F.6.5.3: (cx, cy)
    let mx = (sx + ex) * 0.5;
    let my = (sy + ey) * 0.5;
    let cx = cos_phi * cxp - sin_phi * cyp + mx;
    let cy = sin_phi * cxp + cos_phi * cyp + my;

    // F.6.5.5–6: θ1, Δθ
    let theta1 = vec_angle(1.0, 0.0, (x1p - cxp) / rx, (y1p - cyp) / ry);
    let mut dtheta = vec_angle(
        (x1p - cxp) / rx,
        (y1p - cyp) / ry,
        (-x1p - cxp) / rx,
        (-y1p - cyp) / ry,
    );
    if !sweep && dtheta > 0.0 {
        dtheta -= 2.0 * PI;
    } else if sweep && dtheta < 0.0 {
        dtheta += 2.0 * PI;
    }

    // |Δθ| ≤ π/2 ずつに分割して cubic bézier に近似する。
    let n = ((dtheta.abs() / (PI / 2.0)).ceil() as u32).max(1);
    let d = dtheta / n as f64;
    let mut theta = theta1;
    for _ in 0..n {
        arc_segment(b, cx, cy, rx, ry, phi, theta, d);
        theta += d;
    }
}

/// 1 弧セグメント（|d| ≤ π/2）を cubic bézier に変換して PathBuilder に積む。
#[allow(clippy::too_many_arguments)]
fn arc_segment(
    b: &mut PathBuilder,
    cx: f64,
    cy: f64,
    rx: f64,
    ry: f64,
    phi: f64,
    theta: f64,
    d: f64,
) {
    // Dokter/Morken 近似: α = (4/3)·tan(d/4)。|d| ≤ π/2 のとき最大誤差は約 0.0003r 未満。
    let alpha = (d / 4.0).tan() * 4.0 / 3.0;
    let cos_phi = phi.cos();
    let sin_phi = phi.sin();
    let cos_t1 = theta.cos();
    let sin_t1 = theta.sin();
    let theta2 = theta + d;
    let cos_t2 = theta2.cos();
    let sin_t2 = theta2.sin();

    // 楕円上の点と接線方向（局所座標）。
    let p1 = (rx * cos_t1, ry * sin_t1);
    let dp1 = (alpha * (-rx * sin_t1), alpha * (ry * cos_t1));
    let p2 = (rx * cos_t2, ry * sin_t2);
    let dp2 = (alpha * (-rx * sin_t2), alpha * (ry * cos_t2));

    // 局所座標 → 世界座標（回転 phi + 中心平行移動）。
    let to_world = |lx: f64, ly: f64| -> (f32, f32) {
        (
            (cos_phi * lx - sin_phi * ly + cx) as f32,
            (sin_phi * lx + cos_phi * ly + cy) as f32,
        )
    };

    let (cp1x, cp1y) = to_world(p1.0 + dp1.0, p1.1 + dp1.1);
    let (cp2x, cp2y) = to_world(p2.0 - dp2.0, p2.1 - dp2.1);
    let (p2x, p2y) = to_world(p2.0, p2.1);

    b.cubic_to(cp1x, cp1y, cp2x, cp2y, p2x, p2y);
}

/// 2 次元ベクトル間の符号付き角度（ラジアン）。
fn vec_angle(ux: f64, uy: f64, vx: f64, vy: f64) -> f64 {
    let dot = ux * vx + uy * vy;
    let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt();
    let angle = (dot / len).clamp(-1.0, 1.0).acos();
    if ux * vy - uy * vx < 0.0 {
        -angle
    } else {
        angle
    }
}

// ---------------------------------------------------------------------------
// ペイント・ストロークヘルパ
// ---------------------------------------------------------------------------

/// ir::Color を tiny-skia の色へ変換する（アルファは 0–255 に丸め）。
fn to_skia_color(color: &Color) -> tiny_skia::Color {
    let alpha = (color.a * 255.0).round() as u8;
    tiny_skia::Color::from_rgba8(color.r, color.g, color.b, alpha)
}

fn solid_paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(to_skia_color(&color));
    paint
}

/// Strokes `path` unless its width is zero or less: tiny-skia draws a hairline for width 0,
/// whereas SVG `stroke-width="0"` (and Chart.js's falsy `borderWidth`) draws nothing.
fn stroke_drawn(
    pixmap: &mut Pixmap,
    path: &tiny_skia::Path,
    paint: &Paint<'_>,
    stroke: &Stroke,
    transform: Transform,
    mask: Option<&Mask>,
) {
    if stroke.width > 0.0 {
        pixmap.stroke_path(path, paint, stroke, transform, mask);
    }
}

fn make_stroke(width: f64) -> Stroke {
    Stroke {
        width: width as f32,
        ..Stroke::default()
    }
}

/// The SVG default `stroke-miterlimit`, kept by PNGs of scenes without a chart spec.
const SVG_MITER_LIMIT: f32 = 4.0;

/// Line cap and join for strokes under a `Prim::StrokeStyle` (butt / miter elsewhere),
/// and the miter limit of the whole chart.
#[derive(Clone, Copy, Debug, PartialEq)]
struct StrokeCapJoin {
    cap: LineCap,
    join: LineJoin,
    miter_limit: f32,
}

impl Default for StrokeCapJoin {
    fn default() -> Self {
        Self {
            cap: LineCap::default(),
            join: LineJoin::default(),
            miter_limit: SVG_MITER_LIMIT,
        }
    }
}

fn make_styled_stroke(width: f64, cap_join: StrokeCapJoin) -> Stroke {
    Stroke {
        width: width as f32,
        line_cap: match cap_join.cap {
            LineCap::Butt => tiny_skia::LineCap::Butt,
            LineCap::Round => tiny_skia::LineCap::Round,
            LineCap::Square => tiny_skia::LineCap::Square,
        },
        line_join: match cap_join.join {
            LineJoin::Miter => tiny_skia::LineJoin::Miter,
            LineJoin::Round => tiny_skia::LineJoin::Round,
            LineJoin::Bevel => tiny_skia::LineJoin::Bevel,
        },
        miter_limit: cap_join.miter_limit,
        ..Stroke::default()
    }
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    (dx * dx + dy * dy).sqrt()
}

/// Apply an SVG/Chart.js dash pattern while bounding tiny-skia's internal dash expansion.
fn apply_stroke_dash(stroke: &mut Stroke, dash: &[f64], offset: f64, path_length: f64) {
    if dash.is_empty() || !offset.is_finite() || !(offset as f32).is_finite() {
        return;
    }

    let mut dash_f32: Vec<f32> = dash.iter().map(|value| *value as f32).collect();
    if dash_f32
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return;
    }
    if !dash_f32.len().is_multiple_of(2) {
        dash_f32.extend_from_within(..);
    }
    let period: f64 = dash_f32.iter().map(|value| f64::from(*value)).sum();
    if !period.is_finite() || period <= 0.0 || !path_length.is_finite() {
        return;
    }
    const MAX_DASH_SEGMENTS: f64 = 500_000.0;
    if path_length / period > MAX_DASH_SEGMENTS {
        return;
    }
    if let Some(dash) = tiny_skia::StrokeDash::new(dash_f32, offset as f32) {
        stroke.dash = Some(dash);
    }
}

/// Control polygon length is an upper bound for each Bezier segment and protects
/// tiny-skia from pathological dash arrays on curved dataset paths.
fn path_length_upper_bound(path: &tiny_skia::Path) -> f64 {
    let mut length = 0.0;
    let mut current = None;
    let mut contour_start = None;
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(point) => {
                current = Some(point);
                contour_start = Some(point);
            }
            PathSegment::LineTo(end) => {
                if let Some(start) = current {
                    length += distance(point_xy(start), point_xy(end));
                }
                current = Some(end);
            }
            PathSegment::QuadTo(control, end) => {
                if let Some(start) = current {
                    length += distance(point_xy(start), point_xy(control));
                    length += distance(point_xy(control), point_xy(end));
                }
                current = Some(end);
            }
            PathSegment::CubicTo(control1, control2, end) => {
                if let Some(start) = current {
                    length += distance(point_xy(start), point_xy(control1));
                    length += distance(point_xy(control1), point_xy(control2));
                    length += distance(point_xy(control2), point_xy(end));
                }
                current = Some(end);
            }
            PathSegment::Close => {
                if let (Some(start), Some(end)) = (current, contour_start) {
                    length += distance(point_xy(start), point_xy(end));
                    current = Some(end);
                }
            }
        }
    }
    length
}

fn point_xy(point: Point) -> (f64, f64) {
    (f64::from(point.x), f64::from(point.y))
}

// ---------------------------------------------------------------------------
// テスト
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT as DEFAULT_FONT;
    use crate::frontend::chartjs;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct PixelBounds {
        left: u32,
        top: u32,
        right: u32,
        bottom: u32,
    }

    impl PixelBounds {
        fn width(self) -> u32 {
            self.right - self.left + 1
        }

        fn height(self) -> u32 {
            self.bottom - self.top + 1
        }
    }

    fn non_transparent_bounds(pixmap: &Pixmap) -> PixelBounds {
        let mut bounds = None;
        for (index, pixel) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            let x = index as u32 % pixmap.width();
            let y = index as u32 / pixmap.width();
            bounds = Some(match bounds {
                None => PixelBounds {
                    left: x,
                    top: y,
                    right: x,
                    bottom: y,
                },
                Some(PixelBounds {
                    left,
                    top,
                    right,
                    bottom,
                }) => PixelBounds {
                    left: left.min(x),
                    top: top.min(y),
                    right: right.max(x),
                    bottom: bottom.max(y),
                },
            });
        }
        bounds.expect("text must paint at least one pixel")
    }

    fn alpha_centroid(pixmap: &Pixmap) -> (f64, f64) {
        let mut alpha_sum = 0.0;
        let mut x_sum = 0.0;
        let mut y_sum = 0.0;
        for (index, pixel) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
            let alpha = pixel[3] as f64;
            if alpha == 0.0 {
                continue;
            }
            alpha_sum += alpha;
            x_sum += (index as u32 % pixmap.width()) as f64 * alpha;
            y_sum += (index as u32 / pixmap.width()) as f64 * alpha;
        }
        (x_sum / alpha_sum, y_sum / alpha_sum)
    }

    #[test]
    fn a_text_stroke_outlines_the_glyphs_under_the_fill() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let black = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let draw = |fill: Color, stroke: Option<crate::scene::TextStroke>| {
            let mut pixmap = Pixmap::new(128, 128).unwrap();
            render_stroked_text(
                &mut pixmap,
                64.0,
                64.0,
                40.0,
                Anchor::Middle,
                fill,
                stroke.as_ref(),
                None,
                "H",
                None,
                crate::ir::TextBaseline::Middle,
                None,
                None,
                &face,
                Transform::identity(),
                None,
                &mut GlyphCache::default(),
            );
            pixmap
        };
        let red = crate::scene::TextStroke {
            color: Color {
                r: 255,
                g: 0,
                b: 0,
                a: 1.0,
            },
            width: 8.0,
        };
        let plain = non_transparent_bounds(&draw(black, None));
        let outlined_pixmap = draw(black, Some(red));
        let outlined = non_transparent_bounds(&outlined_pixmap);
        // Half the width shows outside the glyph on each side.
        assert!(
            (7..=10).contains(&(outlined.width() - plain.width())),
            "{plain:?} {outlined:?}"
        );
        // The fill is drawn over the outline: the glyph's own pixels stay black.
        let centre_row = (plain.top + plain.bottom) / 2;
        let at = |pixmap: &Pixmap, x: u32, y: u32| pixmap.pixel(x, y).unwrap();
        let inside = (plain.left..=plain.right)
            .find(|&x| {
                at(&outlined_pixmap, x, centre_row).alpha() == 255
                    && at(&outlined_pixmap, x, centre_row).red() == 0
            })
            .is_some();
        assert!(inside, "black fill on top of the red outline");
        // A transparent fill leaves only the outline; a zero width draws nothing extra.
        let hollow = draw(Color { a: 0.0, ..black }, Some(red));
        assert_eq!(non_transparent_bounds(&hollow), outlined);
        let zero = crate::scene::TextStroke { width: 0.0, ..red };
        assert_eq!(non_transparent_bounds(&draw(black, Some(zero))), plain);
    }

    #[test]
    fn a_bold_text_stroke_outlines_the_emboldened_glyphs() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let black = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let draw = |stroke: Option<&crate::scene::TextStroke>| {
            let mut pixmap = Pixmap::new(256, 256).unwrap();
            render_stroked_text(
                &mut pixmap,
                128.0,
                128.0,
                100.0,
                Anchor::Middle,
                black,
                stroke,
                None,
                "H",
                None,
                crate::ir::TextBaseline::Middle,
                Some("bold"),
                None,
                &face,
                Transform::identity(),
                None,
                &mut GlyphCache::default(),
            );
            pixmap
        };
        let red = crate::scene::TextStroke {
            color: Color {
                r: 255,
                g: 0,
                b: 0,
                a: 1.0,
            },
            width: 2.0,
        };
        let bold = non_transparent_bounds(&draw(None));
        let outlined_pixmap = draw(Some(&red));
        let outlined = non_transparent_bounds(&outlined_pixmap);
        // A thin outline still shows outside the emboldened fill (1px on each side).
        assert!(
            (1..=3).contains(&(outlined.width() - bold.width())),
            "{bold:?} {outlined:?}"
        );
        let edge = outlined_pixmap
            .pixel(outlined.left, (outlined.top + outlined.bottom) / 2)
            .unwrap();
        assert!(edge.red() > 0 && edge.green() == 0, "{edge:?}");
    }

    #[test]
    fn a_tiny_blur_keeps_a_finite_kernel() {
        // `2 * sigma^2` underflows to 0 here; the kernel must still weigh the centre 1.
        assert_eq!(gaussian_weights(5e-201), vec![0.0, 1.0, 0.0]);
    }

    #[test]
    fn blurs_keep_the_ink_and_spread_it_evenly() {
        // 2.5 and 4.2 take odd and even box sizes (5 and 8).
        for sigma in [0.8, 2.5, 4.2] {
            let mut line = vec![0u8; 64 * 4];
            line[32 * 4..32 * 4 + 4].copy_from_slice(&[200, 100, 50, 200]);
            let mut scratch = vec![0u8; line.len()];
            let mut prefix = vec![0u64; line.len() + 4];
            blur_line(
                &mut line,
                &mut scratch,
                &mut prefix,
                &gaussian_weights(sigma),
                sigma,
            );
            let alpha: Vec<u32> = line.chunks(4).map(|p| u32::from(p[3])).collect();
            let total: u32 = alpha.iter().sum();
            assert!((190..=210).contains(&total), "sigma {sigma}: {total}");
            let peak = alpha
                .iter()
                .copied()
                .enumerate()
                .max_by_key(|(_, a)| *a)
                .unwrap();
            assert!((31..=33).contains(&peak.0), "centred: {peak:?}");
            // The spread grows with sigma.
            for k in 1..20 {
                assert_eq!(
                    alpha[32 - k],
                    alpha[32 + k],
                    "sigma {sigma}: symmetric at {k}"
                );
            }
            let spread = alpha.iter().filter(|a| **a > 0).count();
            assert!(spread as f64 >= 2.0 * sigma, "sigma {sigma}: {spread}");
        }
    }

    #[test]
    fn a_text_shadow_casts_a_blurred_copy_under_the_text() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let black = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let red = Color {
            r: 255,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let draw = |shadow: Option<crate::scene::TextShadow>, cache: &mut GlyphCache| {
            let mut pixmap = Pixmap::new(160, 128).unwrap();
            render_stroked_text(
                &mut pixmap,
                80.0,
                64.0,
                40.0,
                Anchor::Middle,
                black,
                None,
                shadow.as_ref(),
                "H",
                None,
                crate::ir::TextBaseline::Middle,
                None,
                None,
                &face,
                Transform::identity(),
                None,
                cache,
            );
            pixmap
        };
        let plain = non_transparent_bounds(&draw(None, &mut GlyphCache::default()));
        let shadow = crate::scene::TextShadow {
            color: red,
            blur: 12.0,
        };
        let shadowed = draw(Some(shadow), &mut GlyphCache::default());
        let bounds = non_transparent_bounds(&shadowed);
        // The blur (sigma 6) reaches well past the glyph, in red.
        assert!(bounds.left + 8 < plain.left && bounds.right > plain.right + 8);
        let halo = shadowed
            .pixel(plain.left - 4, (plain.top + plain.bottom) / 2)
            .unwrap();
        assert!(
            halo.alpha() > 0 && halo.red() > 0 && halo.green() == 0,
            "{halo:?}"
        );
        // The text itself stays black on top.
        let mut inked = (plain.left..=plain.right)
            .map(|x| shadowed.pixel(x, (plain.top + plain.bottom) / 2).unwrap());
        assert!(inked.any(|p| p.alpha() == 255 && p.red() == 0));
        // An exhausted shadow budget leaves the shadow out.
        let mut spent = GlyphCache {
            shadow_pixels: 10,
            ..GlyphCache::default()
        };
        assert_eq!(
            non_transparent_bounds(&draw(Some(shadow), &mut spent)),
            plain
        );
    }

    #[test]
    fn baseline_rotation_uses_the_svg_text_anchor() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let draw = |rotate_deg| {
            let mut pixmap = Pixmap::new(128, 128).unwrap();
            render_text(
                &mut pixmap,
                64.0,
                64.0,
                24.0,
                Anchor::Middle,
                Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 1.0,
                },
                "A",
                rotate_deg,
                crate::ir::TextBaseline::Top,
                None,
                None,
                &face,
                Transform::identity(),
                None,
                &mut GlyphCache::default(),
            );
            pixmap
        };
        let unrotated = draw(None);
        let rotated = draw(Some(90.0));
        let (x, y) = (64.0, 64.0);
        let (center_x, center_y) = alpha_centroid(&unrotated);
        let expected = (x - (center_y - y), y + (center_x - x));
        let actual = alpha_centroid(&rotated);
        assert!(
            (actual.0 - expected.0).abs() < 1.0 && (actual.1 - expected.1).abs() < 1.0,
            "rotated text centroid {actual:?} should match anchor rotation {expected:?}"
        );
    }

    #[test]
    fn glyph_outlines_follow_the_run_variation_coords() {
        let bytes = include_bytes!("../tests/fixtures/fonts/wght-variable.ttf");
        let font = peniko::FontData::new(peniko::Blob::from(bytes.to_vec()), 0);
        let face = skrifa::FontRef::new(bytes).unwrap();
        let gid = face.charmap().map('A').unwrap().to_u32();
        let width = |coords: &[skrifa::instance::NormalizedCoord]| {
            build_canonical_glyph_path(&font, gid, coords)
                .unwrap()
                .bounds()
                .width()
        };
        assert_eq!(width(&[]), 200.0);
        assert_eq!(
            width(&[skrifa::instance::NormalizedCoord::from_f32(1.0)]),
            800.0
        );
    }

    #[test]
    fn primary_face_runs_are_identified_without_comparing_font_bytes() {
        // 同梱フォントと、コピーして登録するカスタムフォントのどちらでも、先頭フェイスの
        // ランはコンテキストが持つバッファそのものを指す(ポインタ比較で見つかる)。
        let custom = DEFAULT_FONT.to_vec();
        for bytes in [DEFAULT_FONT, custom.as_slice()] {
            let face = crate::text::TextMeasurer::new(bytes).unwrap();
            let shaped = face.shape("Ag", 12.0);
            assert!(!shaped.runs.is_empty());
            assert!(
                shaped
                    .runs
                    .iter()
                    .all(|run| is_context_font(run, face.context()))
            );
        }
        // 別コンテキストに同じ内容を登録しても、そちらのランは一致しない。
        let other = crate::text::TextMeasurer::new(custom.as_slice()).unwrap();
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let run = &other.shape("A", 12.0).runs[0];
        assert!(!is_context_font(run, face.context()));
    }

    #[test]
    fn collection_runs_share_coords_between_advance_and_outline() {
        // 2 フェイスのコレクション(既定 wght が 100 と 400、生成スクリプトは同じディレクトリ)。
        // 先頭フェイスの既定(100)でシェーピングすると、"B" は 2 番目のフェイスの既定外の位置に
        // なる。どの位置でも箱グリフは advance − 輪郭幅 = 100 units なので、ランの座標で取った
        // 輪郭幅とシェーピングの advance がこの関係を満たせば両者は同じ位置を使っている。
        let face = crate::text::TextMeasurer::new(include_bytes!(
            "../tests/fixtures/fonts/wght-collection.ttc"
        ))
        .unwrap();
        let shaped = face.shape("AB", 100.0);
        let glyphs: Vec<_> = shaped
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(move |g| (run, *g)))
            .collect();
        assert_eq!(glyphs.len(), 2);
        let (run_b, _) = glyphs[1];
        assert_eq!(run_b.font.index, 1, "B comes from the second face");
        assert!(
            run_b.coords.iter().any(|c| c.to_bits() != 0),
            "B is shaped away from its face's default location"
        );
        for (i, (run, (gid, x, _))) in glyphs.iter().enumerate() {
            let next_x = glyphs.get(i + 1).map_or(shaped.width, |(_, g)| g.1);
            let advance = next_x - x;
            let outline = build_canonical_glyph_path(&run.font, *gid, &run.coords)
                .unwrap()
                .bounds()
                .width()
                * run.font_size
                / 1000.0;
            assert!(
                (advance - outline - 10.0).abs() < 0.01,
                "glyph {i}: advance {advance} vs outline {outline}"
            );
        }
    }

    #[test]
    fn huge_text_sizes_render_at_the_requested_size() {
        // 同じデバイス上の大きさ(24px × 4 = 96px)を、通常サイズと shodo の上限
        // (1e6px)を超えるサイズ + 極小スケールの 2 通りで描き、インクの外接矩形を比べる。
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let ink_box = |k: f64| {
            let scene = Scene {
                width: 180.0 * k,
                height: 180.0 * k,
                items: vec![Prim::Text {
                    x: 20.0 * k,
                    y: 120.0 * k,
                    size: 24.0 * k,
                    anchor: Anchor::Start,
                    fill: Color {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 1.0,
                    },
                    content: "HW".into(),
                    rotate_deg: None,
                }],
            };
            let pixmap = scene_to_pixmap(&scene, (4.0 / k) as f32, &face, &PNG_LIMITS).unwrap();
            let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
            for (index, pixel) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
                if pixel[3] > 127 {
                    let (x, y) = (index as u32 % pixmap.width(), index as u32 / pixmap.width());
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
            assert!(x1 > x0 && y1 > y0, "text is painted");
            (x0, y0, x1, y1)
        };
        let normal = ink_box(1.0);
        let huge = ink_box(1.0e8 / 24.0);
        for (a, b) in [
            (normal.0, huge.0),
            (normal.1, huge.1),
            (normal.2, huge.2),
            (normal.3, huge.3),
        ] {
            assert!(a.abs_diff(b) <= 1, "normal {normal:?} vs huge {huge:?}");
        }
    }

    fn text_pixmap(anchor: Anchor, rotate_deg: Option<f64>, scale: f32) -> Pixmap {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = Scene {
            width: 180.0,
            height: 180.0,
            items: vec![Prim::Text {
                x: 90.0,
                y: 90.0,
                size: 24.0,
                anchor,
                fill: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 1.0,
                },
                content: "Rotate".into(),
                rotate_deg,
            }],
        };
        scene_to_pixmap(&scene, scale, &face, &PNG_LIMITS).unwrap()
    }

    fn styled_text_baseline_pixmap(baseline: crate::ir::TextBaseline) -> Pixmap {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = Scene {
            width: 180.0,
            height: 140.0,
            items: vec![Prim::StyledText(Box::new(crate::scene::StyledText {
                x: 20.0,
                y: 70.0,
                size: 24.0,
                anchor: Anchor::Start,
                fill: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 1.0,
                },
                content: "Hg".into(),
                rotate_deg: None,
                baseline,
                font_family: None,
                font_weight: None,
                font_style: None,
                stroke: None,
                shadow: None,
            }))],
        };
        scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap()
    }

    #[test]
    fn text_rotation_uses_anchor_in_user_space_before_output_scale() {
        for anchor in [Anchor::Start, Anchor::Middle, Anchor::End] {
            let horizontal_1x = non_transparent_bounds(&text_pixmap(anchor, None, 1.0));
            let rotated_1x = non_transparent_bounds(&text_pixmap(anchor, Some(-90.0), 1.0));
            assert!(
                horizontal_1x.width() > horizontal_1x.height(),
                "{anchor:?}: {horizontal_1x:?}"
            );
            assert!(
                rotated_1x.height() > rotated_1x.width(),
                "{anchor:?}: {rotated_1x:?}"
            );

            let horizontal_2x = non_transparent_bounds(&text_pixmap(anchor, None, 2.0));
            let rotated_2x = non_transparent_bounds(&text_pixmap(anchor, Some(-90.0), 2.0));
            for (at_1x, at_2x) in [(horizontal_1x, horizontal_2x), (rotated_1x, rotated_2x)] {
                for (twice, scaled) in [
                    (at_1x.left * 2, at_2x.left),
                    (at_1x.top * 2, at_2x.top),
                    (at_1x.right * 2, at_2x.right),
                    (at_1x.bottom * 2, at_2x.bottom),
                ] {
                    assert!(
                        twice.abs_diff(scaled) <= 2,
                        "{anchor:?}: 1x={at_1x:?}, 2x={at_2x:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn styled_text_baseline_changes_native_pixel_placement() {
        let alphabetic = non_transparent_bounds(&styled_text_baseline_pixmap(
            crate::ir::TextBaseline::Alphabetic,
        ));
        let top =
            non_transparent_bounds(&styled_text_baseline_pixmap(crate::ir::TextBaseline::Top));
        let middle = non_transparent_bounds(&styled_text_baseline_pixmap(
            crate::ir::TextBaseline::Middle,
        ));
        let bottom = non_transparent_bounds(&styled_text_baseline_pixmap(
            crate::ir::TextBaseline::Bottom,
        ));

        assert!(
            top.top > middle.top && middle.top > alphabetic.top && alphabetic.top > bottom.top,
            "baseline alignment should move glyphs relative to their anchor: top={top:?}, middle={middle:?}, alphabetic={alphabetic:?}, bottom={bottom:?}"
        );
    }

    #[test]
    fn non_finite_text_rotation_preserves_unrotated_pixels() {
        for rotate_deg in [Some(f64::NAN), Some(f64::INFINITY), Some(f64::NEG_INFINITY)] {
            assert_eq!(
                text_pixmap(Anchor::Middle, rotate_deg, 1.0).data(),
                text_pixmap(Anchor::Middle, None, 1.0).data()
            );
        }
    }

    #[test]
    fn finite_text_rotation_normalizes_full_and_large_turns_in_f64() {
        let unrotated = text_pixmap(Anchor::Middle, None, 1.0);
        for rotate_deg in [360.0, -360.0, 720.0, -1_080.0] {
            assert_eq!(
                text_pixmap(Anchor::Middle, Some(rotate_deg), 1.0).data(),
                unrotated.data(),
                "{rotate_deg} degrees must use the exact unrotated path"
            );
        }

        assert_eq!(
            text_pixmap(Anchor::Middle, Some(450.0), 1.0).data(),
            text_pixmap(Anchor::Middle, Some(90.0), 1.0).data()
        );

        let huge_angle = f64::MAX;
        let normalized = huge_angle % 360.0;
        assert!(huge_angle > f64::from(f32::MAX));
        assert_ne!(normalized, 0.0);
        assert_eq!(
            text_pixmap(Anchor::Middle, Some(huge_angle), 1.0).data(),
            text_pixmap(Anchor::Middle, Some(normalized), 1.0).data()
        );
    }

    fn bar_spec() -> crate::ir::ChartSpec {
        chartjs::parse(
            r#"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"label":"売上","data":[10,20,30]}]}}"#,
            false,
        )
        .unwrap()
    }

    /// 不透明背景の spec（bar_spec に白背景を付与）。
    /// 色コード `#ffffff` を含むため `"#` を含まない `r##"..."##` デリミタを使う。
    fn opaque_bar_spec() -> crate::ir::ChartSpec {
        chartjs::parse(
            r##"{"type":"bar","data":{"labels":["A","B","C"],"datasets":[{"label":"売上","data":[10,20,30]}]},"options":{"theme":{"backgroundColor":"#ffffff"}}}"##,
            false,
        )
        .unwrap()
    }

    #[test]
    fn rasterizes_to_valid_png() {
        let png = render_chart_to_png(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        assert_eq!(&png[0..4], &[0x89, b'P', b'N', b'G']);
        assert!(png.len() > 100);
    }

    #[test]
    fn scale_increases_size() {
        let small = render_chart_to_png(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        let large = render_chart_to_png(&bar_spec(), 2.0, DEFAULT_FONT).unwrap();
        assert!(large.len() > small.len());
    }

    #[test]
    fn non_positive_scale_falls_back_to_one() {
        let normal = render_chart_to_png(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        let fallback = render_chart_to_png(&bar_spec(), 0.0, DEFAULT_FONT).unwrap();
        assert_eq!(&fallback[0..4], &[0x89, b'P', b'N', b'G']);
        assert_eq!(normal.len(), fallback.len());
    }

    #[test]
    fn png_is_byte_deterministic() {
        let a = render_chart_to_png(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        let b = render_chart_to_png(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        assert_eq!(a, b, "直接描画の出力は決定的でなければならない");
    }

    /// 自前の PNG エンコードは `High` で tiny-skia の `encode_png()` と
    /// バイト単位で完全一致しなければならない（部分α=AA縁を含む実チャートで検証）。
    /// 一致しないと golden 回帰・公開出力変化を招く。
    #[test]
    fn encode_png_high_matches_tiny_skia_byte_for_byte() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let measurer = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = crate::layout::build_scene(&bar_spec(), &measurer);
        let mut pixmap = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();

        // tiny-skia の参照出力（premultiplied→straight を全画素 demultiply）。
        // encode_png_fast は pixmap を in-place で straight 化するため、参照出力を先に取る。
        let expected = pixmap.encode_png().unwrap();
        // bar_spec は背景なし → 非 opaque → skip=false（従来どおり全画素 demultiply）。
        let actual = encode_png_fast(&mut pixmap, PngCompression::High, false).unwrap();

        assert_eq!(
            actual, expected,
            "High の PNG encode は tiny-skia encode_png とバイト一致でなければならない"
        );
    }

    /// opaque 背景では demultiply をスキップしても tiny-skia の全画素 demultiply と
    /// バイト一致しなければならない（全画素 α==255 で premult==straight）。
    #[test]
    fn encode_png_high_opaque_bg_skip_matches_tiny_skia_byte_for_byte() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let measurer = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = crate::layout::build_scene(&opaque_bar_spec(), &measurer);
        assert!(scene.has_opaque_background());

        let mut pixmap = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();
        // 参照: tiny-skia の全画素 demultiply（&self、pixmap を破壊しない）。
        let expected = pixmap.encode_png().unwrap();
        // スキップ経路（demultiply を呼ばない）。opaque なので一致するはず。
        let actual = encode_png_fast(&mut pixmap, PngCompression::High, true).unwrap();
        assert_eq!(
            actual, expected,
            "opaque skip 経路は tiny-skia encode_png とバイト一致でなければならない"
        );
    }

    /// 部分α内容(AA 縁)で誤って skip すると tiny-skia の全 demultiply と食い違う。
    /// = demultiply は load-bearing であり、opaque skip テストの一致は guard が
    /// 部分α画素の存在を排除しているからこそ意味を持つ、ことの証明。
    #[test]
    fn encode_png_fast_wrong_skip_on_partial_alpha_diverges() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let measurer = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        // bar_spec は背景なし → AA 縁に部分α画素がある。
        let scene = crate::layout::build_scene(&bar_spec(), &measurer);
        let mut pixmap = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();
        let expected = pixmap.encode_png().unwrap(); // 全画素 demultiply（正しい出力）
        let wrongly_skipped = encode_png_fast(&mut pixmap, PngCompression::High, true).unwrap();
        assert_ne!(
            wrongly_skipped, expected,
            "部分α内容で skip すると出力は食い違うはず（demultiply は load-bearing）"
        );
    }

    /// スキップ判定: opaque + 整数 scale は true、非 opaque は false、
    /// opaque + 丸め上げ分数 scale は false（安全側で従来スキャンへ）。
    #[test]
    fn all_pixels_opaque_decision() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let measurer = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();

        let op = crate::layout::build_scene(&opaque_bar_spec(), &measurer);
        let pm1 = scene_to_pixmap(&op, 1.0, &face, &PNG_LIMITS).unwrap();
        assert!(all_pixels_opaque(&op, &pm1, 1.0), "opaque+整数は skip 可");
        let pm2 = scene_to_pixmap(&op, 2.0, &face, &PNG_LIMITS).unwrap();
        assert!(
            all_pixels_opaque(&op, &pm2, 2.0),
            "opaque+整数(2x)は skip 可"
        );

        // op.width に依存せず丸め上げを強制: width*scale = width+0.5 →
        // round=width+1 > width+0.5 → 被覆保証不可（安全側で skip 不可）。
        let round_up_scale = 1.0 + 0.5 / op.width as f32;
        let pmf = scene_to_pixmap(&op, round_up_scale, &face, &PNG_LIMITS).unwrap();
        assert!(
            !all_pixels_opaque(&op, &pmf, round_up_scale),
            "丸め上げは skip 不可"
        );

        let non = crate::layout::build_scene(&bar_spec(), &measurer);
        let pmn = scene_to_pixmap(&non, 1.0, &face, &PNG_LIMITS).unwrap();
        assert!(
            !all_pixels_opaque(&non, &pmn, 1.0),
            "非 opaque は skip 不可"
        );
    }

    /// バッファ長が寸法と矛盾する場合、エンコードはエラーを返さなければならない
    /// (パニックや不正 PNG にしない)。
    #[test]
    fn encode_rgba_png_rejects_mismatched_buffer() {
        // 10×10 RGBA は 400 バイト必要。4 バイトしか渡さなければ Err。
        let result = encode_rgba_png(&[0u8; 4], 10, 10, PngCompression::Fast);
        assert!(result.is_err());
    }

    /// 圧縮プリセットは可逆でなければならない(全モードが同一ピクセルへデコード)。
    /// かつ High/Balanced は Fast よりサイズが小さくなければならない(本機能の目的)。
    #[test]
    fn compression_modes_are_pixel_identical_and_smaller() {
        let spec = bar_spec();
        let fast =
            render_chart_to_png_with(&spec, 1.0, DEFAULT_FONT, PngCompression::Fast).unwrap();
        let balanced =
            render_chart_to_png_with(&spec, 1.0, DEFAULT_FONT, PngCompression::Balanced).unwrap();
        let high =
            render_chart_to_png_with(&spec, 1.0, DEFAULT_FONT, PngCompression::High).unwrap();

        // 可逆: 全モードが同一ピクセルへデコードされる。
        let pf = Pixmap::decode_png(&fast).unwrap();
        let pb = Pixmap::decode_png(&balanced).unwrap();
        let ph = Pixmap::decode_png(&high).unwrap();
        assert_eq!(
            pf.data(),
            pb.data(),
            "Balanced は Fast とピクセル一致でなければならない"
        );
        assert_eq!(
            pf.data(),
            ph.data(),
            "High は Fast とピクセル一致でなければならない"
        );

        // 目的: より強い圧縮はより小さい出力。
        assert!(
            balanced.len() < fast.len(),
            "Balanced は Fast より小さいはず"
        );
        assert!(high.len() < fast.len(), "High は Fast より小さいはず");
    }

    /// 既定の `render_chart_to_png` は Balanced を使う(ライブラリ全体で一貫した既定)。
    /// CLI・各バインディング・直接 API がすべて同一の既定出力になることの回帰。
    #[test]
    fn default_render_is_balanced_compression() {
        let spec = bar_spec();
        let default = render_chart_to_png(&spec, 1.0, DEFAULT_FONT).unwrap();
        let balanced =
            render_chart_to_png_with(&spec, 1.0, DEFAULT_FONT, PngCompression::Balanced).unwrap();
        assert_eq!(
            default, balanced,
            "既定は Balanced とバイト一致でなければならない"
        );
        assert_eq!(PngCompression::default(), PngCompression::Balanced);
    }

    /// 各モードは決定的(同一入力→同一バイト)でなければならない。
    #[test]
    fn compression_modes_are_deterministic() {
        let spec = bar_spec();
        for c in [
            PngCompression::Fast,
            PngCompression::Balanced,
            PngCompression::High,
        ] {
            let a = render_chart_to_png_with(&spec, 1.0, DEFAULT_FONT, c).unwrap();
            let b = render_chart_to_png_with(&spec, 1.0, DEFAULT_FONT, c).unwrap();
            assert_eq!(a, b, "{c:?} は決定的でなければならない");
        }
    }

    #[test]
    fn with_invalid_font_is_err() {
        assert!(render_chart_to_png(&bar_spec(), 1.0, b"not a font").is_err());
    }

    #[test]
    fn oversized_area_is_err() {
        let mut spec = bar_spec();
        // 8001×8001 = 64_016_001 > 64_000_000
        spec.width = 8001.0;
        spec.height = 8001.0;
        let err = render_chart_to_png(&spec, 1.0, DEFAULT_FONT);
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("exceeds"));
    }

    fn circle_scene(radius: f64, stroke_width: f64) -> Scene {
        Scene {
            width: 20.0,
            height: 20.0,
            items: vec![Prim::Circle {
                cx: 10.0,
                cy: 10.0,
                r: radius,
                fill: Color {
                    r: 54,
                    g: 162,
                    b: 235,
                    a: 1.0,
                },
                stroke: Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 1.0,
                },
                stroke_width,
            }],
        }
    }

    #[test]
    fn circle_device_bounds_reject_scale_dependent_fixed_point_overflow() {
        let scene = circle_scene(500_000.0, 0.0);
        assert!(scene_to_png(&scene, 1.0, DEFAULT_FONT).is_ok());
        assert_eq!(
            scene_to_png(&scene, 10.0, DEFAULT_FONT),
            Err("raster circle device bounds exceed safe coordinate limit of 4000000 px".into())
        );
    }

    #[test]
    fn circle_device_bounds_include_stroke_extent() {
        let scene = circle_scene(3_999_990.0, 40.0);
        assert_eq!(
            scene_to_png(&scene, 1.0, DEFAULT_FONT),
            Err("raster circle device bounds exceed safe coordinate limit of 4000000 px".into())
        );
    }

    fn clipped_path_scene(
        d: &str,
        fill: Option<Color>,
        stroke: Option<Color>,
        stroke_width: f64,
    ) -> Scene {
        Scene {
            width: 40.0,
            height: 40.0,
            items: vec![Prim::ClippedPath {
                d: d.to_string(),
                fill,
                stroke,
                stroke_width,
                clip: Box::new(crate::scene::ClipRect {
                    x: 0.0,
                    y: 0.0,
                    w: 40.0,
                    h: 40.0,
                }),
            }],
        }
    }

    #[test]
    fn clipped_path_device_bounds_check_output_scale_and_stroke_extent() {
        let off_canvas = clipped_path_scene(
            "M 2100000 10 L 2100002 10 L 2100002 12 L 2100000 12 Z",
            Some(Color {
                r: 54,
                g: 162,
                b: 235,
                a: 1.0,
            }),
            None,
            0.0,
        );
        let scale_error = match scene_to_png(&off_canvas, 2.0, DEFAULT_FONT) {
            Err(error) => error,
            Ok(_) => panic!("off-canvas clipped path must fail before rasterization"),
        };
        assert!(
            scale_error.contains("clipped path device bounds"),
            "{scale_error}"
        );

        let thick_stroke = clipped_path_scene(
            "M 1000000 10 L 1000002 10 L 1000002 12 L 1000000 12 Z",
            None,
            Some(Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            }),
            1_100_000.0,
        );
        let stroke_error = match scene_to_png(&thick_stroke, 1.5, DEFAULT_FONT) {
            Err(error) => error,
            Ok(_) => panic!("clipped path stroke extent must fail before rasterization"),
        };
        assert!(
            stroke_error.contains("clipped path device bounds"),
            "{stroke_error}"
        );
    }

    #[test]
    fn circle_device_bounds_preserve_invalid_circle_no_draw_semantics() {
        for radius in [f64::NAN, f64::INFINITY, -1.0] {
            let scene = circle_scene(radius, 0.0);
            assert_eq!(validate_circle_device_bounds(&scene, 1.0), Ok(()));
        }

        for (cx, cy) in [(f64::NAN, 10.0), (10.0, f64::INFINITY)] {
            let mut scene = circle_scene(3.0, 0.0);
            if let Prim::Circle {
                cx: scene_cx,
                cy: scene_cy,
                ..
            } = &mut scene.items[0]
            {
                *scene_cx = cx;
                *scene_cy = cy;
            }
            assert_eq!(validate_circle_device_bounds(&scene, 1.0), Ok(()));
        }
    }

    #[test]
    fn normal_circle_radii_render_at_supported_scales() {
        let scene = circle_scene(3.0, 1.0);
        for scale in [1.0, 2.0, 10.0] {
            let png = scene_to_png(&scene, scale, DEFAULT_FONT).unwrap();
            assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G'], "scale={scale}");
        }
    }

    #[test]
    fn pie_chart_renders() {
        let spec = chartjs::parse(
            r#"{"type":"pie","data":{"labels":["X","Y"],"datasets":[{"data":[40,60]}]}}"#,
            false,
        )
        .unwrap();
        let png = render_chart_to_png(&spec, 1.0, DEFAULT_FONT).unwrap();
        assert_eq!(&png[0..4], &[0x89, b'P', b'N', b'G']);
    }

    #[test]
    fn line_chart_with_tension_renders() {
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["A","B","C"],"datasets":[{"data":[1,3,2],"tension":0.4}]}}"#,
            false,
        )
        .unwrap();
        let png = render_chart_to_png(&spec, 1.0, DEFAULT_FONT).unwrap();
        assert_eq!(&png[0..4], &[0x89, b'P', b'N', b'G']);
    }

    #[test]
    fn radar_chart_renders() {
        let spec = chartjs::parse(
            r#"{"type":"radar","data":{"labels":["A","B","C"],"datasets":[{"data":[10,20,15]}]}}"#,
            false,
        )
        .unwrap();
        let png = render_chart_to_png(&spec, 1.0, DEFAULT_FONT).unwrap();
        assert_eq!(&png[0..4], &[0x89, b'P', b'N', b'G']);
    }

    #[test]
    fn clipped_path_mask_keeps_stroke_only_intersections_inside_the_rect() {
        let scene = Scene {
            width: 40.0,
            height: 40.0,
            items: vec![Prim::ClippedPath {
                d: "M 8 20 L 9 19 L 9.5 20 L 9 21 Z".into(),
                fill: None,
                stroke: Some(Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 1.0,
                }),
                stroke_width: 8.0,
                clip: Box::new(crate::scene::ClipRect {
                    x: 10.0,
                    y: 10.0,
                    w: 20.0,
                    h: 20.0,
                }),
            }],
        };
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let pixmap = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();
        let mut visible = 0;
        for (index, pixel) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            visible += 1;
            let x = index as u32 % pixmap.width();
            let y = index as u32 / pixmap.width();
            assert!((10..30).contains(&x), "outside clip at ({x}, {y})");
            assert!((10..30).contains(&y), "outside clip at ({x}, {y})");
        }
        assert!(visible > 0, "clipped path still draws inside its clip");
    }

    #[test]
    fn parse_path_data_m_l_z() {
        let path = parse_path_data("M 10 20 L 30 40 Z");
        assert!(path.is_some(), "M/L/Z パスはパース可能");
    }

    #[test]
    fn parse_path_data_cubic() {
        let path = parse_path_data("M 0 0 C 10 5 20 5 30 0");
        assert!(path.is_some(), "cubic bézier パスはパース可能");
    }

    #[test]
    fn parse_path_data_arc() {
        // 半円弧（pie スライスと同様の形式）
        let path = parse_path_data("M 100 50 A 50 50 0 0 1 150 100");
        assert!(path.is_some(), "arc パスはパース可能");
    }

    #[test]
    fn parse_path_data_unknown_command_is_none() {
        assert!(
            parse_path_data("M 0 0 Q 5 5 10 0").is_none(),
            "Q コマンドは非対応"
        );
    }

    #[test]
    fn rasterizes_to_valid_webp() {
        let webp = render_chart_to_webp(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        // WebP ファイルシグネチャ: "RIFF....WEBP"
        assert_eq!(&webp[0..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
        assert!(webp.len() > 100);
    }

    #[test]
    fn webp_scale_increases_size() {
        let small = render_chart_to_webp(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        let large = render_chart_to_webp(&bar_spec(), 2.0, DEFAULT_FONT).unwrap();
        assert!(large.len() > small.len());
    }

    #[test]
    fn webp_is_byte_deterministic() {
        let a = render_chart_to_webp(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        let b = render_chart_to_webp(&bar_spec(), 1.0, DEFAULT_FONT).unwrap();
        assert_eq!(a, b, "WebP 出力は決定的でなければならない");
    }

    /// WebP も opaque 時に demultiply をスキップして byte 一致すること。
    /// 参照 = 全画素 demultiply 後にエンコード、実測 = スキップしてエンコード。
    #[test]
    fn webp_opaque_bg_skip_matches_full_demultiply_byte_for_byte() {
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let measurer = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let scene = crate::layout::build_scene(&opaque_bar_spec(), &measurer);
        assert!(scene.has_opaque_background());

        let mut ref_pm = scene_to_pixmap(&scene, 1.0, &face, &WEBP_LIMITS).unwrap();
        let skip_pm = ref_pm.clone();
        demultiply_in_place(&mut ref_pm);
        let expected = encode_pixmap_webp(&ref_pm).unwrap();
        let actual = encode_pixmap_webp(&skip_pm).unwrap();

        assert_eq!(
            actual, expected,
            "opaque WebP skip 経路は全 demultiply 経路とバイト一致でなければならない"
        );
    }

    /// WebP と PNG は同一 spec を同一ピクセルへエンコードすること(end-to-end)。
    /// 非 opaque(demultiply 分岐)と opaque(skip 分岐)の両方を通し、guard 誤配線
    /// (例: `!` 脱落で premultiplied のまま WebP 出力)を AA 縁のズレとして捕捉する。
    ///
    /// 両経路とも同じ straight RGBA を lossless に書くが、デコーダの alpha 規約が違う:
    /// `image` の WebP デコードは straight を返し、tiny-skia の `decode_png` は
    /// `premultiply_u8` で premultiplied 化して返す。straight→premult→straight の
    /// round-trip は低 α 縁で丸め損失があるため、WebP 側を tiny-skia と同一の
    /// `premultiply_u8`(= `ColorU8::premultiply`)で premultiplied 空間へ揃えてから
    /// 厳密比較する。両者が同じ straight 値を書いていれば byte 一致する。
    #[test]
    fn webp_and_png_decode_to_identical_pixels() {
        for (name, spec) in [("non_opaque", bar_spec()), ("opaque", opaque_bar_spec())] {
            let webp = render_chart_to_webp(&spec, 1.0, DEFAULT_FONT).unwrap();
            let png =
                render_chart_to_png_with(&spec, 1.0, DEFAULT_FONT, PngCompression::Fast).unwrap();
            let webp_rgba = image::load_from_memory_with_format(&webp, image::ImageFormat::WebP)
                .unwrap()
                .to_rgba8();
            let png_pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
            assert_eq!(webp_rgba.width(), png_pm.width(), "{name} width");
            assert_eq!(webp_rgba.height(), png_pm.height(), "{name} height");

            // WebP の straight RGBA を tiny-skia と同一の premultiply で揃える。
            let webp_premul: Vec<u8> = webp_rgba
                .pixels()
                .flat_map(|p| {
                    let pm = tiny_skia::ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply();
                    [pm.red(), pm.green(), pm.blue(), pm.alpha()]
                })
                .collect();
            assert_eq!(
                webp_premul.as_slice(),
                png_pm.data(),
                "{name}: WebP と PNG は同一ピクセルへエンコードすべき（premultiplied 空間で厳密一致）"
            );
        }
    }

    #[test]
    fn webp_oversized_area_is_err() {
        let mut spec = bar_spec();
        spec.width = 8001.0;
        spec.height = 8001.0;
        let err = render_chart_to_webp(&spec, 1.0, DEFAULT_FONT);
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("exceeds"));
    }

    #[test]
    fn infinite_scale_is_err() {
        // +Inf scale → w/h saturate to u32::MAX → area guard triggers RenderError.
        // Bindings do not validate scale; +Inf must not silently succeed.
        let err = render_chart_to_png(&bar_spec(), f32::INFINITY, DEFAULT_FONT);
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("exceeds"));
    }

    #[test]
    fn webp_infinite_scale_is_err() {
        let err = render_chart_to_webp(&bar_spec(), f32::INFINITY, DEFAULT_FONT);
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("exceeds"));
    }

    #[test]
    fn webp_axis_limit_is_err() {
        let mut spec = bar_spec();
        // 20000×100 = 2M px (area 上限以下) だが WebP 軸制限 16384 を超える
        spec.width = 20_000.0;
        spec.height = 100.0;
        let err = render_chart_to_webp(&spec, 1.0, DEFAULT_FONT);
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("per-axis limit"));
    }

    #[test]
    fn webp_rejects_area_over_webp_budget_within_png_limit() {
        // 軸上限(16384)も PNG 面積上限(64M)も満たすが、WebP 専用の面積上限
        // (PNG の 1/3 ≈ 21.3M)で pixmap 確保前に拒否しなければならない
        // (根拠は MAX_WEBP_AREA_PIXELS を参照)。
        let mut spec = bar_spec();
        spec.width = 16_001.0; // 軸 ≤ 16384
        spec.height = 2_049.0; // 16001×2049 = 32,786,049 > 21.3M かつ ≤ 64M
        let err = render_chart_to_webp(&spec, 1.0, DEFAULT_FONT);
        assert!(err.is_err(), "WebP 面積予算超過は Err でなければならない");
        let msg = err.unwrap_err();
        assert!(msg.contains("WebP output"), "msg: {msg}");
        assert!(msg.contains("area limit"), "msg: {msg}");
    }

    #[test]
    fn arc_to_bezier_produces_closed_circle() {
        // 360° の円を 4 弧で近似する。誤差が 1px 未満のことを間接的に確認。
        let mut b = PathBuilder::new();
        b.move_to(150.0, 100.0);
        // 上半円 (sweep=true)
        arc_to_bezier(
            &mut b, 50.0, 50.0, 0.0, false, true, 50.0, 100.0, 150.0, 100.0,
        );
        // 下半円 (sweep=true)
        arc_to_bezier(
            &mut b, 50.0, 50.0, 0.0, false, true, 150.0, 100.0, 50.0, 100.0,
        );
        b.close();
        assert!(b.finish().is_some(), "360° 円は有効パス");
    }

    fn circle(cx: f64, cy: f64, r: f64, fill: Color) -> Prim {
        Prim::Circle {
            cx,
            cy,
            r,
            fill,
            stroke: Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            },
            stroke_width: 1.0,
        }
    }

    const RED: Color = Color {
        r: 255,
        g: 0,
        b: 0,
        a: 1.0,
    };
    const BLUE: Color = Color {
        r: 0,
        g: 0,
        b: 255,
        a: 1.0,
    };

    #[test]
    fn uniform_circle_run_len_counts_consecutive_same_appearance() {
        // 同一 appearance(r=3.0/fill=RED)の円が 3 個続き、4 個目は r が異なる。
        // cx/cy が違っても appearance が同じなら 1 つの run に数える。
        let items = [
            circle(0.0, 0.0, 3.0, RED),
            circle(10.0, 0.0, 3.0, RED),
            circle(20.0, 0.0, 3.0, RED),
            circle(30.0, 0.0, 5.0, RED), // r が異なる → run を切る
        ];
        assert_eq!(uniform_circle_run_len(&items, 0), 3);
    }

    #[test]
    fn uniform_circle_run_len_from_break_point_returns_one() {
        // run を切る 4 個目から開始すると、その円 1 個だけが数えられる。
        let items = [
            circle(0.0, 0.0, 3.0, RED),
            circle(10.0, 0.0, 3.0, RED),
            circle(20.0, 0.0, 3.0, RED),
            circle(30.0, 0.0, 5.0, RED),
        ];
        assert_eq!(uniform_circle_run_len(&items, 3), 1);
    }

    #[test]
    fn uniform_circle_run_len_breaks_on_differing_fill() {
        // fill が違えば appearance が異なるため run が切れる。
        let items = [
            circle(0.0, 0.0, 3.0, RED),
            circle(10.0, 0.0, 3.0, RED),
            circle(20.0, 0.0, 3.0, BLUE), // fill が異なる → run を切る
        ];
        assert_eq!(uniform_circle_run_len(&items, 0), 2);
    }

    #[test]
    fn uniform_circle_run_len_breaks_on_differing_stroke() {
        // r/fill/stroke_width が同一でも stroke 色が違えば appearance が異なり run が切れる。
        let red_stroke = Prim::Circle {
            cx: 0.0,
            cy: 0.0,
            r: 3.0,
            fill: RED,
            stroke: RED,
            stroke_width: 1.0,
        };
        let blue_stroke = Prim::Circle {
            cx: 20.0,
            cy: 0.0,
            r: 3.0,
            fill: RED,
            stroke: BLUE, // stroke 色のみ異なる → run を切る
            stroke_width: 1.0,
        };
        let items = [red_stroke.clone(), red_stroke, blue_stroke];
        assert_eq!(uniform_circle_run_len(&items, 0), 2);
    }

    #[test]
    fn uniform_circle_run_len_breaks_on_differing_stroke_width() {
        // r/fill/stroke が同一でも stroke_width が違えば appearance が異なり run が切れる。
        let stroke = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let thin = Prim::Circle {
            cx: 0.0,
            cy: 0.0,
            r: 3.0,
            fill: RED,
            stroke,
            stroke_width: 1.0,
        };
        let thick = Prim::Circle {
            cx: 10.0,
            cy: 0.0,
            r: 3.0,
            fill: RED,
            stroke,
            stroke_width: 2.0, // stroke_width のみ異なる → run を切る
        };
        let items = [thin.clone(), thin, thick];
        assert_eq!(uniform_circle_run_len(&items, 0), 2);
    }

    #[test]
    fn uniform_circle_run_len_zero_for_non_circle_start() {
        // 開始要素が Circle でなければ 0。
        let items = [
            Prim::Rect {
                x: 0.0,
                y: 0.0,
                w: 5.0,
                h: 5.0,
                fill: RED,
            },
            circle(10.0, 0.0, 3.0, RED),
        ];
        assert_eq!(uniform_circle_run_len(&items, 0), 0);
    }

    // --- build_stamp_set (B=8 サブピクセル stamp ビルダ) -----------------------

    /// 非透明(alpha>0)画素数を数える。RGBA8 の 4 バイト目が alpha。
    fn nonzero_alpha_count(pm: &Pixmap) -> usize {
        pm.data()
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count()
    }

    fn stamp_key(r: f64, stroke_width: f64) -> MarkerKey {
        MarkerKey {
            r,
            fill: RED,
            stroke: BLUE,
            stroke_width,
        }
    }

    #[test]
    fn build_stamp_set_count_and_size() {
        let key = stamp_key(3.0, 1.0);
        let scale = 1.0_f32;
        let set = build_stamp_set(&key, scale);

        // B×B = 64 stamps。
        assert_eq!(set.b, STAMP_B);
        assert_eq!(set.stamps.len(), (STAMP_B * STAMP_B) as usize);

        // pad / size の期待値を仕様どおり再計算。
        let r_dev = key.r as f32 * scale;
        let stroke_dev = key.stroke_width as f32 * scale;
        let expected_pad = (r_dev + stroke_dev / 2.0).ceil() as i32 + 2;
        let expected_size = (2 * expected_pad + 2) as u32;
        assert_eq!(set.pad, expected_pad);

        for pm in &set.stamps {
            assert_eq!(pm.width(), expected_size);
            assert_eq!(pm.height(), expected_size);
        }
    }

    /// (sx=0,sy=0) stamp は、同一エンジンで pad 位置に手で焼いた Pixmap と
    /// バイト一致する。pad/center/順序(fill→stroke)が正しいことを保証する。
    fn assert_zero_offset_byte_identity(key: &MarkerKey, scale: f32) {
        let set = build_stamp_set(key, scale);
        let zero = &set.stamps[0]; // sy*B + sx = 0

        let r_dev = key.r as f32 * scale;
        let stroke_dev = key.stroke_width as f32 * scale;
        let pad = (r_dev + stroke_dev / 2.0).ceil() as i32 + 2;
        let size = (2 * pad + 2) as u32;
        let anchor = pad as f32;

        let mut expected = Pixmap::new(size, size).unwrap();
        let path = PathBuilder::from_circle(anchor, anchor, r_dev).unwrap();
        expected.fill_path(
            &path,
            &solid_paint(key.fill),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        if key.stroke_width > 0.0 {
            expected.stroke_path(
                &path,
                &solid_paint(key.stroke),
                &make_stroke(key.stroke_width * scale as f64),
                Transform::identity(),
                None,
            );
        }

        assert_eq!(zero.data(), expected.data());
    }

    #[test]
    fn build_stamp_set_zero_offset_byte_identical_with_stroke() {
        assert_zero_offset_byte_identity(&stamp_key(3.0, 1.0), 1.0);
    }

    #[test]
    fn build_stamp_set_zero_offset_byte_identical_no_stroke() {
        assert_zero_offset_byte_identity(&stamp_key(3.0, 0.0), 1.0);
    }

    #[test]
    fn build_stamp_set_bakes_stroke() {
        // stroke 色(BLUE, 不透明) != fill。stroke 有りは無しより非透明画素が多い。
        let with_stroke = build_stamp_set(&stamp_key(3.0, 1.0), 1.0);
        let without_stroke = build_stamp_set(&stamp_key(3.0, 0.0), 1.0);

        let with_count: usize = nonzero_alpha_count(&with_stroke.stamps[0]);
        let without_count: usize = nonzero_alpha_count(&without_stroke.stamps[0]);

        assert!(
            with_count > without_count,
            "stroke 有り({with_count}) は無し({without_count}) より非透明画素が多いはず"
        );
    }

    #[test]
    fn build_stamp_set_subpixel_stamps_differ() {
        // (sx=0,sy=0)=index 0 と (sx=7,sy=0)=index 7 はサブピクセル位置が違うため
        // AA 結果(.data())が異なる。
        let set = build_stamp_set(&stamp_key(3.0, 1.0), 1.0);
        let idx_00 = 0; // sy*B + sx = 0
        let idx_70 = 7; // sy=0, sx=7 → 0*B + 7
        assert_ne!(set.stamps[idx_00].data(), set.stamps[idx_70].data());
    }

    #[test]
    fn build_stamp_set_zero_radius_no_panic() {
        // .expect() を置き換えた fix の確認。tiny-skia の from_circle は
        // r<0 で None(描画なし)、r==0 では Some(退化パス) を返すため、
        // r=0 では fill は面積0で何も描かないが stroke は微小な点を焼く
        // (per-point Circle arm と同一挙動)。よって「panic しない」ことと
        // 「stamp が per-point 描画とバイト一致する」ことを確認する。
        let key = stamp_key(0.0, 1.0); // r=0, stroke_width=1.0
        let set = build_stamp_set(&key, 1.0);
        assert_eq!(set.stamps.len(), (STAMP_B * STAMP_B) as usize);

        // sx=sy=0 stamp は per-point の Prim::Circle arm 出力とバイト一致。
        // r=0 でも from_circle=Some なので退化円が焼かれる(stroke の微小点)。
        let pad = set.pad;
        let size = set.stamps[0].width();
        let anchor = pad as f32;
        let mut expected = Pixmap::new(size, size).unwrap();
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let mut cache = GlyphCache::default();
        render_prim(
            &mut expected,
            &Prim::Circle {
                cx: anchor as f64,
                cy: anchor as f64,
                r: 0.0,
                fill: key.fill,
                stroke: key.stroke,
                stroke_width: key.stroke_width,
            },
            Transform::identity(),
            None,
            None,
            &face,
            &mut cache,
            &mut HashMap::new(),
            StrokeCapJoin::default(),
        );
        assert_eq!(set.stamps[0].data(), expected.data());

        // r<0 は from_circle=None → 完全透明(描画なし)。
        let neg = build_stamp_set(&stamp_key(-1.0, 1.0), 1.0);
        assert_eq!(neg.stamps.len(), (STAMP_B * STAMP_B) as usize);
        for pm in &neg.stamps {
            assert_eq!(nonzero_alpha_count(pm), 0, "r<0 stamp は完全透明のはず");
        }
    }

    #[test]
    fn build_stamp_set_scale_two() {
        // scale=2 で半径・線幅が device 空間で 2 倍になり pad/size に反映される。
        // r_dev=6, stroke_dev=2 → pad = ceil(6 + 2/2) + 2 = ceil(7) + 2 = 9,
        // size = 2*9 + 2 = 20。radius/stroke への * scale 取りこぼしを検出する。
        let set = build_stamp_set(&stamp_key(3.0, 1.0), 2.0);
        assert_eq!(set.stamps.len(), (STAMP_B * STAMP_B) as usize);
        assert_eq!(set.pad, 9);
        assert_eq!(set.stamps[0].width(), 20);
        assert_eq!(set.stamps[0].height(), 20);
        // サブピクセル stamp は scale 適用後も互いに異なる。
        assert_ne!(set.stamps[0].data(), set.stamps[7].data());
    }

    #[test]
    fn build_stamp_set_pad_size_literal() {
        // pad/size の式をリテラルでピン留めする(既存テストは式を再計算するため
        // 式変更に追従してしまう)。r=3, stroke=1, scale=1 →
        // pad = ceil(3 + 1/2) + 2 = ceil(3.5) + 2 = 4 + 2 = 6, size = 2*6 + 2 = 14。
        let set = build_stamp_set(&stamp_key(3.0, 1.0), 1.0);
        assert_eq!(set.pad, 6);
        assert_eq!(set.stamps[0].width(), 14);
    }

    // --- blit_stamp (手書き premultiplied source-over blit) --------------------

    /// 半透明 fill のマーカーキー（stroke なし）。
    fn stamp_key_semi(stroke_width: f64) -> MarkerKey {
        MarkerKey {
            r: 3.0,
            fill: Color {
                r: 255,
                g: 0,
                b: 0,
                a: 0.5,
            },
            stroke: BLUE,
            stroke_width,
        }
    }

    /// `blit_stamp` と、その pick を再現した `draw_pixmap` が
    /// 非空（半透明背景）の dest 上でバイト一致することを検証する。
    /// これが本機能の correctness lock。
    fn assert_blit_matches_draw_pixmap(key: &MarkerKey, cx: f32, cy: f32) {
        let set = build_stamp_set(key, 1.0);
        let (w, h) = (40u32, 40u32);
        // 半透明背景（premultiplied で格納）→ source-over を非空 dest 上で行使する。
        let bg = tiny_skia::Color::from_rgba8(0, 128, 0, 128);

        let mut pm_a = Pixmap::new(w, h).unwrap();
        pm_a.fill(bg);
        blit_stamp(&mut pm_a, &set, cx, cy);

        let mut pm_b = Pixmap::new(w, h).unwrap();
        pm_b.fill(bg);
        // blit_stamp 自身の pick を再現して draw_pixmap に与える。
        let (ix, iy, idx) = pick_stamp(&set, cx, cy);
        pm_b.draw_pixmap(
            ix - set.pad,
            iy - set.pad,
            set.stamps[idx].as_ref(),
            &tiny_skia::PixmapPaint::default(),
            Transform::identity(),
            None,
        );

        assert_eq!(
            pm_a.data(),
            pm_b.data(),
            "blit_stamp は draw_pixmap とバイト一致でなければならない (key.r={}, cx={cx}, cy={cy})",
            key.r
        );
    }

    #[test]
    fn blit_stamp_byte_identical_to_draw_pixmap_opaque_integer() {
        // 不透明 fill・整数位置。
        assert_blit_matches_draw_pixmap(&stamp_key(3.0, 1.0), 20.0, 20.0);
    }

    #[test]
    fn blit_stamp_byte_identical_to_draw_pixmap_semi_fractional() {
        // 半透明 fill・小数位置（サブピクセル stamp が選ばれる）。
        assert_blit_matches_draw_pixmap(&stamp_key_semi(1.0), 20.3, 20.7);
    }

    #[test]
    fn blit_stamp_byte_identical_to_draw_pixmap_opaque_fractional() {
        // 不透明 fill・小数位置でも一致する。
        assert_blit_matches_draw_pixmap(&stamp_key(3.0, 1.0), 18.6, 21.4);
    }

    #[test]
    fn blit_stamp_byte_identical_to_draw_pixmap_carry_to_next_pixel() {
        // 小数部が B に丸まる位置（round(0.95*8)=8）。pick_stamp の繰り上げ
        // 分岐(k==b → k=0, i+=1)を通っても draw_pixmap と一致する。
        assert_blit_matches_draw_pixmap(&stamp_key(3.0, 1.0), 20.95, 20.95);
    }

    #[test]
    fn blit_stamp_overlap_composites_not_overwrites() {
        // 半透明 stamp を重ねて blit すると、重なり画素は単独より不透明になる
        // (source-over の累積であって上書きコピーではない)。
        let key = stamp_key_semi(0.0); // stroke なし → 中心は純 fill
        let set = build_stamp_set(&key, 1.0);
        let (w, h) = (40u32, 40u32);

        // 単独 blit。
        let mut single = Pixmap::new(w, h).unwrap();
        blit_stamp(&mut single, &set, 20.0, 20.0);

        // 2 つを重ねて blit（x を 2px ずらす → 中心付近で重なる）。
        let mut overlap = Pixmap::new(w, h).unwrap();
        blit_stamp(&mut overlap, &set, 20.0, 20.0);
        blit_stamp(&mut overlap, &set, 22.0, 20.0);

        // 両 stamp が覆う内部画素 (20,20) の alpha を比較する。
        let alpha_at =
            |pm: &Pixmap, x: u32, y: u32| -> u8 { pm.data()[((y * w + x) * 4 + 3) as usize] };
        let single_a = alpha_at(&single, 20, 20);
        let overlap_a = alpha_at(&overlap, 20, 20);

        assert!(single_a > 0, "単独 blit で (20,20) は描画されているはず");
        assert!(
            overlap_a > single_a,
            "重なり画素 alpha({overlap_a}) は単独 alpha({single_a}) より大きい(累積)はず"
        );
    }

    #[test]
    fn blit_stamp_off_canvas_clips_without_panic() {
        let set = build_stamp_set(&stamp_key(3.0, 1.0), 1.0);

        // 左上にはみ出す（ox/oy が負）→ panic せず、内側の画素は描かれる。
        let mut pm_tl = Pixmap::new(10, 10).unwrap();
        blit_stamp(&mut pm_tl, &set, 0.0, 0.0);
        assert!(
            nonzero_alpha_count(&pm_tl) > 0,
            "一部内側のはみ出しでも in-bounds 画素は描かれるはず"
        );

        // 右下に w/h を超えてはみ出す → panic せず、内側の画素は描かれる。
        let mut pm_br = Pixmap::new(10, 10).unwrap();
        blit_stamp(&mut pm_br, &set, 10.0, 10.0);
        assert!(
            nonzero_alpha_count(&pm_br) > 0,
            "右下はみ出しでも in-bounds 画素は描かれるはず"
        );

        // 完全に外側 → dest は不変（全透明のまま）。
        let mut pm_out = Pixmap::new(10, 10).unwrap();
        blit_stamp(&mut pm_out, &set, -100.0, -100.0);
        let untouched = Pixmap::new(10, 10).unwrap();
        assert_eq!(
            pm_out.data(),
            untouched.data(),
            "完全に外側なら dest は不変のはず"
        );
    }

    // --- scene_to_pixmap_with: stamp cache 配線 + フォールバック ----------------

    /// JSON spec を build_scene パイプライン(parse → measurer → scene)に通す。
    fn scene_for(json: &str) -> Scene {
        let spec = crate::frontend::chartjs::parse(json, false).unwrap();
        let m = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        crate::layout::build_scene(&spec, &m)
    }

    fn face() -> crate::text::TextMeasurer<'static> {
        crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap()
    }

    /// いずれかのチャンネル絶対差が 4 を超えるピクセルの割合
    /// (`tests/golden_png.rs` と同一指標)。u8 同士の減算は debug で
    /// アンダーフロー panic するため i16 にキャストする。
    fn diff_fraction(a: &Pixmap, b: &Pixmap) -> f64 {
        let diff = a
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.data().as_chunks::<4>().0)
            .filter(|(x, y)| {
                x.iter()
                    .zip(y.iter())
                    .any(|(xc, yc)| (*xc as i16 - *yc as i16).abs() > 4)
            })
            .count();
        let total = (a.width() as u64 * a.height() as u64) as f64;
        diff as f64 / total
    }

    /// n 点の uniform scatter(単色・既定 pointRadius)。stamp path を踏む形。
    fn uniform_scatter_json(n: usize) -> String {
        let pts = (0..n)
            .map(|i| format!(r#"{{"x":{i},"y":{}}}"#, (i * 37 + 13) % 100))
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"{{"type":"scatter","data":{{"datasets":[{{"label":"d","data":[{pts}]}}]}}}}"#)
    }

    /// per-point カラー(backgroundColor 配列)で塗りが点ごとに変わる scatter。
    /// `fill_at` が cyclic に色を引くため隣接点で fill が異なり run が切れる。
    fn percolor_scatter_json(n: usize) -> String {
        let pts = (0..n)
            .map(|i| format!(r#"{{"x":{i},"y":{}}}"#, (i * 37 + 13) % 100))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r##"{{"type":"scatter","data":{{"datasets":[{{"label":"d","backgroundColor":["#ff0000","#0000ff"],"data":[{pts}]}}]}}}}"##
        )
    }

    /// per-point 半径(point.r)で半径が点ごとに変わる bubble。隣接点で r が異なり
    /// run が切れる。r は常に正(2..=10)。
    fn bubble_json(n: usize) -> String {
        let pts = (0..n)
            .map(|i| {
                format!(
                    r#"{{"x":{i},"y":{},"r":{}}}"#,
                    (i * 37 + 13) % 100,
                    2 + i % 9
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"{{"type":"bubble","data":{{"datasets":[{{"label":"d","data":[{pts}]}}]}}}}"#)
    }

    /// per-point カラー scatter(>=128 点)は stamp path を踏まずフォールバックする。
    /// `min_run=STAMP_MIN_RUN` と `min_run=usize::MAX`(stamping 無効=純 fill_path)が
    /// バイト一致することで、色の変化が run を 128 未満に切ったことを自己検証する。
    #[test]
    fn fallback_per_point_color_is_byte_identical() {
        let scene = scene_for(&percolor_scatter_json(200));
        let f = face();
        let stamp =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, STAMP_MIN_RUN, SVG_MITER_LIMIT)
                .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();
        assert_eq!(
            stamp.data(),
            reference.data(),
            "per-point カラーは stamp path を踏まずバイト一致のはず"
        );
    }

    /// per-point 半径 bubble(>=128 点)は stamp path を踏まずフォールバックする。
    /// 半径の変化が run を切ることをバイト一致で自己検証する(定数 r なら run が
    /// 128 以上のまま stamp され、ここが失敗する)。
    #[test]
    fn fallback_bubble_per_point_radius_is_byte_identical() {
        let scene = scene_for(&bubble_json(200));
        let f = face();
        let stamp =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, STAMP_MIN_RUN, SVG_MITER_LIMIT)
                .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();
        assert_eq!(
            stamp.data(),
            reference.data(),
            "per-point 半径は stamp path を踏まずバイト一致のはず"
        );
    }

    /// 128 点未満の uniform scatter は run < min_run でフォールバックする。
    #[test]
    fn fallback_short_uniform_run_is_byte_identical() {
        let scene = scene_for(&uniform_scatter_json(100));
        let f = face();
        let stamp =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, STAMP_MIN_RUN, SVG_MITER_LIMIT)
                .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();
        assert_eq!(
            stamp.data(),
            reference.data(),
            "短い run(100 < 128)は stamp path を踏まずバイト一致のはず"
        );
    }

    /// 128 点以上の uniform scatter は stamp path を踏む。stamp 出力(fill+stroke)は
    /// 参照(per-prim fill_path)と視覚的に同等(差分画素 2% 未満)で、かつバイト一致
    /// ではない(stamp path が実際に走ったことの証明)。差分が 2% を大きく超えるなら
    /// 位置/座標バグ。
    #[test]
    fn stamp_uniform_scatter_within_tolerance() {
        let scene = scene_for(&uniform_scatter_json(200));
        let f = face();
        let stamp =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, STAMP_MIN_RUN, SVG_MITER_LIMIT)
                .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();

        assert_ne!(
            stamp.data(),
            reference.data(),
            "uniform scatter(200 点)は stamp path を踏むはず(バイト一致ではない)"
        );

        let frac = diff_fraction(&stamp, &reference);
        assert!(
            frac < 0.02,
            "stamp 出力は参照と視覚的に同等(差分 {frac:.6} < 0.02)のはず"
        );
    }

    /// scale != 1 (retina) でも stamp 出力が fill_path 参照の許容内であること。
    /// stamp は `from_circle(r*scale)` を identity で焼く一方、参照は `from_circle(r)` を
    /// `transform=scale` で変換するため、ベジェ近似の差で scale=1 より乖離し得る。device
    /// 幾何は一致するので差は小さいはずだが、retina PNG/WebP の視覚回帰をガードする。
    #[test]
    fn stamp_uniform_scatter_within_tolerance_at_scale_2() {
        let scene = scene_for(&uniform_scatter_json(200));
        let f = face();
        let stamp =
            scene_to_pixmap_with(&scene, 2.0, &f, &PNG_LIMITS, STAMP_MIN_RUN, SVG_MITER_LIMIT)
                .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 2.0, &f, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();

        assert_ne!(
            stamp.data(),
            reference.data(),
            "scale=2 でも uniform scatter(200 点)は stamp path を踏むはず"
        );

        let frac = diff_fraction(&stamp, &reference);
        assert!(
            frac < 0.02,
            "scale=2 の stamp 出力は参照と視覚的に同等(差分 {frac:.6} < 0.02)のはず"
        );
    }

    /// device 半径が STAMP_MAX_DEVICE_R を超える巨大マーカーは stamp せず per-prim に
    /// フォールバックする(stamp 1 枚巨大化による OOM/panic 回避)。出力は fill_path 参照と
    /// バイト一致する(= 確かにフォールバックしている)。
    #[test]
    fn huge_radius_markers_fall_back_to_fillpath() {
        // pointRadius=70 → device 半径 70 > 64(上限)。130 点で run>=128 だが stamp しない。
        let pts = (0..130)
            .map(|i| format!(r#"{{"x":{},"y":{}}}"#, i, (i * 37 + 13) % 100))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(
            r#"{{"type":"scatter","data":{{"datasets":[{{"label":"d","pointRadius":70,"data":[{pts}]}}]}}}}"#
        );
        let scene = scene_for(&json);
        let f = face();
        let stamp =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, STAMP_MIN_RUN, SVG_MITER_LIMIT)
                .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();
        assert_eq!(
            stamp.data(),
            reference.data(),
            "巨大半径マーカーは per-prim フォールバックで出力不変のはず"
        );
    }

    /// 負の stroke_width でも build_stamp_set は panic しない(pad を max(0) でクランプ)。
    #[test]
    fn build_stamp_set_negative_stroke_no_panic() {
        let set = build_stamp_set(&stamp_key(3.0, -1000.0), 1.0);
        assert_eq!(set.stamps.len(), (STAMP_B * STAMP_B) as usize);
        assert!(set.pad >= 2, "pad は 2 以上にクランプされるはず");
    }

    /// 非有限座標(NaN/±Inf)の blit は何も描画せず panic しない
    /// (per-point の from_circle が非有限円を弾くのと同じ挙動)。
    #[test]
    fn blit_stamp_non_finite_coords_no_panic() {
        let set = build_stamp_set(&stamp_key(3.0, 1.0), 1.0);
        let mut pm = Pixmap::new(40, 40).unwrap();
        let before = pm.data().to_vec();
        blit_stamp(&mut pm, &set, f32::NAN, 20.0);
        blit_stamp(&mut pm, &set, 20.0, f32::INFINITY);
        blit_stamp(&mut pm, &set, f32::NEG_INFINITY, f32::NAN);
        // 巨大な有限座標(ix/iy が i32 飽和)でも桁あふれ panic しない(完全に画面外)。
        blit_stamp(&mut pm, &set, 1.0e38, 1.0e38);
        blit_stamp(&mut pm, &set, -1.0e38, 5.0);
        assert_eq!(
            pm.data(),
            &before[..],
            "非有限/巨大座標は何も描画しないはず"
        );
    }

    /// 巨大な有限座標でも pick_stamp の idx は stamps の範囲内(クランプで OOB 回避)。
    #[test]
    fn pick_stamp_huge_coords_index_in_range() {
        let set = build_stamp_set(&stamp_key(3.0, 1.0), 1.0);
        let (_, _, idx) = pick_stamp(&set, 1.0e9, 1.0e9);
        assert!(
            idx < (STAMP_B * STAMP_B) as usize,
            "idx は stamps(長さ b*b) の範囲内のはず"
        );
    }

    /// dash 指定のある `Prim::Line` は実線とは異なるピクセルを出力すること。
    /// `tiny_skia::StrokeDash::new` は不正入力で `None` を返して静かに実線へ
    /// フォールバックするため、raster 側の dash 適用が誤って落ちても snapshot 系
    /// テストでは検知できない可能性がある。ここで silent regression を防ぐ最小
    /// 回帰(pixmap 差分)を張る。ハッシュには依存せず「解が違う」ことだけを主張する。
    #[test]
    fn line_dash_produces_different_pixmap_than_solid() {
        let black = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let make_scene = |dash: Vec<f64>| Scene {
            width: 250.0,
            height: 100.0,
            items: vec![Prim::Line {
                x1: 10.0,
                y1: 50.0,
                x2: 200.0,
                y2: 50.0,
                stroke: black,
                stroke_width: 2.0,
                dash,
            }],
        };
        let solid = make_scene(Vec::new());
        let dashed = make_scene(vec![8.0, 8.0]);

        let f = face();
        let pm_solid = scene_to_pixmap(&solid, 1.0, &f, &PNG_LIMITS).unwrap();
        let pm_dashed = scene_to_pixmap(&dashed, 1.0, &f, &PNG_LIMITS).unwrap();

        assert_ne!(
            pm_solid.data(),
            pm_dashed.data(),
            "dashed line は solid line と異なるピクセルを出力すべき (raster 側 dash の silent regression 防止)"
        );
    }

    #[test]
    fn styled_polyline_and_path_apply_dash_patterns_and_offsets() {
        let black = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let polyline_scene = |dash: Vec<f64>, dash_offset: f64| Scene {
            width: 250.0,
            height: 100.0,
            items: vec![Prim::StyledPolyline {
                points: vec![(10.0, 50.0), (200.0, 50.0)],
                stroke: black,
                stroke_width: 2.0,
                dash,
                dash_offset,
            }],
        };
        let path_scene = |dash: Vec<f64>, dash_offset: f64| Scene {
            width: 250.0,
            height: 100.0,
            items: vec![Prim::StyledPath {
                d: "M 10 50 C 60 50 140 50 200 50".into(),
                stroke: black,
                stroke_width: 2.0,
                dash,
                dash_offset,
            }],
        };
        let f = face();

        let polyline_solid =
            scene_to_pixmap(&polyline_scene(vec![], 0.0), 1.0, &f, &PNG_LIMITS).unwrap();
        let polyline_dash =
            scene_to_pixmap(&polyline_scene(vec![8.0, 8.0], 0.0), 1.0, &f, &PNG_LIMITS).unwrap();
        let polyline_offset =
            scene_to_pixmap(&polyline_scene(vec![8.0, 8.0], 4.0), 1.0, &f, &PNG_LIMITS).unwrap();
        assert_ne!(polyline_solid.data(), polyline_dash.data());
        assert_ne!(polyline_dash.data(), polyline_offset.data());

        let path_solid = scene_to_pixmap(&path_scene(vec![], 0.0), 1.0, &f, &PNG_LIMITS).unwrap();
        let path_dash =
            scene_to_pixmap(&path_scene(vec![8.0, 8.0], 0.0), 1.0, &f, &PNG_LIMITS).unwrap();
        let path_offset =
            scene_to_pixmap(&path_scene(vec![8.0, 8.0], 4.0), 1.0, &f, &PNG_LIMITS).unwrap();
        assert_ne!(path_solid.data(), path_dash.data());
        assert_ne!(path_dash.data(), path_offset.data());
    }

    /// SVG 仕様: 奇数長の stroke-dasharray はパターンを 2 回繰り返して偶数長として扱う
    /// (例: [5] は [5, 5] と等価)。raster 側でも同じ挙動になっているかの回帰テスト。
    /// tiny-skia の StrokeDash::new は odd 長で None を返すため、拡張しないと実線にフォールバックし
    /// SVG との出力差が生じる。
    #[test]
    fn line_dash_odd_length_matches_doubled_even() {
        let black = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let make_scene = |dash: Vec<f64>| Scene {
            width: 250.0,
            height: 100.0,
            items: vec![Prim::Line {
                x1: 10.0,
                y1: 50.0,
                x2: 200.0,
                y2: 50.0,
                stroke: black,
                stroke_width: 2.0,
                dash,
            }],
        };
        let odd = make_scene(vec![6.0]);
        let doubled = make_scene(vec![6.0, 6.0]);
        let solid = make_scene(Vec::new());

        let f = face();
        let pm_odd = scene_to_pixmap(&odd, 1.0, &f, &PNG_LIMITS).unwrap();
        let pm_doubled = scene_to_pixmap(&doubled, 1.0, &f, &PNG_LIMITS).unwrap();
        let pm_solid = scene_to_pixmap(&solid, 1.0, &f, &PNG_LIMITS).unwrap();

        assert_eq!(
            pm_odd.data(),
            pm_doubled.data(),
            "odd 長 dash [6] は even 長 [6,6] と同じ pixmap を出力すべき (SVG 仕様準拠)"
        );
        assert_ne!(
            pm_odd.data(),
            pm_solid.data(),
            "odd 長 dash は実線ではなく破線として描画されるべき"
        );
    }

    /// tiny-skia の内部 dashing は 1_000_000 セグメント超で silent abort し線が消える。
    /// 極端に短い dash 値(例: [0.0001] on 190px の線 → 950_000 セグメント)は事前に
    /// 実線へフォールバックさせて「破線指定した瞬間に線が消える」silent regression を防ぐ。
    #[test]
    fn line_dash_too_short_falls_back_to_solid_not_blank() {
        let black = Color {
            r: 0,
            g: 0,
            b: 0,
            a: 1.0,
        };
        let make_scene = |dash: Vec<f64>| Scene {
            width: 250.0,
            height: 100.0,
            items: vec![Prim::Line {
                x1: 10.0,
                y1: 50.0,
                x2: 200.0,
                y2: 50.0,
                stroke: black,
                stroke_width: 2.0,
                dash,
            }],
        };
        // period=0.0002 → 190/0.0002=950k セグメント。tiny-skia の 1M 上限直下、
        // 見積もり threshold(500k)は超えているので実線経路に落ちる想定。
        let pathological = make_scene(vec![0.0001, 0.0001]);
        let solid = make_scene(Vec::new());
        let normal_dash = make_scene(vec![8.0, 8.0]);

        let f = face();
        let pm_pathological = scene_to_pixmap(&pathological, 1.0, &f, &PNG_LIMITS).unwrap();
        let pm_solid = scene_to_pixmap(&solid, 1.0, &f, &PNG_LIMITS).unwrap();
        let pm_normal = scene_to_pixmap(&normal_dash, 1.0, &f, &PNG_LIMITS).unwrap();

        // 極短 dash は実線にフォールバックし、blank ではなく solid と同じ pixmap を出す。
        assert_eq!(
            pm_pathological.data(),
            pm_solid.data(),
            "極短 dash は tiny-skia の segment 上限を超えるため実線へフォールバックし、blank にならないべき"
        );
        // 通常の dash は今まで通り破線として描かれる (回帰していないことの確認)。
        assert_ne!(
            pm_normal.data(),
            pm_solid.data(),
            "通常長さの dash は破線として描画されるべき (fallback 判定が過剰に発動していないことの確認)"
        );
    }

    /// 128 点以上の line チャート(マーカー = 一様な fill-only circle)も stamp path を
    /// 踏み、参照と視覚的に同等(差分 2% 未満)。
    #[test]
    fn stamp_line_markers_within_tolerance() {
        let pts = (0..200)
            .map(|i| ((i * 37 + 13) % 100).to_string())
            .collect::<Vec<_>>()
            .join(",");
        let labels = (0..200)
            .map(|i| format!("\"L{i}\""))
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(
            r#"{{"type":"line","data":{{"labels":[{labels}],"datasets":[{{"label":"d","data":[{pts}]}}]}}}}"#
        );
        let scene = scene_for(&json);
        let f = face();
        let stamp =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, STAMP_MIN_RUN, SVG_MITER_LIMIT)
                .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 1.0, &f, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();

        assert_ne!(
            stamp.data(),
            reference.data(),
            "line マーカー(200 点)は stamp path を踏むはず"
        );
        let frac = diff_fraction(&stamp, &reference);
        assert!(
            frac < 0.02,
            "line マーカーの stamp 出力は参照と視覚的に同等(差分 {frac:.6} < 0.02)のはず"
        );
    }

    fn translated_sample_scenes() -> (Scene, Scene) {
        let group_children = vec![
            Prim::Rect {
                x: 1.0,
                y: 2.0,
                w: 8.0,
                h: 6.0,
                fill: RED,
            },
            Prim::Line {
                x1: 1.0,
                y1: 12.0,
                x2: 10.0,
                y2: 12.0,
                stroke: BLUE,
                stroke_width: 1.5,
                dash: Vec::new(),
            },
            Prim::Polyline {
                points: vec![(1.0, 15.0), (10.0, 15.0)],
                stroke: RED,
                stroke_width: 1.0,
            },
            Prim::StyledPolyline {
                points: vec![(1.0, 18.0), (10.0, 18.0)],
                stroke: BLUE,
                stroke_width: 1.0,
                dash: vec![2.0, 1.0],
                dash_offset: 0.5,
            },
            Prim::Path {
                d: "M 1 21 L 10 21 L 10 28 L 1 28 Z".into(),
                fill: Some(RED),
                stroke: None,
                stroke_width: 0.0,
            },
            Prim::ClippedPath {
                d: "M 20 1 L 30 1 L 30 11 L 20 11 Z".into(),
                fill: Some(BLUE),
                stroke: None,
                stroke_width: 0.0,
                clip: Box::new(crate::scene::ClipRect {
                    x: 20.0,
                    y: 1.0,
                    w: 10.0,
                    h: 10.0,
                }),
            },
            Prim::StyledPath {
                d: "M 35 1 L 45 10".into(),
                stroke: RED,
                stroke_width: 2.0,
                dash: vec![3.0, 2.0],
                dash_offset: 1.0,
            },
            Prim::GradientPath {
                d: "M 50 1 L 60 1 L 60 11 L 50 11 Z".into(),
                x0: 50.0,
                x1: 60.0,
                stop0: RED,
                stop1: BLUE,
            },
            Prim::Circle {
                cx: 40.0,
                cy: 20.0,
                r: 3.0,
                fill: BLUE,
                stroke: RED,
                stroke_width: 1.0,
            },
            Prim::Text {
                x: 1.0,
                y: 48.0,
                size: 11.0,
                anchor: Anchor::Start,
                fill: RED,
                content: "text".into(),
                rotate_deg: None,
            },
            Prim::StyledText(Box::new(crate::scene::StyledText {
                x: 25.0,
                y: 48.0,
                size: 11.0,
                anchor: Anchor::Start,
                fill: BLUE,
                content: "styled".into(),
                rotate_deg: None,
                baseline: crate::ir::TextBaseline::Alphabetic,
                font_family: Some("Test Sans".into()),
                font_weight: Some("bold".into()),
                font_style: Some("italic".into()),
                stroke: None,
                shadow: None,
            })),
        ];
        let flat_children = vec![
            Prim::Rect {
                x: 14.0,
                y: 9.0,
                w: 8.0,
                h: 6.0,
                fill: RED,
            },
            Prim::Line {
                x1: 14.0,
                y1: 19.0,
                x2: 23.0,
                y2: 19.0,
                stroke: BLUE,
                stroke_width: 1.5,
                dash: Vec::new(),
            },
            Prim::Polyline {
                points: vec![(14.0, 22.0), (23.0, 22.0)],
                stroke: RED,
                stroke_width: 1.0,
            },
            Prim::StyledPolyline {
                points: vec![(14.0, 25.0), (23.0, 25.0)],
                stroke: BLUE,
                stroke_width: 1.0,
                dash: vec![2.0, 1.0],
                dash_offset: 0.5,
            },
            Prim::Path {
                d: "M 14 28 L 23 28 L 23 35 L 14 35 Z".into(),
                fill: Some(RED),
                stroke: None,
                stroke_width: 0.0,
            },
            Prim::ClippedPath {
                d: "M 33 8 L 43 8 L 43 18 L 33 18 Z".into(),
                fill: Some(BLUE),
                stroke: None,
                stroke_width: 0.0,
                clip: Box::new(crate::scene::ClipRect {
                    x: 33.0,
                    y: 8.0,
                    w: 10.0,
                    h: 10.0,
                }),
            },
            Prim::StyledPath {
                d: "M 48 8 L 58 17".into(),
                stroke: RED,
                stroke_width: 2.0,
                dash: vec![3.0, 2.0],
                dash_offset: 1.0,
            },
            Prim::GradientPath {
                d: "M 63 8 L 73 8 L 73 18 L 63 18 Z".into(),
                x0: 63.0,
                x1: 73.0,
                stop0: RED,
                stop1: BLUE,
            },
            Prim::Circle {
                cx: 53.0,
                cy: 27.0,
                r: 3.0,
                fill: BLUE,
                stroke: RED,
                stroke_width: 1.0,
            },
            Prim::Text {
                x: 14.0,
                y: 55.0,
                size: 11.0,
                anchor: Anchor::Start,
                fill: RED,
                content: "text".into(),
                rotate_deg: None,
            },
            Prim::StyledText(Box::new(crate::scene::StyledText {
                x: 38.0,
                y: 55.0,
                size: 11.0,
                anchor: Anchor::Start,
                fill: BLUE,
                content: "styled".into(),
                rotate_deg: None,
                baseline: crate::ir::TextBaseline::Alphabetic,
                font_family: Some("Test Sans".into()),
                font_weight: Some("bold".into()),
                font_style: Some("italic".into()),
                stroke: None,
                shadow: None,
            })),
        ];
        (
            Scene {
                width: 100.0,
                height: 80.0,
                items: vec![Prim::Group {
                    translate_x: 13.0,
                    translate_y: 7.0,
                    clip: None,
                    children: group_children,
                }],
            },
            Scene {
                width: 100.0,
                height: 80.0,
                items: flat_children,
            },
        )
    }

    #[test]
    fn translated_group_moves_text_and_shapes_in_png() {
        let (grouped, flat) = translated_sample_scenes();
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let actual = scene_to_pixmap(&grouped, 1.0, &face, &PNG_LIMITS).unwrap();
        let expected = scene_to_pixmap(&flat, 1.0, &face, &PNG_LIMITS).unwrap();
        assert_eq!(actual.data(), expected.data());
    }

    #[test]
    fn translated_group_clips_children_in_svg_and_png() {
        let clip = crate::scene::ClipRect {
            x: 5.0,
            y: 4.0,
            w: 20.0,
            h: 18.0,
        };
        let make_scene = |child| Scene {
            width: 50.0,
            height: 45.0,
            items: vec![Prim::Group {
                translate_x: 13.0,
                translate_y: 7.0,
                clip: Some(Box::new(clip)),
                children: vec![child],
            }],
        };
        let text = Prim::Text {
            x: -10.0,
            y: 20.0,
            size: 14.0,
            anchor: Anchor::Start,
            fill: RED,
            content: "clipped text".into(),
            rotate_deg: None,
        };
        let path = Prim::Path {
            d: "M -10 10 L 50 10 L 50 40 L -10 40 Z".into(),
            fill: Some(BLUE),
            stroke: None,
            stroke_width: 0.0,
        };
        let svg_scene = Scene {
            width: 50.0,
            height: 45.0,
            items: vec![Prim::Group {
                translate_x: 13.0,
                translate_y: 7.0,
                clip: Some(Box::new(clip)),
                children: vec![text.clone(), path.clone()],
            }],
        };
        let svg = crate::svg::render_svg(&svg_scene, "sans-serif");
        assert!(svg.contains(r#"<g transform="translate(13 7)" clip-path="url(#clip0)">"#));
        assert!(svg.contains("<text "));
        assert!(svg.contains("<path d=\"M -10 10 L 50 10 L 50 40 L -10 40 Z\""));

        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        for child in [text, path] {
            let pixmap = scene_to_pixmap(&make_scene(child), 1.0, &face, &PNG_LIMITS).unwrap();
            let mut painted = 0;
            for (index, pixel) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
                if pixel[3] == 0 {
                    continue;
                }
                painted += 1;
                let x = index as u32 % pixmap.width();
                let y = index as u32 / pixmap.width();
                assert!((18..38).contains(&x), "group clip leaked x={x}");
                assert!((11..29).contains(&y), "group clip leaked y={y}");
            }
            assert!(
                painted > 0,
                "the clipped child still paints inside its clip"
            );
        }
    }

    #[test]
    fn translated_group_preserves_circle_stamp_output() {
        let children = (0..256)
            .map(|index| {
                circle(
                    2.0 + f64::from(index % 32) * 6.0,
                    2.0 + f64::from(index / 32) * 6.0,
                    2.0,
                    RED,
                )
            })
            .collect();
        let scene = Scene {
            width: 220.0,
            height: 80.0,
            items: vec![Prim::Group {
                translate_x: 13.0,
                translate_y: 7.0,
                clip: None,
                children,
            }],
        };
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let stamped = scene_to_pixmap_with(
            &scene,
            1.0,
            &face,
            &PNG_LIMITS,
            STAMP_MIN_RUN,
            SVG_MITER_LIMIT,
        )
        .unwrap();
        let reference =
            scene_to_pixmap_with(&scene, 1.0, &face, &PNG_LIMITS, usize::MAX, SVG_MITER_LIMIT)
                .unwrap();
        assert_eq!(stamped.data(), reference.data());
    }

    #[test]
    fn translated_groups_render_clipped_circles_with_local_masks() {
        let clip = crate::scene::ClipRect {
            x: 0.0,
            y: 0.0,
            w: 8.0,
            h: 8.0,
        };
        let make_group = |translate_x| Prim::Group {
            translate_x,
            translate_y: 0.0,
            clip: None,
            children: vec![Prim::ClippedCircle {
                cx: 4.0,
                cy: 4.0,
                r: 2.0,
                fill: RED,
                stroke: RED,
                stroke_width: 0.0,
                clip: Box::new(clip),
            }],
        };
        let scene = Scene {
            width: 32.0,
            height: 12.0,
            items: vec![make_group(2.0), make_group(20.0)],
        };

        let svg = crate::svg::render_svg(&scene, "sans-serif");
        assert!(svg.contains(r#"<clipPath id="clip0" clipPathUnits="userSpaceOnUse">"#));
        assert_eq!(svg.matches(r#"clip-path="url(#clip0)""#).count(), 2);

        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let pixmap = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();
        let alpha_at =
            |x: usize, y: usize| pixmap.data()[(y * pixmap.width() as usize + x) * 4 + 3];
        assert!(alpha_at(6, 4) > 0, "first translated circle should render");
        assert!(
            alpha_at(24, 4) > 0,
            "second translated circle should render"
        );
    }

    fn nested_group_clip_scene(
        width: f64,
        height: f64,
        clip_depth: usize,
        interleave_unclipped_groups: bool,
    ) -> Scene {
        let clip = crate::scene::ClipRect {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        };
        let mut child = circle(width / 2.0, height / 2.0, 3.0, RED);
        for depth in 0..clip_depth {
            child = Prim::Group {
                translate_x: 0.0,
                translate_y: 0.0,
                clip: Some(Box::new(clip)),
                children: vec![child],
            };
            if interleave_unclipped_groups && depth + 1 < clip_depth {
                child = Prim::Group {
                    translate_x: 0.0,
                    translate_y: 0.0,
                    clip: None,
                    children: vec![child],
                };
            }
        }
        Scene {
            width,
            height,
            items: vec![child],
        }
    }

    #[test]
    fn nested_group_clip_masks_reject_excessive_depth_for_png_and_webp() {
        // 1,500² pixels × 32 full-frame masks = 72,000,000 bytes, over the
        // 64,000,000-byte policy while staying far below both output area caps.
        let scene = nested_group_clip_scene(1_500.0, 1_500.0, 32, true);
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();

        for limits in [&PNG_LIMITS, &WEBP_LIMITS] {
            let result = scene_to_pixmap(&scene, 1.0, &face, limits);
            let Err(error) = result else {
                panic!("nested group clip masks should be rejected before raster allocation");
            };
            assert!(error.contains("clip masks"), "error: {error}");
            assert!(error.contains("64000000"), "error: {error}");
        }
    }

    fn clipped_path(clip_w: f64) -> Prim {
        Prim::ClippedPath {
            d: "M 0 0 L 10 0 L 10 10 Z".to_string(),
            fill: Some(RED),
            stroke: None,
            stroke_width: 0.0,
            clip: Box::new(crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: clip_w,
                h: 10.0,
            }),
        }
    }

    #[test]
    fn clipped_primitive_masks_count_toward_clip_mask_budget() {
        // FCHART-19/20: a clipped path inside a clipped group needs a cached local mask and a
        // combined mask in addition to the group mask: 3 × 6,000² = 108 MB > 64 MB.
        let group = Prim::Group {
            translate_x: 0.0,
            translate_y: 0.0,
            clip: Some(Box::new(crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 100.0,
            })),
            children: vec![clipped_path(5.0)],
        };
        let error = check_group_clip_mask_budget(
            std::slice::from_ref(&group),
            6_000,
            6_000,
            36_000_000,
            &PNG_LIMITS,
        )
        .unwrap_err();
        assert!(error.contains("clip masks"), "error: {error}");
        // The same scene at a smaller size stays within budget.
        check_group_clip_mask_budget(&[group], 4_000, 4_000, 16_000_000, &PNG_LIMITS).unwrap();
        // A top-level clipped path needs exactly one mask.
        check_group_clip_mask_budget(&[clipped_path(5.0)], 8_000, 8_000, 64_000_000, &PNG_LIMITS)
            .unwrap();
    }

    #[test]
    fn clip_mask_cache_is_bounded_and_rendering_is_unchanged() {
        let pixmap = Pixmap::new(4_000, 4_000).unwrap();
        let mut cache = HashMap::new();
        for index in 0..10u64 {
            let key = (index, 0, 0, 0, 0, 0);
            evict_clip_masks_for(&mut cache, &key, &pixmap);
            cache.insert(key, Mask::new(1, 1).unwrap());
            // 16 MB extra / 16 MB per mask => at most 2 cached masks.
            assert!(cache.len() <= 2, "cache grew to {}", cache.len());
        }

        // Revisit evicted clip rectangles: masks rebuilt after eviction must render exactly
        // like the cached ones.
        let items: Vec<Prim> = (0..60)
            .map(|index| clipped_path(((index % 6) + 1) as f64 * 1.5))
            .collect();
        let scene = Scene {
            width: 20.0,
            height: 20.0,
            items,
        };
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        CLIP_MASK_EVICTIONS.with(|count| count.set(0));
        let reference = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();
        assert_eq!(CLIP_MASK_EVICTIONS.with(|count| count.get()), 0);

        // With no extra allowance the cache holds one mask and evicts on every new key.
        CLIP_MASK_CACHE_EXTRA_OVERRIDE.with(|value| value.set(Some(0)));
        let evicted = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS);
        CLIP_MASK_CACHE_EXTRA_OVERRIDE.with(|value| value.set(None));
        let evicted = evicted.unwrap();
        assert!(CLIP_MASK_EVICTIONS.with(|count| count.get()) > 0);
        assert_eq!(reference.data(), evicted.data());
    }

    #[test]
    fn nested_group_clip_masks_within_budget_still_render_for_png_and_webp() {
        let scene = nested_group_clip_scene(16.0, 16.0, 32, false);
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let png = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();
        let webp = scene_to_pixmap(&scene, 1.0, &face, &WEBP_LIMITS).unwrap();

        assert_eq!(png.data(), webp.data());
        let center_alpha = png.data()[(8 * png.width() as usize + 8) * 4 + 3];
        assert!(
            center_alpha > 0,
            "nested clips should preserve visible content"
        );
    }

    #[test]
    fn group_clip_intersects_clipped_circle_local_mask() {
        let scene = Scene {
            width: 20.0,
            height: 12.0,
            items: vec![Prim::Group {
                translate_x: 2.0,
                translate_y: 2.0,
                clip: Some(Box::new(crate::scene::ClipRect {
                    x: 0.0,
                    y: 0.0,
                    w: 8.0,
                    h: 8.0,
                })),
                children: vec![Prim::ClippedCircle {
                    cx: 8.0,
                    cy: 4.0,
                    r: 3.0,
                    fill: RED,
                    stroke: RED,
                    stroke_width: 0.0,
                    clip: Box::new(crate::scene::ClipRect {
                        x: 0.0,
                        y: 0.0,
                        w: 12.0,
                        h: 8.0,
                    }),
                }],
            }],
        };
        let face = crate::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
        let pixmap = scene_to_pixmap(&scene, 1.0, &face, &PNG_LIMITS).unwrap();
        let mut painted = 0;
        for (index, pixel) in pixmap.data().as_chunks::<4>().0.iter().enumerate() {
            if pixel[3] == 0 {
                continue;
            }
            painted += 1;
            let x = index as u32 % pixmap.width();
            let y = index as u32 / pixmap.width();
            assert!((2..10).contains(&x), "parent group clip leaked x={x}");
            assert!((2..10).contains(&y), "parent group clip leaked y={y}");
        }
        assert!(painted > 0, "clipped circle should paint inside both clips");
    }

    #[test]
    fn nested_local_clip_inside_parent_with_aa_margin_needs_no_mask_intersection() {
        let parent_clip = crate::scene::ClipRect {
            x: 2.0,
            y: 2.0,
            w: 26.0,
            h: 26.0,
        };
        let local_clip = crate::scene::ClipRect {
            x: 7.0,
            y: 7.0,
            w: 12.0,
            h: 12.0,
        };
        let transform = Transform::from_scale(2.0, 2.0).pre_translate(1.0, 1.0);
        let parent_bounds = device_clip_bounds(&parent_clip, transform).unwrap();
        let local_bounds = device_clip_bounds(&local_clip, transform).unwrap();
        assert!(parent_bounds.safely_contains(local_bounds));

        let mut parent_mask = Mask::new(64, 64).unwrap();
        let parent_path = PathBuilder::from_rect(
            Rect::from_xywh(
                parent_clip.x as f32,
                parent_clip.y as f32,
                parent_clip.w as f32,
                parent_clip.h as f32,
            )
            .unwrap(),
        );
        parent_mask.fill_path(&parent_path, FillRule::Winding, true, transform);

        let mut local_mask = Mask::new(64, 64).unwrap();
        let local_path = PathBuilder::from_rect(
            Rect::from_xywh(
                local_clip.x as f32,
                local_clip.y as f32,
                local_clip.w as f32,
                local_clip.h as f32,
            )
            .unwrap(),
        );
        local_mask.fill_path(&local_path, FillRule::Winding, true, transform);
        assert_eq!(
            local_mask.data(),
            intersect_masks(&local_mask, &parent_mask).data(),
            "strictly contained local clips already carry the complete visible mask"
        );

        let near_edge_clip = crate::scene::ClipRect {
            x: 2.25,
            y: 7.0,
            w: 12.0,
            h: 12.0,
        };
        assert!(
            !parent_bounds.safely_contains(device_clip_bounds(&near_edge_clip, transform).unwrap())
        );
    }

    #[test]
    fn translated_group_bounds_check_circles_and_clipped_paths() {
        let circle_scene = Scene {
            width: 20.0,
            height: 20.0,
            items: vec![Prim::Group {
                translate_x: 4_000_000.0,
                translate_y: 0.0,
                clip: None,
                children: vec![circle(0.0, 0.0, 1.0, RED)],
            }],
        };
        assert!(
            validate_circle_device_bounds(&circle_scene, 1.0)
                .unwrap_err()
                .contains("circle device bounds")
        );

        let path_scene = Scene {
            width: 20.0,
            height: 20.0,
            items: vec![Prim::Group {
                translate_x: 2_100_000.0,
                translate_y: 0.0,
                clip: None,
                children: vec![Prim::ClippedPath {
                    d: "M 0 0 L 1 0 L 1 1 Z".into(),
                    fill: Some(RED),
                    stroke: None,
                    stroke_width: 0.0,
                    clip: Box::new(crate::scene::ClipRect {
                        x: 0.0,
                        y: 0.0,
                        w: 20.0,
                        h: 20.0,
                    }),
                }],
            }],
        };
        assert!(
            validate_clipped_path_device_bounds(&path_scene, 2.0)
                .unwrap_err()
                .contains("clipped path device bounds")
        );
    }
}
