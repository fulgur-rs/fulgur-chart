//! 入力安全性: 信頼できない JSON spec から DoS を防ぐ上限定数と検証。
//!
//! ## 設計方針
//! - パーサーはデータ展開前に一部の上限を検査する。変換中の作業量は別途管理する。
//! - パース後の入力全体は [`validate_spec`] で検証する。パース時と同じ [`InputLimits`] を渡す。
//! - SVG の上限付き API は書き込み前に出力バイト数を検査する。PNG / WebP は
//!   描画バッファの確保前に形式別の面積上限を検査する。面積上限は設定で緩和できない。
//! - 検証で上限を超えたら、入力を切り詰めずにエラーを返す。
//!
//! ## 対象外
//! - **タイムアウト**: 各上限は実行時間を保証しない。処理時間の制約はホスト側で設定する。
//! - **stdin サイズ制限**: OS/シェルレベルで対処すべき領域。
//! - **フォントファイルサイズ**: --font はユーザ自身が渡す。不正フォントは
//!   フォント登録(FontContext)が Err を返すので別途処理済み。

use crate::ir::{ChartKind, ChartSpec, SeriesType, XPositions};
use crate::num::fmt_num;
use crate::scene::Prim;

/// tiny-skia の AA scan converter に渡せる円・クリップ device 座標絶対値上限。
///
/// tiny-skia 0.12.0 の AA edge は user/device 座標を FDot6 へ変換する際、
/// supersample shift 2 と fractional bits 6 により 256 倍して `i32` に保持し、
/// 2 点の差分も `i32` で計算する。外縁を ±4,000,000px に制限すれば最悪 span は
/// `8,000,000 * 256 = 2,048,000,000 < i32::MAX` となり、安全余裕を残せる。
pub(crate) const MAX_SAFE_DEVICE_CIRCLE_COORD_PX: f64 = 4_000_000.0;

// --- デフォルト上限定数 ---

/// wordcloud の単語数上限 (DoS 対策)。
const MAX_WORDCLOUD_WORDS: usize = 500;
/// wordcloud の 1 語あたりバイト長上限 (SVG サイズ攻撃対策)。
const MAX_WORDCLOUD_WORD_BYTES: usize = 200;

/// sankey のリンク数上限 (DoS 対策)。
/// 各リンクは 1 本のリボン(SVG path プリミティブ)になるため、リンク数がほぼ
/// プリミティブ数・パースコストに直結する。10,000 本 ≈ 出力規模・処理量ともに実用上限。
pub const MAX_SANKEY_LINKS: usize = 10_000;

/// violin の KDE で評価する密度位置数。
const VIOLIN_DENSITY_POSITIONS: usize = 100;

/// sankey のユニークノード数上限 (スタックオーバーフロー/DoS 対策)。
///
/// レイアウト(`layout/sankey.rs`)の `process_from`/`process_to`、および
/// `calculate_x` 内の `get_all_keys_forward` は、連鎖に沿ってノード 1 つあたり
/// スタックフレーム 1 つを消費する再帰で実装されている。線形連鎖(`n0→n1→…`)では
/// 再帰深さがノード数とほぼ等しくなるため、ノード数がそのままスタック消費の上限になる。
///
/// テストスレッドの既定スタックは約 2 MB(本番メインスレッドは約 8 MB)と小さい。
/// treemap がツリー深さを `DEFAULT_MAX_TREE_DEPTH = 50` で抑えてスタックを有界化する
/// のと同じ理由で、sankey もノード数を抑えて最悪ケースの再帰深さを安全圏に保つ。
/// この値は 2 MB スタックで線形連鎖をレンダリングしてもオーバーフローしないことを
/// 経験的に検証して決めている(`tests/render_sankey.rs` のスタック安全テスト参照)。
/// 線形連鎖は再帰(`process_*`/`get_all_keys_forward`)の深さを最大化する。
/// `sort_by_node_count` が使う到達数の走査は明示的なスタックで行うため、深さに加算されない。
pub const MAX_SANKEY_NODES: usize = 2_000;

/// 全系列の合計データ点数の上限(scatter/bubble 向け)。
/// 合計で抑えることで series × points の積による爆発を防ぐ。
pub const DEFAULT_MAX_TOTAL_DATA_POINTS: usize = 1_000_000;

/// 系列(dataset)の上限。
pub const DEFAULT_MAX_SERIES: usize = 1_000;

/// カテゴリ(labels)の上限。
pub const DEFAULT_MAX_CATEGORIES: usize = 100_000;

/// series × categories の積の上限(棒グラフ/折れ線 向け)。
/// bar チャートでは各セルが SVG 要素 1 つになるため積がプリミティブ数に直結する。
/// 1M 要素 × ~150 B ≈ 150 MB SVG が実用的な上限の目安。
pub const DEFAULT_MAX_CATEGORICAL_PRIMITIVES: usize = 1_000_000;

/// ラベル・タイトル文字列の上限(バイト)。
pub const DEFAULT_MAX_LABEL_BYTES: usize = 4_096;

/// Expanded byte budget for Vega-Lite text labels and escaped font-family SVG attributes.
pub const DEFAULT_MAX_TOTAL_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// Maximum UTF-8 bytes in one SVG, including definitions and markup.
pub const DEFAULT_MAX_SVG_BYTES: usize = 32 * 1024 * 1024;

/// Maximum number of explicit lines in one Chart.js title or subtitle.
pub(crate) const MAX_CHARTJS_TITLE_LINES: usize = 1_024;

/// treemap のツリー深さの上限。スタックオーバーフロー/DoS 対策。parser の groups 上限に揃える。
pub const DEFAULT_MAX_TREE_DEPTH: usize = 50;

/// spec の width/height 上限(px)。
/// Chrome のブラウザ上限(32,767 px)に合わせた値。
/// PNG 面積の独立した入口を塞ぐ目的もある。実際の PNG メモリは raster の面積チェックで保護する。
pub const DEFAULT_MAX_DIMENSION_PX: f64 = 32_768.0;

/// 明示マーカー半径の上限(px)。
///
/// サポートする最大 scene 寸法を超える半径は、可視領域を覆い切った後の見た目に
/// 有用な差を加えず、SVG と raster で異なる数値限界だけを露出する。このため
/// backend-neutral な IR 契約として scene 寸法上限に揃える。
pub const MAX_MARKER_RADIUS_PX: f64 = DEFAULT_MAX_DIMENSION_PX;
/// The widest place of a trail drawn through points, like the largest point.
pub(crate) const MAX_TRAIL_WIDTH_PX: f64 = 2.0 * MAX_MARKER_RADIUS_PX;

/// Dataset `borderDash` の要素数上限。
/// gap ごとの線分に dash を複製する際のメモリ・出力サイズ増幅を定数倍に制限する。
pub const MAX_BORDER_DASH_ELEMENTS: usize = 64;
/// Upper bound for explicit stroke dash values copied into Scene primitives.
/// This limits allocation amplification when many marks share one dash pattern.
pub const MAX_STROKE_DASH_EXPANSION_ELEMENTS: usize = 1_000_000;
/// The most lines and curves that symbols drawn from paths may have together.
pub const MAX_SYMBOL_PATH_COMMANDS: usize = 250_000;
/// Backward-compatible name for the rule mark expansion limit.
pub const MAX_RULE_DASH_EXPANSION_ELEMENTS: usize = MAX_STROKE_DASH_EXPANSION_ELEMENTS;

/// spec の width/height 下限(px)。
/// ゼロ・負値はレイアウトで除算異常を起こし得るため拒否する。
pub const DEFAULT_MIN_DIMENSION_PX: f64 = 1.0;

// --- 設定構造体 ---

/// 入力検証の上限設定。各フィールドはデフォルト値から変更できる。
///
/// # 例
/// ```
/// use fulgur_chart::guard::InputLimits;
///
/// // デフォルト上限を使う
/// let limits = InputLimits::default();
///
/// // 上限を緩める(信頼済みの大規模データ向け)
/// let relaxed = InputLimits {
///     max_series: 5_000,
///     max_categorical_primitives: 10_000_000,
///     ..InputLimits::default()
/// };
///
/// // 上限を厳しくする(公開 API 向け)
/// let strict = InputLimits {
///     max_series: 20,
///     max_categories: 500,
///     max_categorical_primitives: 10_000,
///     ..InputLimits::default()
/// };
/// ```
#[derive(Debug, Clone)]
pub struct InputLimits {
    /// 全系列の合計データ点数の上限(scatter/bubble 向け)。
    pub max_total_data_points: usize,
    /// 系列(dataset)の上限。
    pub max_series: usize,
    /// カテゴリ(labels)の上限。
    pub max_categories: usize,
    /// series × categories の積の上限(bar/line チャートの SVG プリミティブ数を抑える)。
    pub max_categorical_primitives: usize,
    /// geoshape の Feature 数の上限。
    pub max_geo_features: usize,
    /// geoshape の総座標頂点数の上限。
    pub max_geo_vertices: usize,
    /// geoshape の描画 primitive 数の上限。
    pub max_geo_primitives: usize,
    /// ラベル・タイトル文字列の上限(バイト)。
    pub max_label_bytes: usize,
    /// Vega-Lite text labels plus escaped font-family SVG attributes' expanded bytes.
    pub max_total_text_bytes: usize,
    /// Maximum serialized SVG size in bytes. Defaults to 32 MiB.
    pub max_svg_bytes: usize,
    /// Vega-Lite composition nesting depth (root composition has depth 1).
    pub max_vega_composition_depth: usize,
    /// Vega-Lite unit-view count across layer/concat descendants.
    pub max_vega_composition_views: usize,
    /// width/height の上限(px)。
    pub max_dimension_px: f64,
    /// width/height の下限(px)。
    pub min_dimension_px: f64,
}

impl Default for InputLimits {
    fn default() -> Self {
        Self {
            max_total_data_points: DEFAULT_MAX_TOTAL_DATA_POINTS,
            max_series: DEFAULT_MAX_SERIES,
            max_categories: DEFAULT_MAX_CATEGORIES,
            max_categorical_primitives: DEFAULT_MAX_CATEGORICAL_PRIMITIVES,
            max_geo_features: 100_000,
            max_geo_vertices: 1_000_000,
            max_geo_primitives: 1_000_000,
            max_label_bytes: DEFAULT_MAX_LABEL_BYTES,
            max_total_text_bytes: DEFAULT_MAX_TOTAL_TEXT_BYTES,
            max_svg_bytes: DEFAULT_MAX_SVG_BYTES,
            max_vega_composition_depth: 32,
            max_vega_composition_views: 256,
            max_dimension_px: DEFAULT_MAX_DIMENSION_PX,
            min_dimension_px: DEFAULT_MIN_DIMENSION_PX,
        }
    }
}

// --- 検証 ---

/// treemap のツリーを再帰走査し、ノード総数を返す。各ノードのラベル長を
/// `max_label_bytes` で検証し、深さが `DEFAULT_MAX_TREE_DEPTH` を超えたら Err。
/// 深さチェックはノード処理の直前に行う。空の `children` への再帰では発火しないため、
/// 深さちょうど `DEFAULT_MAX_TREE_DEPTH` の葉を持つ有効なツリーは受理される。
/// 実ノードが深さ上限超で初めて Err になるため、本関数自身の再帰も有界。
fn validate_tree(
    nodes: &[crate::ir::TreeNode],
    depth: usize,
    limits: &InputLimits,
) -> Result<usize, String> {
    let mut count = 0usize;
    for n in nodes {
        if depth > DEFAULT_MAX_TREE_DEPTH {
            return Err(format!(
                "treemap のツリー深さが上限 {} を超えています",
                DEFAULT_MAX_TREE_DEPTH,
            ));
        }
        if n.label.len() > limits.max_label_bytes {
            return Err(format!(
                "treemap ラベルの長さ {} バイトが上限 {} を超えています",
                n.label.len(),
                limits.max_label_bytes,
            ));
        }
        count += 1 + validate_tree(&n.children, depth + 1, limits)?;
    }
    Ok(count)
}

/// ChartSpec が `limits` の入力上限内にあることを検証する。
///
/// CLI は `--width`/`--height` オーバーライドを適用した後にこの関数を呼ぶ。
/// 超過した場合は `Err(説明メッセージ)` を返す。
/// Samples given to a boxplot dataset, nulls included.
fn box_sample_slots(series: &crate::ir::Series) -> usize {
    series.box_points.iter().fold(0usize, |count, point| {
        count.saturating_add(point.sample_slots)
    })
}

fn violin_raw_sample_slots(series: &crate::ir::Series) -> usize {
    series
        .violin_samples
        .iter()
        .fold(0usize, |count, group| count.saturating_add(group.len()))
}

fn violin_finite_sample_count(spec: &ChartSpec) -> usize {
    spec.series.iter().fold(0usize, |count, series| {
        let finite = series
            .violin_samples
            .iter()
            .flat_map(|group| group.iter())
            .filter(|sample| sample.is_some_and(|value| value.is_finite()))
            .count();
        count.saturating_add(finite)
    })
}

fn violin_kde_work_exceeds(finite_samples: usize, max_data_points: usize) -> bool {
    finite_samples.saturating_mul(VIOLIN_DENSITY_POSITIONS)
        > max_data_points.saturating_mul(VIOLIN_DENSITY_POSITIONS)
}

fn violin_nonempty_group_count(spec: &ChartSpec) -> usize {
    spec.series.iter().fold(0usize, |count, series| {
        let groups = series
            .violin_samples
            .iter()
            .take(spec.categories.len())
            .filter(|group| {
                group
                    .iter()
                    .any(|sample| sample.is_some_and(f64::is_finite))
            })
            .count();
        count.saturating_add(groups)
    })
}

pub fn validate_spec(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    if matches!(spec.kind, ChartKind::VegaComposition(_)) {
        validate_vega_composition(spec, limits)?;
        #[cfg(feature = "default-font")]
        let font = crate::font::DEFAULT_FONT;
        #[cfg(all(test, not(feature = "default-font")))]
        let font = crate::font::TEST_FONT;
        #[cfg(all(not(test), not(feature = "default-font")))]
        let font = crate::font::DEFAULT_FONT;
        if font.is_empty() {
            // Without a bundled font the resolved image size is checked when rendering,
            // with the caller's font (`validate_spec_with_measurer`).
            return Ok(());
        }
        let measurer = crate::text::TextMeasurer::new(font)
            .map_err(|error| format!("failed to measure plot-area scene: {error}"))?;
        return validate_plot_area_scene_with_measurer(spec, limits, &measurer);
    }
    validate_spec_base(spec, limits)?;
    if !matches!(
        spec.size_mode,
        crate::ir::SizeMode::PlotArea | crate::ir::SizeMode::VegaView
    ) {
        return Ok(());
    }
    #[cfg(feature = "default-font")]
    let font = crate::font::DEFAULT_FONT;
    #[cfg(all(test, not(feature = "default-font")))]
    let font = crate::font::TEST_FONT;
    #[cfg(all(not(test), not(feature = "default-font")))]
    let font = crate::font::DEFAULT_FONT;
    if font.is_empty() && matches!(spec.size_mode, crate::ir::SizeMode::VegaView) {
        // Without a bundled font the resolved image size is checked when rendering,
        // with the caller's font (`validate_spec_with_measurer`).
        return Ok(());
    }
    let measurer = crate::text::TextMeasurer::new(font)
        .map_err(|error| format!("failed to measure plot-area scene: {error}"))?;
    validate_plot_area_scene_with_measurer(spec, limits, &measurer)
}

/// [`validate_spec`] と同じ入力上限を、実際の描画に使う文字幅測定器で検証する。
pub fn validate_spec_with_measurer(
    spec: &ChartSpec,
    limits: &InputLimits,
    measurer: &crate::text::TextMeasurer<'_>,
) -> Result<(), String> {
    if matches!(spec.kind, ChartKind::VegaComposition(_)) {
        validate_vega_composition(spec, limits)?;
        return validate_plot_area_scene_with_measurer(spec, limits, measurer);
    }
    validate_spec_base(spec, limits)?;
    validate_plot_area_scene_with_measurer(spec, limits, measurer)
}

/// Validate every unit leaf and enforce composition-wide point and primitive budgets.
pub fn validate_vega_composition(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let ChartKind::VegaComposition(root) = &spec.kind else {
        return Ok(());
    };
    if spec.size_mode == crate::ir::SizeMode::Canvas {
        // The size of the whole image was given; otherwise it follows from the views.
        validate_size(spec.width, spec.height, limits)?;
    }
    #[derive(Default)]
    struct Counts {
        views: usize,
        points: usize,
        primitives: usize,
        geo_primitives: usize,
        stroke_dash_expansion: usize,
        symbol_path_commands: usize,
        text_bytes: usize,
        font_attribute_bytes: usize,
        shared_domain_entries: usize,
        rect_grid_cells: usize,
        marker_area: f64,
        tick_font_bytes: usize,
        image_href_bytes: usize,
    }

    fn shared_categories(domain: Option<&crate::ir::VegaScaleDomain>) -> usize {
        match domain {
            Some(crate::ir::VegaScaleDomain::Categories(categories)) => categories.len(),
            _ => 0,
        }
    }

    fn visit(
        node: &crate::ir::VegaCompositionNode,
        depth: usize,
        limits: &InputLimits,
        counts: &mut Counts,
    ) -> Result<(), String> {
        let legends = &node.legends().legends;
        validate_vega_legends(legends, limits)?;
        counts.symbol_path_commands = counts
            .symbol_path_commands
            .saturating_add(legend_path_commands(legends));
        check_symbol_path_commands(counts.symbol_path_commands)
            .map_err(|error| format!("Vega-Lite composition: {error}"))?;
        if let Some(title) = node.title() {
            validate_titles(Some(&title.title), title.subtitle.as_ref(), limits)?;
        }
        // A symbol and a label for each entry, and the title.
        counts.primitives = legends
            .iter()
            .map(|legend| legend.entries.len().saturating_mul(2).saturating_add(1))
            .fold(counts.primitives, usize::saturating_add);
        match node {
            crate::ir::VegaCompositionNode::Unit(leaf) => {
                counts.views = counts.views.saturating_add(1);
                if counts.views > limits.max_vega_composition_views {
                    return Err(format!(
                        "Vega-Lite composition exceeds max_vega_composition_views ({}) at {}",
                        limits.max_vega_composition_views, leaf.path
                    ));
                }
                validate_spec_base(&leaf.spec, limits)
                    .map_err(|error| format!("{}: {error}", leaf.path))?;
                // leaf 単体の上限に加え、composition 全体のマーカー面積も合算して制限する。
                counts.marker_area += marker_raster_area(&leaf.spec);
                check_marker_raster_area(counts.marker_area)
                    .map_err(|error| format!("Vega-Lite composition {error} at {}", leaf.path))?;
                counts.stroke_dash_expansion = counts
                    .stroke_dash_expansion
                    .saturating_add(vega_stroke_dash_expansion(&leaf.spec));
                if counts.stroke_dash_expansion > MAX_STROKE_DASH_EXPANSION_ELEMENTS {
                    return Err(format!(
                        "Vega-Lite composition strokeDash expansion {} exceeds limit {} at {}",
                        counts.stroke_dash_expansion, MAX_STROKE_DASH_EXPANSION_ELEMENTS, leaf.path
                    ));
                }
                counts.symbol_path_commands = counts
                    .symbol_path_commands
                    .saturating_add(symbol_path_commands(&leaf.spec));
                check_symbol_path_commands(counts.symbol_path_commands)
                    .map_err(|error| format!("Vega-Lite composition: {error} at {}", leaf.path))?;
                // Each leaf's image hrefs are bounded individually; the composition shares one
                // SVG document, so their emitted bytes must also be bounded in total (FCHART-6).
                counts.image_href_bytes = counts
                    .image_href_bytes
                    .saturating_add(vega_image_href_bytes(&leaf.spec));
                if counts.image_href_bytes > limits.max_total_text_bytes {
                    return Err(format!(
                        "Vega-Lite composition image href bytes {} exceed max_total_text_bytes ({}) at {}",
                        counts.image_href_bytes, limits.max_total_text_bytes, leaf.path
                    ));
                }
                if let ChartKind::VegaText(data) = &leaf.spec.kind {
                    // The same per-mark expansion the leaf check budgets: an ellipsis and a
                    // font attribute on every line.
                    let leaf_text_bytes = data.marks.iter().fold(0usize, |total, mark| {
                        total.saturating_add(vega_text_mark_budget(mark).text_bytes)
                    });
                    counts.text_bytes = counts.text_bytes.saturating_add(leaf_text_bytes);
                    if counts.text_bytes > limits.max_total_text_bytes {
                        return Err(format!(
                            "Vega-Lite composition text label bytes {} exceeds max_total_text_bytes ({}) at {}",
                            counts.text_bytes, limits.max_total_text_bytes, leaf.path
                        ));
                    }
                    let leaf_font_attribute_bytes =
                        data.marks.iter().fold(0usize, |total, mark| {
                            total.saturating_add(vega_text_mark_budget(mark).font_attribute_bytes)
                        });
                    counts.font_attribute_bytes = counts
                        .font_attribute_bytes
                        .saturating_add(leaf_font_attribute_bytes);
                    let expanded_text_bytes = counts
                        .text_bytes
                        .saturating_add(counts.font_attribute_bytes);
                    if expanded_text_bytes > limits.max_total_text_bytes {
                        return Err(format!(
                            "Vega-Lite composition text and font-family SVG attribute bytes {expanded_text_bytes} exceed max_total_text_bytes ({}) at {}",
                            limits.max_total_text_bytes, leaf.path
                        ));
                    }
                }
                let series_points = leaf.spec.series.iter().fold(0usize, |count, series| {
                    count
                        .saturating_add(series.values.len())
                        .saturating_add(series.points.len())
                        .saturating_add(series.box_points.len())
                        .saturating_add(series.links.len())
                });
                let leaf_points = match &leaf.spec.kind {
                    ChartKind::VegaRect { cells, .. } => {
                        cells.iter().flatten().filter(|cell| cell.is_some()).count()
                    }
                    ChartKind::GeoShape { data } => data.features.len(),
                    ChartKind::VegaText(data) => data.marks.len(),
                    ChartKind::VegaTick(data) => data.marks.len(),
                    ChartKind::VegaRule(data) => data.segments.len(),
                    ChartKind::ErrorMark(data) => series_points.max(data.ranges.len()),
                    ChartKind::VegaBoxPlot(data) => {
                        data.groups.iter().fold(0usize, |count, group| {
                            count.saturating_add(group.point_count)
                        })
                    }
                    _ => series_points,
                };
                counts.points = counts.points.saturating_add(leaf_points);
                if counts.points > limits.max_total_data_points {
                    return Err(format!(
                        "Vega-Lite composition point count {} exceeds max_total_data_points ({}) at {}",
                        counts.points, limits.max_total_data_points, leaf.path
                    ));
                }
                // Shared position/color domains are cloned into every leaf and expand its
                // categories at render time, so budget them alongside the local data
                // (FCHART-16).
                let shared_x = shared_categories(leaf.scales.x.as_ref());
                let shared_y = shared_categories(leaf.scales.y.as_ref());
                let shared_color = shared_categories(leaf.scales.color.as_ref());
                // A shared position domain becomes the leaf's point-scale labels at layout
                // time, so it obeys the same category and label limits as the leaf's own labels.
                for (channel, domain) in [("x", &leaf.scales.x), ("y", &leaf.scales.y)] {
                    if let Some(crate::ir::VegaScaleDomain::Categories(labels)) = domain {
                        validate_point_labels(
                            &format!("composition shared {channel}"),
                            labels,
                            limits,
                        )
                        .map_err(|error| format!("{error} at {}", leaf.path))?;
                    }
                }
                // Every leaf writes its tick font attributes onto each of those labels.
                counts.tick_font_bytes = counts.tick_font_bytes.saturating_add(
                    tick_font_expansion_bytes(&leaf.spec, [shared_x, shared_y], limits)
                        .map_err(|error| format!("{error} at {}", leaf.path))?,
                );
                if counts.tick_font_bytes > limits.max_total_text_bytes {
                    return Err(format!(
                        "Vega-Lite composition tick label font attribute bytes {} exceeds max_total_text_bytes ({}) at {}",
                        counts.tick_font_bytes, limits.max_total_text_bytes, leaf.path
                    ));
                }
                counts.shared_domain_entries = counts
                    .shared_domain_entries
                    .saturating_add(shared_x)
                    .saturating_add(shared_y)
                    .saturating_add(shared_color);
                if counts.shared_domain_entries > limits.max_categorical_primitives {
                    return Err(format!(
                        "Vega-Lite composition shared scale domain entries {} exceed max_categorical_primitives ({}) at {}",
                        counts.shared_domain_entries, limits.max_categorical_primitives, leaf.path
                    ));
                }
                // Shared x/y domains re-grid every rect leaf to the full shared label product
                // at layout time, so bound the expanded grid before it is allocated.
                if let ChartKind::VegaRect {
                    x_labels,
                    y_labels,
                    cells,
                } = &leaf.spec.kind
                {
                    let columns = if shared_x > 0 {
                        shared_x
                    } else {
                        x_labels.len()
                    };
                    let rows = if shared_y > 0 {
                        shared_y
                    } else {
                        y_labels.len()
                    };
                    // The x domain is applied first and widens every existing local row
                    // before the y domain re-grids rows, so the peak allocation is
                    // `shared_x * max(local rows, final rows)`.
                    let peak_rows = if shared_x > 0 {
                        rows.max(cells.len()).max(y_labels.len())
                    } else {
                        rows
                    };
                    counts.rect_grid_cells = counts
                        .rect_grid_cells
                        .saturating_add(columns.saturating_mul(peak_rows));
                    if counts.rect_grid_cells > limits.max_categorical_primitives {
                        return Err(format!(
                            "Vega-Lite composition rect grid cells {} exceed max_categorical_primitives ({}) at {}",
                            counts.rect_grid_cells, limits.max_categorical_primitives, leaf.path
                        ));
                    }
                }
                let effective_categories = leaf.spec.categories.len().max(shared_x).max(shared_y);
                let leaf_mark_primitives = match &leaf.spec.kind {
                    ChartKind::Bar { .. }
                    | ChartKind::Line { .. }
                    | ChartKind::Trail
                    | ChartKind::Mixed { .. } => {
                        leaf.spec.series.len().saturating_mul(effective_categories)
                    }
                    ChartKind::Scatter | ChartKind::Bubble | ChartKind::Square => leaf
                        .spec
                        .series
                        .iter()
                        .map(|series| series.points.len())
                        .fold(0usize, usize::saturating_add),
                    ChartKind::VegaRect { cells, .. } => {
                        cells.iter().flatten().filter(|cell| cell.is_some()).count()
                    }
                    ChartKind::VegaImage(_) => leaf_points,
                    // Every line of a label is its own text element.
                    ChartKind::VegaText(data) => data.marks.iter().fold(0usize, |total, mark| {
                        total.saturating_add(vega_text_mark_budget(mark).lines)
                    }),
                    ChartKind::VegaTick(data) => data.marks.len(),
                    ChartKind::VegaRule(data) => data.segments.len(),
                    ChartKind::GeoShape { data } => data.features.len(),
                    ChartKind::ErrorMark(data) => error_mark_primitive_count(data),
                    ChartKind::VegaBoxPlot(data) => vega_boxplot_primitive_count(data),
                    _ => 0,
                };
                counts.primitives = counts.primitives.saturating_add(leaf_mark_primitives);
                if counts.primitives > limits.max_categorical_primitives {
                    return Err(format!(
                        "Vega-Lite composition primitive count {} exceeds max_categorical_primitives ({}) at {}",
                        counts.primitives, limits.max_categorical_primitives, leaf.path
                    ));
                }
                if let ChartKind::GeoShape { data } = &leaf.spec.kind {
                    let leaf_geo_primitives =
                        data.features.iter().fold(0usize, |total, feature| {
                            total.saturating_add(
                                feature
                                    .geometry
                                    .as_ref()
                                    .map(estimate_geo_primitives)
                                    .unwrap_or(0),
                            )
                        });
                    counts.geo_primitives =
                        counts.geo_primitives.saturating_add(leaf_geo_primitives);
                    if counts.geo_primitives > limits.max_geo_primitives {
                        return Err(format!(
                            "Vega-Lite composition geoshape primitive count {} exceeds max_geo_primitives ({}) at {}",
                            counts.geo_primitives, limits.max_geo_primitives, leaf.path
                        ));
                    }
                }
                Ok(())
            }
            crate::ir::VegaCompositionNode::Layer(layer) => {
                let node_depth = depth.saturating_add(1);
                if node_depth > limits.max_vega_composition_depth {
                    return Err(format!(
                        "Vega-Lite composition depth {node_depth} exceeds max_vega_composition_depth ({}) at {}",
                        limits.max_vega_composition_depth, layer.path
                    ));
                }
                for child in &layer.children {
                    visit(child, node_depth, limits, counts)?;
                }
                Ok(())
            }
            crate::ir::VegaCompositionNode::Concat(concat) => {
                let node_depth = depth.saturating_add(1);
                if node_depth > limits.max_vega_composition_depth {
                    return Err(format!(
                        "Vega-Lite composition depth {node_depth} exceeds max_vega_composition_depth ({}) at {}",
                        limits.max_vega_composition_depth, concat.path
                    ));
                }
                if let Some(facet) = &concat.facet {
                    let budget = validate_vega_facet(facet, limits)
                        .map_err(|error| format!("{error} at {}", concat.path))?;
                    counts.primitives = counts.primitives.saturating_add(budget.lines);
                    counts.text_bytes = counts.text_bytes.saturating_add(budget.text_bytes);
                    counts.font_attribute_bytes = counts
                        .font_attribute_bytes
                        .saturating_add(budget.font_attribute_bytes);
                    let expanded = counts
                        .text_bytes
                        .saturating_add(counts.font_attribute_bytes);
                    if expanded > limits.max_total_text_bytes {
                        return Err(format!(
                            "Vega-Lite composition text and font SVG attribute bytes {expanded} exceed max_total_text_bytes ({}) at {}",
                            limits.max_total_text_bytes, concat.path
                        ));
                    }
                    if counts.primitives > limits.max_categorical_primitives {
                        return Err(format!(
                            "Vega-Lite composition primitive count {} exceeds max_categorical_primitives ({}) at {}",
                            counts.primitives, limits.max_categorical_primitives, concat.path
                        ));
                    }
                }
                for child in &concat.children {
                    visit(child, node_depth, limits, counts)?;
                }
                Ok(())
            }
        }
    }

    visit(root, 0, limits, &mut Counts::default())
}

/// Check the texts and fonts of facet headers, and sum up what they expand to once drawn.
fn validate_vega_facet(
    facet: &crate::ir::VegaFacet,
    limits: &InputLimits,
) -> Result<VegaTextMarkBudget, String> {
    let mut budget = VegaTextMarkBudget {
        lines: 0,
        text_bytes: 0,
        font_attribute_bytes: 0,
    };
    let cells = facet.cells.len();
    let headers = [&facet.row, &facet.column, &facet.facet];
    for header in headers.into_iter().flatten() {
        // A label turned to the side of the other channel stands beside every view of its row
        // or column, so each one is counted as often as that.
        let label_draws = cells.div_ceil(header.label.texts.len().max(1)).max(1);
        let texts = header.title.iter().map(|title| (title, 1));
        for (text, draws) in texts.chain([(&header.label, label_draws)]) {
            let fonts = [
                ("font", text.font_family.as_deref()),
                ("font weight", text.font_weight.as_deref()),
                ("font style", text.font_style.as_deref()),
            ];
            // The default font is written on every text too.
            let mut attribute_bytes = match text.font_family {
                Some(_) => 0,
                None => crate::svg::xml_escape_attr_len(crate::font::DEFAULT_SVG_FONT_FAMILY),
            };
            for (name, value) in fonts {
                let Some(value) = value else {
                    continue;
                };
                if value.len() > limits.max_label_bytes {
                    return Err(format!(
                        "facet header {name} length {} bytes exceeds limit {}",
                        value.len(),
                        limits.max_label_bytes
                    ));
                }
                attribute_bytes =
                    attribute_bytes.saturating_add(crate::svg::xml_escape_attr_len(value));
            }
            let ellipsis_bytes = if text.limit > 0.0 {
                crate::layout::vega_text::DEFAULT_ELLIPSIS.len()
            } else {
                0
            };
            for content in &text.texts {
                if content.len() > limits.max_label_bytes {
                    return Err(format!(
                        "facet header text length {} bytes exceeds limit {}",
                        content.len(),
                        limits.max_label_bytes
                    ));
                }
                budget.text_bytes = budget
                    .text_bytes
                    .saturating_add((content.len() + ellipsis_bytes).saturating_mul(draws));
            }
            let lines = text.texts.len().saturating_mul(draws);
            budget.lines = budget.lines.saturating_add(lines);
            budget.font_attribute_bytes = budget
                .font_attribute_bytes
                .saturating_add(attribute_bytes.saturating_mul(lines));
        }
    }
    Ok(budget)
}

/// Check the text and fonts of a title and its subtitle.
fn validate_titles(
    title: Option<&crate::ir::ChartJsTitle>,
    subtitle: Option<&crate::ir::ChartJsTitle>,
    limits: &InputLimits,
) -> Result<(), String> {
    for (name, title) in [("title", title), ("subtitle", subtitle)] {
        let Some(title) = title else {
            continue;
        };
        if title.text.len() > MAX_CHARTJS_TITLE_LINES {
            return Err(format!(
                "Chart.js {name} has {} lines; limit is {MAX_CHARTJS_TITLE_LINES}",
                title.text.len(),
            ));
        }
        let mut total_bytes = 0usize;
        for line in &title.text {
            if line.len() > limits.max_label_bytes {
                return Err(format!(
                    "Chart.js {name} text line length {} bytes exceeds limit {}",
                    line.len(),
                    limits.max_label_bytes,
                ));
            }
            total_bytes = total_bytes.saturating_add(line.len());
        }
        if total_bytes > limits.max_label_bytes {
            return Err(format!(
                "Chart.js {name} total text length {total_bytes} bytes exceeds limit {}",
                limits.max_label_bytes,
            ));
        }
        for (attribute, value) in [
            ("font.family", title.font_family.as_deref()),
            ("font.weight", title.font_weight.as_deref()),
            ("font.style", title.font_style.as_deref()),
        ] {
            if let Some(value) = value
                && value.len() > limits.max_label_bytes
            {
                return Err(format!(
                    "Chart.js {name} {attribute} length {} bytes exceeds limit {}",
                    value.len(),
                    limits.max_label_bytes,
                ));
            }
        }
    }
    Ok(())
}

/// How many lines and curves the symbols of `legends` have.
fn legend_path_commands(legends: &[crate::ir::VegaLegend]) -> usize {
    legends
        .iter()
        .flat_map(|legend| &legend.entries)
        .map(|entry| match &entry.symbol.shape {
            crate::ir::VegaLegendShape::Point(style) => path_commands(style),
            _ => 0,
        })
        .fold(0, usize::saturating_add)
}

/// Check the text, fonts and symbols of Vega-Lite legends, and how many entries they draw.
fn validate_vega_legends(
    legends: &[crate::ir::VegaLegend],
    limits: &InputLimits,
) -> Result<(), String> {
    let entries = legends
        .iter()
        .map(|legend| {
            let bar = legend.gradient.as_ref();
            let labels = bar.map_or(0, |bar| match (&bar.values, bar.tick_count) {
                (Some(values), _) => values.len(),
                // d3 draws up to twice the ticks asked for.
                (None, count) => (2.0 * count.unwrap_or(0.0)) as usize,
            });
            legend.entries.len().saturating_add(labels)
        })
        .fold(0, usize::saturating_add);
    if entries > limits.max_categorical_primitives {
        return Err(format!(
            "legend entry count {entries} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    for legend in legends {
        let labels = legend.entries.iter().map(|entry| &entry.label);
        if let Some(text) = labels
            .chain(&legend.title)
            .find(|text| text.len() > limits.max_label_bytes)
        {
            return Err(format!(
                "legend text length {} bytes exceeds limit {}",
                text.len(),
                limits.max_label_bytes,
            ));
        }
        let style = &legend.style;
        for size in [style.title_font_size, style.label_font_size]
            .into_iter()
            .flatten()
        {
            if !(size > 0.0 && size <= limits.max_dimension_px) {
                return Err(format!(
                    "legend font size must be finite, positive and at most {}",
                    limits.max_dimension_px
                ));
            }
        }
        let lengths = [
            style.title_limit,
            style.title_padding,
            style.label_limit,
            style.label_offset,
            style.row_padding,
            style.column_padding,
            style.offset,
            style.padding,
            style.gradient_length,
            style.gradient_thickness,
            style.clip_height,
        ];
        if lengths
            .into_iter()
            .flatten()
            .any(|length| !(length.is_finite() && length >= 0.0))
        {
            return Err("legend lengths must be finite and nonnegative".into());
        }
        let (x, y) = style.position;
        let mut position = x.into_iter().chain(y);
        if position.any(|place| place.is_nan() || place.abs() > limits.max_dimension_px) {
            return Err(format!(
                "legend positions must be numbers of at most {}",
                limits.max_dimension_px
            ));
        }
        if let Some(gradient) = &legend.gradient {
            let mut numbers = gradient.values.iter().flatten().chain(&gradient.tick_count);
            if numbers.any(|number| !number.is_finite()) {
                return Err("legend values must be finite".into());
            }
            // Labels outside the scale stand beyond the bar, at any distance.
            let length = style.gradient_length.unwrap_or(200.0);
            let ramp = &gradient.ramp;
            let far = |value: &f64| {
                let place = crate::layout::vega_legend::fraction(*value, ramp.min, ramp.max);
                place.is_nan() || place.abs() * length > limits.max_dimension_px
            };
            if gradient.values.iter().flatten().any(far) {
                return Err("legend values are too far outside the color scale".into());
            }
        }
        for symbol in legend.entries.iter().map(|entry| &entry.symbol) {
            for (name, length) in [("radius", symbol.radius), ("stroke", symbol.stroke_width)] {
                if !(0.0..=MAX_MARKER_RADIUS_PX).contains(&length) {
                    return Err(format!(
                        "legend symbol {name} must be finite and within the marker limit"
                    ));
                }
            }
            validate_vega_stroke_dash_pattern("legend", "symbol", &symbol.dash)?;
        }
    }
    Ok(())
}

fn estimate_geo_primitives(geometry: &crate::ir::GeoGeometry) -> usize {
    use crate::ir::GeoGeometry;
    match geometry {
        GeoGeometry::Point(_) => 1,
        GeoGeometry::MultiPoint(points) => points.len(),
        GeoGeometry::LineString(points) => usize::from(!points.is_empty()),
        GeoGeometry::MultiLineString(lines) => lines.len(),
        GeoGeometry::Polygon(rings) => usize::from(!rings.is_empty()),
        GeoGeometry::MultiPolygon(polygons) => polygons.len(),
        GeoGeometry::GeometryCollection(geometries) => {
            if geometries.is_empty() {
                1
            } else {
                geometries.iter().fold(0usize, |count, geometry| {
                    count.saturating_add(estimate_geo_primitives(geometry))
                })
            }
        }
    }
}

fn validate_vega_stroke_dash_pattern(
    mark_name: &str,
    part_name: &str,
    pattern: &[f64],
) -> Result<(), String> {
    if pattern.len() > MAX_BORDER_DASH_ELEMENTS {
        return Err(format!(
            "{mark_name} {part_name}.strokeDash must contain at most {MAX_BORDER_DASH_ELEMENTS} finite non-negative numbers"
        ));
    }
    if pattern
        .iter()
        .any(|value| !value.is_finite() || *value < 0.0)
    {
        return Err(format!(
            "{mark_name} {part_name}.strokeDash values must be finite and nonnegative"
        ));
    }
    Ok(())
}

fn validate_stroke_dash_expansion(mark_name: &str, elements: usize) -> Result<(), String> {
    if elements > MAX_STROKE_DASH_EXPANSION_ELEMENTS {
        return Err(format!(
            "{mark_name} strokeDash expansion {elements} exceeds limit {MAX_STROKE_DASH_EXPANSION_ELEMENTS}"
        ));
    }
    Ok(())
}

/// Limit the pieces that dash patterns cut the lines of the axes into. How many ticks and
/// grid lines there are is only known once the axes are laid out.
pub(crate) fn validate_axis_dashes(pieces: f64) -> Result<(), String> {
    if pieces > MAX_STROKE_DASH_EXPANSION_ELEMENTS as f64 {
        return Err(format!(
            "the dash patterns of the axes cut their lines into more than {MAX_STROKE_DASH_EXPANSION_ELEMENTS} pieces"
        ));
    }
    Ok(())
}

/// Marks that `mark.clip` cuts off at the view may still be far longer than it: limit the
/// dashes of the long ones. The canvas limits the others.
pub(crate) fn validate_clipped_dashes(items: &[Prim], view: (f64, f64)) -> Result<(), String> {
    let long = 4.0 * (view.0 + view.1);
    let distance = |a: (f64, f64), b: (f64, f64)| (b.0 - a.0).hypot(b.1 - a.1);
    let along = |points: &[(f64, f64)]| -> f64 {
        points
            .windows(2)
            .map(|pair| distance(pair[0], pair[1]))
            .sum()
    };
    let mut pieces = 0.0;
    for item in items {
        let (length, dash) = match item {
            Prim::Line {
                x1,
                y1,
                x2,
                y2,
                dash,
                ..
            } => (distance((*x1, *y1), (*x2, *y2)), dash),
            Prim::StyledPolyline { points, dash, .. } => (along(points), dash),
            Prim::StyledPath { d, dash, .. } if !dash.is_empty() => {
                // Absolute coordinates: their polygon is at least as long as the curve.
                let numbers: Vec<f64> = d
                    .split(|c: char| c.is_ascii_uppercase() || c == ' ' || c == ',')
                    .filter_map(|number| number.parse().ok())
                    .collect();
                let points: Vec<(f64, f64)> = numbers
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&[x, y]| (x, y))
                    .collect();
                (along(&points), dash)
            }
            _ => continue,
        };
        let period: f64 = dash.iter().sum();
        if length > long && period > 0.0 {
            pieces += length / period * dash.len() as f64;
        }
    }
    if pieces > MAX_STROKE_DASH_EXPANSION_ELEMENTS as f64 {
        return Err(format!(
            "the dash patterns of the marks outside of the view cut them into more than {MAX_STROKE_DASH_EXPANSION_ELEMENTS} pieces"
        ));
    }
    Ok(())
}

pub(crate) fn path_commands(style: &crate::ir::DatasetPointStyle) -> usize {
    match style {
        crate::ir::DatasetPointStyle::VegaPath(path) => path.len(),
        _ => 0,
    }
}

/// How many lines and curves the symbols that are drawn from paths have in all points and
/// legends.
fn symbol_path_commands(spec: &ChartSpec) -> usize {
    let commands = path_commands;
    let legends = legend_path_commands(&spec.legend_options.vega_legends);
    spec.series.iter().fold(legends, |total, series| {
        let Some(look) = series.line_style.as_deref() else {
            return total;
        };
        let points = series.points.len().max(series.values.len());
        let own = &look.points.style;
        if own.is_empty() {
            let common = look.point_style.as_ref().map_or(0, commands);
            return total.saturating_add(common.saturating_mul(points));
        }
        // The symbols of the points replace the common one.
        let own = own.iter().cycle().take(points).map(commands);
        own.fold(total, usize::saturating_add)
    })
}

pub(crate) fn check_symbol_path_commands(count: usize) -> Result<(), String> {
    if count > MAX_SYMBOL_PATH_COMMANDS {
        return Err(format!(
            "the symbols of the chart have {count} lines and curves, more than {MAX_SYMBOL_PATH_COMMANDS}"
        ));
    }
    Ok(())
}

fn vega_stroke_dash_expansion(spec: &ChartSpec) -> usize {
    match &spec.kind {
        ChartKind::ErrorMark(data) => error_mark_stroke_dash_expansion(data),
        ChartKind::VegaBoxPlot(data) => vega_boxplot_stroke_dash_expansion(data),
        ChartKind::VegaRule(data) => vega_rule_stroke_dash_expansion(data),
        _ => 0,
    }
}

fn error_mark_stroke_dash_expansion(data: &crate::ir::ErrorMarkData) -> usize {
    match data.kind {
        crate::ir::ErrorMarkKind::ErrorBar => {
            let rule_per_range = if data.style.rule.visible {
                data.style.rule.stroke_dash.len()
            } else {
                0
            };
            let ticks_per_range = if data.style.ticks.visible {
                data.style.ticks.stroke_dash.len().saturating_mul(2)
            } else {
                0
            };
            data.ranges
                .len()
                .saturating_mul(rule_per_range.saturating_add(ticks_per_range))
        }
        crate::ir::ErrorMarkKind::ErrorBand => {
            let group_count = data
                .ranges
                .iter()
                .map(|range| (range.series_index, range.detail.as_deref()))
                .collect::<std::collections::HashSet<_>>()
                .len();
            let band_per_group = if data.style.band.visible && data.style.band.stroke.is_some() {
                data.style.band.stroke_dash.len()
            } else {
                0
            };
            let borders_per_group = if data.style.borders.visible {
                data.style.borders.stroke_dash.len().saturating_mul(2)
            } else {
                0
            };
            group_count.saturating_mul(band_per_group.saturating_add(borders_per_group))
        }
    }
}

fn vega_rule_stroke_dash_expansion(data: &crate::ir::VegaRuleData) -> usize {
    data.stroke_dash.len().saturating_mul(data.segments.len())
}

/// Scene primitives emitted per error-mark range, given which parts are visible.
fn error_mark_primitives_per_range(data: &crate::ir::ErrorMarkData) -> usize {
    match data.kind {
        crate::ir::ErrorMarkKind::ErrorBar => usize::from(data.style.rule.visible).saturating_add(
            // An outline is a second piece of a tick.
            usize::from(data.style.ticks.visible)
                .saturating_mul(2 + 2 * usize::from(data.style.ticks.stroke.is_some())),
        ),
        // Fill, optional band outline, and two border paths (FCHART-45).
        crate::ir::ErrorMarkKind::ErrorBand => {
            let band = if data.style.band.visible {
                1 + usize::from(data.style.band.stroke.is_some())
            } else {
                0
            };
            let borders = if data.style.borders.visible { 2 } else { 0 };
            band + borders
        }
    }
}

/// Total Scene primitives an error mark emits; shared by leaf and composition checks.
fn error_mark_primitive_count(data: &crate::ir::ErrorMarkData) -> usize {
    data.ranges
        .len()
        .saturating_mul(error_mark_primitives_per_range(data))
}

/// Validate normalized error-mark ranges and their worst-case Scene primitive count.
pub(crate) fn validate_error_mark(spec: &ChartSpec, primitive_limit: usize) -> Result<(), String> {
    let ChartKind::ErrorMark(data) = &spec.kind else {
        return Ok(());
    };
    if data.ranges.is_empty() {
        return Err("error mark must contain at least one range".to_string());
    }
    if !data.style.opacity.is_finite() || !(0.0..=1.0).contains(&data.style.opacity) {
        return Err("error mark opacity must be finite and within 0..=1".to_string());
    }
    if !data.style.tension.is_finite() || !(0.0..=1.0).contains(&data.style.tension) {
        return Err("error mark tension must be finite and within 0..=1".to_string());
    }

    let mut per_series = vec![0usize; spec.series.len()];
    let measured_axis = if data.orient == crate::ir::ErrorMarkOrient::Vertical {
        &spec.y_axis
    } else {
        &spec.x_axis
    };
    let independent_axis = if data.orient == crate::ir::ErrorMarkOrient::Vertical {
        &spec.x_axis
    } else {
        &spec.y_axis
    };
    let mut series_cursors = vec![0usize; spec.series.len()];
    let mut position_kind = None;
    for (index, range) in data.ranges.iter().enumerate() {
        if range.series_index >= spec.series.len() {
            return Err(format!(
                "error mark range {index} references missing series {}",
                range.series_index
            ));
        }
        per_series[range.series_index] = per_series[range.series_index].saturating_add(1);
        let cursor = &mut series_cursors[range.series_index];
        if spec.series[range.series_index]
            .values
            .get(*cursor)
            .is_none_or(|value| *value != range.center)
        {
            return Err(format!(
                "error mark range {index} center does not align with series {}",
                range.series_index
            ));
        }
        *cursor = cursor.saturating_add(1);
        let current_position_kind = match range.position {
            crate::ir::ErrorPosition::FullAxis => 0,
            crate::ir::ErrorPosition::Category(_) => 1,
            crate::ir::ErrorPosition::Quantitative(_) => 2,
            crate::ir::ErrorPosition::Temporal(_) => 3,
        };
        if position_kind.is_some_and(|kind| kind != current_position_kind) {
            return Err(
                "error mark ranges must use one consistent independent position type".into(),
            );
        }
        position_kind = Some(current_position_kind);
        // A band's boundaries may cross (Vega-Lite range areas keep y / y2 as given), so
        // only error bars require `lower <= upper`.
        let (low, high) = if data.kind == crate::ir::ErrorMarkKind::ErrorBand {
            (range.lower.min(range.upper), range.lower.max(range.upper))
        } else {
            (range.lower, range.upper)
        };
        if !range.center.is_finite()
            || !range.lower.is_finite()
            || !range.upper.is_finite()
            || low > high
            || range.center < low
            || range.center > high
        {
            return Err(format!(
                "error mark range {index} must have finite ordered endpoints containing its center"
            ));
        }
        match range.position {
            crate::ir::ErrorPosition::FullAxis => {}
            crate::ir::ErrorPosition::Category(category)
                if category < spec.categories.len()
                    && !crate::layout::common::is_temporal_scale(independent_axis) => {}
            crate::ir::ErrorPosition::Category(category) => {
                return Err(format!(
                    "error mark range {index} category index {category} is outside the category domain"
                ));
            }
            crate::ir::ErrorPosition::Quantitative(value)
                if value.is_finite()
                    && !crate::layout::common::is_temporal_scale(independent_axis) => {}
            crate::ir::ErrorPosition::Quantitative(_) => {
                return Err(format!(
                    "error mark range {index} has a non-finite position"
                ));
            }
            crate::ir::ErrorPosition::Temporal(value)
                if (value as f64).abs() <= 8.64e15
                    && crate::layout::common::is_temporal_scale(independent_axis) => {}
            crate::ir::ErrorPosition::Temporal(_) => {
                return Err(format!(
                    "error mark range {index} has an unsupported timestamp"
                ));
            }
        }
        if measured_axis.scale_kind == crate::ir::ScaleKind::Logarithmic
            && (range.lower <= 0.0 || range.upper <= 0.0)
        {
            return Err(format!(
                "error mark range {index} has non-positive endpoints on a logarithmic measured axis"
            ));
        }
        if independent_axis.scale_kind == crate::ir::ScaleKind::Logarithmic
            && matches!(range.position, crate::ir::ErrorPosition::Quantitative(value) if value <= 0.0)
        {
            return Err(format!(
                "error mark range {index} has a non-positive position on a logarithmic independent axis"
            ));
        }
    }
    for (index, (series, expected)) in spec.series.iter().zip(per_series).enumerate() {
        if series.values.len() != expected {
            return Err(format!(
                "error mark series {index} has {} centers for {expected} ranges",
                series.values.len()
            ));
        }
        if series.values.iter().any(|value| !value.is_finite()) {
            return Err(format!(
                "error mark series {index} contains a non-finite center"
            ));
        }
    }
    for (name, style) in [
        ("rule", &data.style.rule),
        ("ticks", &data.style.ticks),
        ("band", &data.style.band),
        ("borders", &data.style.borders),
    ] {
        if [style.stroke_width, style.size, style.thickness]
            .into_iter()
            .flatten()
            .any(|value| !value.is_finite() || value < 0.0)
        {
            return Err(format!(
                "error mark {name} dimensions must be finite and nonnegative"
            ));
        }
        if style
            .opacity
            .is_some_and(|opacity| !opacity.is_finite() || !(0.0..=1.0).contains(&opacity))
        {
            return Err(format!("error mark {name}.opacity must be within 0..=1"));
        }
        validate_vega_stroke_dash_pattern("error mark", name, &style.stroke_dash)?;
        for color in [style.fill, style.stroke].into_iter().flatten() {
            if !color.a.is_finite() || !(0.0..=1.0).contains(&color.a) {
                return Err(format!(
                    "error mark {name} color alpha must be within 0..=1"
                ));
            }
        }
    }
    for series in &spec.series {
        for color in series.fill.iter().chain(&series.stroke) {
            if !color.a.is_finite() || !(0.0..=1.0).contains(&color.a) {
                return Err("error mark series color alpha must be within 0..=1".to_string());
            }
        }
    }
    let dash_expansion_elements = error_mark_stroke_dash_expansion(data);
    validate_stroke_dash_expansion("error mark", dash_expansion_elements)?;

    let per_range = error_mark_primitives_per_range(data);
    let generated = error_mark_primitive_count(data);
    if generated > primitive_limit {
        return Err(format!(
            "error mark requires up to {generated} primitives, exceeding limit {primitive_limit}"
        ));
    }
    if data.kind == crate::ir::ErrorMarkKind::ErrorBand && per_range > 0 {
        // Curved interpolations sample each segment several times, and every emitted path
        // (fill polygon = both boundaries, outline, two borders) repeats those vertices.
        // Bound the serialized vertices rather than only the Scene element count (FCHART-17).
        use crate::ir::ErrorBandInterpolation as I;
        let samples_per_range = match data.style.interpolation {
            I::Linear | I::LinearClosed => 1,
            I::Step | I::StepBefore | I::StepAfter => 3,
            _ => 9,
        };
        // The fill polygon and its outline each hold both boundaries; borders hold one each.
        let boundary_copies = if data.style.band.visible {
            2 + 2 * usize::from(data.style.band.stroke.is_some())
        } else {
            0
        } + if data.style.borders.visible { 2 } else { 0 };
        // A band without an independent axis expands its single range to both axis ends,
        // so each FullAxis range feeds two boundary points into interpolation.
        let boundary_points = data.ranges.iter().fold(0usize, |total, range| {
            let points = if matches!(range.position, crate::ir::ErrorPosition::FullAxis) {
                2
            } else {
                1
            };
            total.saturating_add(points)
        });
        let vertices = boundary_points
            .saturating_mul(samples_per_range)
            .saturating_mul(boundary_copies);
        let vertex_limit = primitive_limit.saturating_mul(4);
        if vertices > vertex_limit {
            return Err(format!(
                "errorband path vertices {vertices} exceed limit {vertex_limit}; reduce ranges or use linear interpolation"
            ));
        }
    }
    Ok(())
}

/// Validate dedicated Vega-Lite boxplot summaries, styles, and Scene primitive bounds.
pub(crate) fn validate_vega_boxplot(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let ChartKind::VegaBoxPlot(data) = &spec.kind else {
        return Ok(());
    };
    if data.groups.is_empty() {
        return Err("Vega-Lite boxplot must contain at least one group".into());
    }
    if data.groups.len() > limits.max_series {
        return Err(format!(
            "Vega-Lite boxplot group count {} exceeds max_series limit {}",
            data.groups.len(),
            limits.max_series
        ));
    }
    if data.categories.len() > limits.max_categories {
        return Err(format!(
            "Vega-Lite boxplot category count {} exceeds max_categories limit {}",
            data.categories.len(),
            limits.max_categories
        ));
    }
    if data.has_category == data.categories.is_empty() {
        return Err("Vega-Lite boxplot category metadata is inconsistent".into());
    }
    if let crate::ir::VegaBoxPlotExtent::Tukey { coefficient } = data.extent
        && (!coefficient.is_finite() || coefficient < 0.0)
    {
        return Err("Vega-Lite boxplot Tukey coefficient must be finite and nonnegative".into());
    }
    for (name, style) in [
        ("box", &data.style.box_part),
        ("median", &data.style.median_part),
        ("outliers", &data.style.outliers_part),
        ("rule", &data.style.rule_part),
        ("ticks", &data.style.ticks_part),
    ] {
        if [Some(style.stroke_width), style.size]
            .into_iter()
            .flatten()
            .any(|value| !value.is_finite() || value < 0.0)
        {
            return Err(format!(
                "Vega-Lite boxplot {name} dimensions must be finite and nonnegative"
            ));
        }
        if !(0.0..=1.0).contains(&style.opacity) {
            return Err(format!(
                "Vega-Lite boxplot {name}.opacity must be within 0..=1"
            ));
        }
        validate_vega_stroke_dash_pattern("Vega-Lite boxplot", name, &style.stroke_dash)?;
        for color in [style.fill, style.stroke].into_iter().flatten() {
            if !color.a.is_finite() || !(0.0..=1.0).contains(&color.a) {
                return Err(format!(
                    "Vega-Lite boxplot {name} color alpha must be within 0..=1"
                ));
            }
        }
    }

    let mut points = 0usize;
    let mut primitives = 0usize;
    for (index, group) in data.groups.iter().enumerate() {
        points = points.saturating_add(group.point_count);
        if group.point_count == 0 || group.summary.outliers.len() > group.point_count {
            return Err(format!(
                "Vega-Lite boxplot group {index} has invalid point counts"
            ));
        }
        if group
            .category_index
            .is_some_and(|category| category >= data.categories.len())
            || (data.has_category != group.category_index.is_some())
        {
            return Err(format!(
                "Vega-Lite boxplot group {index} has an invalid category index"
            ));
        }
        if group
            .opacity
            .is_some_and(|opacity| !opacity.is_finite() || !(0.0..=1.0).contains(&opacity))
        {
            return Err(format!(
                "Vega-Lite boxplot group {index} opacity must be within 0..=1"
            ));
        }
        if group
            .size
            .is_some_and(|size| !size.is_finite() || size < 0.0)
        {
            return Err(format!(
                "Vega-Lite boxplot group {index} size must be finite and nonnegative"
            ));
        }
        if !group.color.a.is_finite() || !(0.0..=1.0).contains(&group.color.a) {
            return Err(format!(
                "Vega-Lite boxplot group {index} color alpha must be within 0..=1"
            ));
        }
        for label in [group.color_label.as_deref(), group.detail_label.as_deref()]
            .into_iter()
            .flatten()
        {
            if label.len() > limits.max_label_bytes {
                return Err(format!(
                    "Vega-Lite boxplot group {index} label length {} bytes exceeds limit {}",
                    label.len(),
                    limits.max_label_bytes
                ));
            }
        }
        let summary = &group.summary;
        if ![
            summary.q1,
            summary.median,
            summary.q3,
            summary.data_min,
            summary.data_max,
        ]
        .into_iter()
        .all(f64::is_finite)
            || summary.q1 > summary.median
            || summary.median > summary.q3
            || summary.data_min > summary.q1
            || summary.q3 > summary.data_max
        {
            return Err(format!(
                "Vega-Lite boxplot group {index} summary is invalid"
            ));
        }
        if summary
            .whisker_low
            .into_iter()
            .chain(summary.whisker_high)
            .any(|value| !value.is_finite() || value < summary.data_min || value > summary.data_max)
            || summary.whisker_low.is_some() != summary.whisker_high.is_some()
            || summary.outliers.iter().any(|value| {
                !value.is_finite() || *value < summary.data_min || *value > summary.data_max
            })
        {
            return Err(format!(
                "Vega-Lite boxplot group {index} endpoints are invalid"
            ));
        }
        primitives = primitives.saturating_add(vega_boxplot_group_primitive_count(data, group));
    }
    if points > limits.max_total_data_points {
        return Err(format!(
            "Vega-Lite boxplot point count {points} exceeds max_total_data_points limit {}",
            limits.max_total_data_points
        ));
    }
    if primitives > limits.max_categorical_primitives {
        return Err(format!(
            "Vega-Lite boxplot requires {primitives} primitives, exceeding max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    validate_stroke_dash_expansion(
        "Vega-Lite boxplot",
        vega_boxplot_stroke_dash_expansion(data),
    )?;
    Ok(())
}

/// Validate Vega-Lite rule coordinates and bound per-input Scene allocation.
pub(crate) fn validate_vega_rule(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let ChartKind::VegaRule(data) = &spec.kind else {
        return Ok(());
    };
    if data.segments.len() > limits.max_total_data_points {
        return Err(format!(
            "Vega-Lite rule point count {} exceeds max_total_data_points limit {}",
            data.segments.len(),
            limits.max_total_data_points
        ));
    }
    if data.segments.len() > limits.max_categorical_primitives {
        return Err(format!(
            "Vega-Lite rule primitive count {} exceeds max_categorical_primitives limit {}",
            data.segments.len(),
            limits.max_categorical_primitives
        ));
    }
    let category_count = data
        .x_categories
        .len()
        .saturating_add(data.y_categories.len());
    if category_count > limits.max_categories {
        return Err(format!(
            "Vega-Lite rule category count {category_count} exceeds max_categories limit {}",
            limits.max_categories
        ));
    }
    if !data.stroke_width.is_finite()
        || data.stroke_width < 0.0
        || data.stroke_width > limits.max_dimension_px
    {
        return Err(format!(
            "Vega-Lite rule stroke width must be finite and within [0, {}]",
            limits.max_dimension_px
        ));
    }
    if data.stroke_dash.len() > MAX_BORDER_DASH_ELEMENTS
        || data
            .stroke_dash
            .iter()
            .any(|dash| !dash.is_finite() || *dash < 0.0)
    {
        return Err(format!(
            "Vega-Lite rule strokeDash must contain at most {MAX_BORDER_DASH_ELEMENTS} finite non-negative numbers"
        ));
    }
    let dash_expansion_elements = vega_rule_stroke_dash_expansion(data);
    if dash_expansion_elements > MAX_RULE_DASH_EXPANSION_ELEMENTS {
        return Err(format!(
            "Vega-Lite rule strokeDash expansion {dash_expansion_elements} exceeds limit {MAX_RULE_DASH_EXPANSION_ELEMENTS}"
        ));
    }
    for (axis_name, categories) in [
        ("x", data.x_categories.as_slice()),
        ("y", data.y_categories.as_slice()),
    ] {
        for (index, label) in categories.iter().enumerate() {
            if label.len() > limits.max_label_bytes {
                return Err(format!(
                    "Vega-Lite rule {axis_name} category label length {} exceeds max_label_bytes limit {} at index {index}",
                    label.len(),
                    limits.max_label_bytes
                ));
            }
        }
    }
    for (index, segment) in data.segments.iter().enumerate() {
        for (axis_name, position, categories) in [
            ("x1", segment.x1, data.x_categories.as_slice()),
            ("y1", segment.y1, data.y_categories.as_slice()),
            ("x2", segment.x2, data.x_categories.as_slice()),
            ("y2", segment.y2, data.y_categories.as_slice()),
        ] {
            let valid = match position {
                crate::ir::VegaRulePosition::DomainStart
                | crate::ir::VegaRulePosition::FullAxisStart
                | crate::ir::VegaRulePosition::FullAxisCenter
                | crate::ir::VegaRulePosition::FullAxisEnd
                | crate::ir::VegaRulePosition::Baseline => true,
                crate::ir::VegaRulePosition::Category(category) => category < categories.len(),
                crate::ir::VegaRulePosition::Quantitative(value) => value.is_finite(),
                crate::ir::VegaRulePosition::Temporal(value) => {
                    (-8_640_000_000_000_000..=8_640_000_000_000_000).contains(&value)
                }
            };
            if !valid {
                return Err(format!(
                    "Vega-Lite rule segment {index} {axis_name} position is invalid"
                ));
            }
        }
        if !segment.color.a.is_finite() || !(0.0..=1.0).contains(&segment.color.a) {
            return Err(format!(
                "Vega-Lite rule segment {index} color alpha is invalid"
            ));
        }
    }
    Ok(())
}

/// Validate Vega-Lite tick positions and bound its per-record rectangle allocation.
pub(crate) fn validate_vega_tick(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let ChartKind::VegaTick(data) = &spec.kind else {
        return Ok(());
    };
    let marks = data.marks.len();
    if marks > limits.max_total_data_points {
        return Err(format!(
            "Vega-Lite tick point count {marks} exceeds max_total_data_points limit {}",
            limits.max_total_data_points
        ));
    }
    if marks > limits.max_categorical_primitives {
        return Err(format!(
            "Vega-Lite tick primitive count {marks} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    let category_count = data
        .x_categories
        .len()
        .saturating_add(data.y_categories.len());
    if category_count > limits.max_categories {
        return Err(format!(
            "Vega-Lite tick category count {category_count} exceeds max_categories limit {}",
            limits.max_categories
        ));
    }
    for (axis_name, categories) in [
        ("x", data.x_categories.as_slice()),
        ("y", data.y_categories.as_slice()),
    ] {
        for (index, label) in categories.iter().enumerate() {
            if label.len() > limits.max_label_bytes {
                return Err(format!(
                    "Vega-Lite tick {axis_name} category label length {} exceeds max_label_bytes limit {} at index {index}",
                    label.len(),
                    limits.max_label_bytes
                ));
            }
        }
    }
    if !data.thickness.is_finite()
        || data.thickness < 0.0
        || data.thickness > limits.max_dimension_px
    {
        return Err(format!(
            "Vega-Lite tick thickness must be finite and within [0, {}]",
            limits.max_dimension_px
        ));
    }

    for (index, mark) in data.marks.iter().enumerate() {
        for (axis_name, position, categories) in [
            ("x", mark.x, data.x_categories.as_slice()),
            ("y", mark.y, data.y_categories.as_slice()),
        ] {
            let valid = match position {
                crate::ir::VegaTickPosition::Center => true,
                crate::ir::VegaTickPosition::Fixed(place) => match place {
                    crate::ir::VegaFixedPosition::Pixels(pixels) => pixels.is_finite(),
                    _ => true,
                },
                crate::ir::VegaTickPosition::Category(category) => category < categories.len(),
                crate::ir::VegaTickPosition::Quantitative(value) => value.is_finite(),
                crate::ir::VegaTickPosition::Temporal(value) => {
                    (-8_640_000_000_000_000..=8_640_000_000_000_000).contains(&value)
                }
                crate::ir::VegaTickPosition::Bin(start, end) => {
                    start.is_finite() && end.is_finite()
                }
                crate::ir::VegaTickPosition::Unit(start, end) => {
                    let dates = -8_640_000_000_000_000..=8_640_000_000_000_000;
                    dates.contains(&start) && dates.contains(&end)
                }
            };
            if !valid {
                return Err(format!(
                    "Vega-Lite tick mark {index} {axis_name} position is invalid"
                ));
            }
        }
        let valid_size = match mark.size {
            crate::ir::VegaTickSize::Default => true,
            crate::ir::VegaTickSize::Pixels(value) => {
                value.is_finite() && (0.0..=limits.max_dimension_px).contains(&value)
            }
            crate::ir::VegaTickSize::Scaled(value) => {
                value.is_finite() && (0.0..=1.0).contains(&value)
            }
        };
        if !valid_size {
            return Err(format!("Vega-Lite tick mark {index} size is invalid"));
        }
        if !mark.fill.a.is_finite() || !(0.0..=1.0).contains(&mark.fill.a) {
            return Err(format!("Vega-Lite tick mark {index} alpha is invalid"));
        }
    }
    Ok(())
}

/// Validate Vega-Lite text marks before the Scene allocates one primitive per label.
/// Running totals of Vega-Lite arc labels, checked label by label while they are built.
#[derive(Default)]
pub(crate) struct ArcLabelBudget {
    labels: usize,
    text_bytes: usize,
    font_attribute_bytes: usize,
}

impl ArcLabelBudget {
    /// Count one more arc label against `limits`.
    pub(crate) fn check(
        &mut self,
        label: &crate::ir::VegaArcLabel,
        limits: &InputLimits,
    ) -> Result<(), String> {
        let index = self.labels;
        self.labels += 1;
        if self.labels > limits.max_categorical_primitives {
            return Err(format!(
                "Vega-Lite arc label count {} exceeds max_categorical_primitives limit {}",
                self.labels, limits.max_categorical_primitives
            ));
        }
        if label.text.len() > limits.max_label_bytes {
            return Err(format!(
                "Vega-Lite arc label length {} bytes exceeds max_label_bytes limit {} at label {index}",
                label.text.len(),
                limits.max_label_bytes
            ));
        }
        for (name, value) in [
            ("font", &label.font_family),
            ("fontWeight", &label.font_weight),
            ("fontStyle", &label.font_style),
        ] {
            if let Some(value) = value.as_deref()
                && value.len() > limits.max_label_bytes
            {
                return Err(format!(
                    "Vega-Lite arc label mark.{name} length {} bytes exceeds max_label_bytes limit {} at label {index}",
                    value.len(),
                    limits.max_label_bytes
                ));
            }
        }
        let font_family = label
            .font_family
            .as_deref()
            .unwrap_or(crate::font::DEFAULT_SVG_FONT_FAMILY);
        self.text_bytes = self.text_bytes.saturating_add(label.text.len());
        self.font_attribute_bytes = self
            .font_attribute_bytes
            .saturating_add(crate::svg::xml_escape_attr_len(font_family));
        let expanded = self.text_bytes.saturating_add(self.font_attribute_bytes);
        if expanded > limits.max_total_text_bytes {
            return Err(format!(
                "Vega-Lite arc label text and font-family SVG attribute bytes {expanded} exceed max_total_text_bytes limit {}",
                limits.max_total_text_bytes
            ));
        }
        let radius = match label.radius {
            crate::ir::VegaLabelRadius::Pixels(value)
            | crate::ir::VegaLabelRadius::Scaled(value) => value,
        };
        if ![label.angle, radius, label.radius_offset, label.dx, label.dy]
            .iter()
            .all(|value| value.is_finite())
        {
            return Err(format!(
                "Vega-Lite arc label {index} angle, radius and offsets must be finite"
            ));
        }
        if !label.size.is_finite() || label.size <= 0.0 || label.size > limits.max_dimension_px {
            return Err(format!(
                "Vega-Lite arc label {index} font size must be positive and at most {}",
                limits.max_dimension_px
            ));
        }
        if !label.fill.a.is_finite() || !(0.0..=1.0).contains(&label.fill.a) {
            return Err(format!(
                "Vega-Lite arc label {index} alpha must be within 0..=1"
            ));
        }
        Ok(())
    }
}

/// Check Vega-Lite arc (pie) labels against the text budgets.
pub(crate) fn validate_vega_arc_labels(
    spec: &ChartSpec,
    limits: &InputLimits,
) -> Result<(), String> {
    let ChartKind::Pie {
        vega: Some(geometry),
        ..
    } = &spec.kind
    else {
        return Ok(());
    };
    let slices = geometry.slices.len();
    if slices > limits.max_categorical_primitives {
        return Err(format!(
            "Vega-Lite arc slice count {slices} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    let mut budget = ArcLabelBudget::default();
    for label in &geometry.labels {
        budget.check(label, limits)?;
    }
    Ok(())
}

/// What one text mark expands to once drawn: its line count (one text element each), its
/// text bytes with an ellipsis per line under `limit`, and its font-family attribute bytes,
/// repeated on every line.
pub(crate) struct VegaTextMarkBudget {
    pub(crate) lines: usize,
    pub(crate) text_bytes: usize,
    pub(crate) font_attribute_bytes: usize,
}

pub(crate) fn vega_text_mark_budget(mark: &crate::ir::VegaTextMark) -> VegaTextMarkBudget {
    let lines = crate::layout::vega_text::line_count(&mark.text);
    let ellipsis_bytes = mark.limit.map_or(0, |_| {
        mark.ellipsis
            .as_deref()
            .unwrap_or(crate::layout::vega_text::DEFAULT_ELLIPSIS)
            .len()
    });
    let font_family = mark
        .font_family
        .as_deref()
        .unwrap_or(crate::font::DEFAULT_SVG_FONT_FAMILY);
    VegaTextMarkBudget {
        lines,
        text_bytes: mark
            .text
            .len()
            .saturating_add(ellipsis_bytes.saturating_mul(lines)),
        font_attribute_bytes: crate::svg::xml_escape_attr_len(font_family).saturating_mul(lines),
    }
}

pub(crate) fn validate_vega_text(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let ChartKind::VegaText(data) = &spec.kind else {
        return Ok(());
    };
    let points = data.marks.len();
    if points > limits.max_total_data_points {
        return Err(format!(
            "Vega-Lite text point count {points} exceeds max_total_data_points limit {}",
            limits.max_total_data_points
        ));
    }
    // Each line of a label is its own text element.
    let primitives = data.marks.iter().fold(0usize, |total, mark| {
        total.saturating_add(vega_text_mark_budget(mark).lines)
    });
    if primitives > limits.max_categorical_primitives {
        return Err(format!(
            "Vega-Lite text primitive count {primitives} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    let mut total_text_bytes = 0usize;
    let mut total_font_attribute_bytes = 0usize;
    for (index, mark) in data.marks.iter().enumerate() {
        if mark.text.len() > limits.max_label_bytes {
            return Err(format!(
                "Vega-Lite text label length {} bytes exceeds max_label_bytes limit {} at mark {index}",
                mark.text.len(),
                limits.max_label_bytes
            ));
        }
        if let Some(font_family) = mark.font_family.as_deref()
            && font_family.len() > limits.max_label_bytes
        {
            return Err(format!(
                "Vega-Lite text mark.font length {} bytes exceeds max_label_bytes limit {} at mark {index}",
                font_family.len(),
                limits.max_label_bytes
            ));
        }
        if let Some(ellipsis) = mark.ellipsis.as_deref()
            && ellipsis.len() > limits.max_label_bytes
        {
            return Err(format!(
                "Vega-Lite text mark.ellipsis length {} bytes exceeds max_label_bytes limit {} at mark {index}",
                ellipsis.len(),
                limits.max_label_bytes
            ));
        }
        // Under `limit` every line may end in the ellipsis.
        let budget = vega_text_mark_budget(mark);
        total_font_attribute_bytes =
            total_font_attribute_bytes.saturating_add(budget.font_attribute_bytes);
        total_text_bytes = total_text_bytes.saturating_add(budget.text_bytes);
        // Following lines sit `line_height` apart. Layout adds the last line's offset and
        // `dx` / `dy` to a canvas position, so that sum must stay finite too.
        let last_line_offset = mark.line_height * budget.lines.saturating_sub(1) as f64;
        // Charts measured without an image limit have an infinite one.
        let canvas = Some(limits.max_dimension_px).filter(|side| side.is_finite());
        let furthest =
            canvas.unwrap_or_default() + last_line_offset.abs() + mark.dx.abs().max(mark.dy.abs());
        if !mark.line_height.is_finite() || !furthest.is_finite() {
            return Err(format!(
                "Vega-Lite text mark {index} line height must keep line offsets finite"
            ));
        }
        if total_text_bytes > limits.max_total_text_bytes {
            return Err(format!(
                "Vega-Lite text label bytes {total_text_bytes} exceeds max_total_text_bytes limit {}",
                limits.max_total_text_bytes
            ));
        }
        if !mark.point.x.is_finite() || !mark.point.y.is_finite() {
            return Err(format!(
                "Vega-Lite text mark {index} position must be finite"
            ));
        }
        if !mark.size.is_finite() || mark.size <= 0.0 || mark.size > limits.max_dimension_px {
            return Err(format!(
                "Vega-Lite text mark {index} font size must be positive and at most {}",
                limits.max_dimension_px
            ));
        }
        if !mark.dx.is_finite()
            || !mark.dy.is_finite()
            || mark.angle.is_some_and(|value| !value.is_finite())
        {
            return Err(format!(
                "Vega-Lite text mark {index} offsets and angle must be finite"
            ));
        }
        if !mark.fill.a.is_finite() || !(0.0..=1.0).contains(&mark.fill.a) {
            return Err(format!(
                "Vega-Lite text mark {index} alpha must be within 0..=1"
            ));
        }
    }
    let expanded_text_bytes = total_text_bytes.saturating_add(total_font_attribute_bytes);
    if expanded_text_bytes > limits.max_total_text_bytes {
        return Err(format!(
            "Vega-Lite text labels and font-family SVG attribute bytes {expanded_text_bytes} exceeds max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

pub(crate) fn vega_boxplot_primitive_count(data: &crate::ir::VegaBoxPlotData) -> usize {
    data.groups.iter().fold(0usize, |total, group| {
        total.saturating_add(vega_boxplot_group_primitive_count(data, group))
    })
}

/// Outlines drawn around a boxplot rectangle: the box, the median, or one end tick.
fn vega_boxplot_outline_count(part: &crate::ir::VegaBoxPlotPartStyle) -> usize {
    usize::from(part.visible && part.stroke.is_some() && part.stroke_width > 0.0)
}

fn vega_boxplot_group_stroke_dash_expansion(
    data: &crate::ir::VegaBoxPlotData,
    group: &crate::ir::VegaBoxPlotGroup,
) -> usize {
    let style = &data.style;
    let has_whiskers = group.summary.whisker_low.is_some();
    let rule_line_count = if has_whiskers && style.rule_part.visible {
        2usize
    } else {
        0
    };
    let tick_line_count = if has_whiskers {
        2 * vega_boxplot_outline_count(&style.ticks_part)
    } else {
        0
    };
    let outlier_line_count =
        if style.outliers_part.visible && style.outliers_part.stroke_width > 0.0 {
            group.summary.outliers.len()
        } else {
            0
        };

    [
        (rule_line_count, &style.rule_part),
        (vega_boxplot_outline_count(&style.box_part), &style.box_part),
        (
            vega_boxplot_outline_count(&style.median_part),
            &style.median_part,
        ),
        (tick_line_count, &style.ticks_part),
        (outlier_line_count, &style.outliers_part),
    ]
    .into_iter()
    .fold(0usize, |total, (lines, part)| {
        total.saturating_add(lines.saturating_mul(part.stroke_dash.len()))
    })
}

fn vega_boxplot_stroke_dash_expansion(data: &crate::ir::VegaBoxPlotData) -> usize {
    data.groups.iter().fold(0usize, |total, group| {
        total.saturating_add(vega_boxplot_group_stroke_dash_expansion(data, group))
    })
}

fn vega_boxplot_group_primitive_count(
    data: &crate::ir::VegaBoxPlotData,
    group: &crate::ir::VegaBoxPlotGroup,
) -> usize {
    let style = &data.style;
    let rectangle = |part: &crate::ir::VegaBoxPlotPartStyle| {
        usize::from(part.visible) + vega_boxplot_outline_count(part)
    };
    let whiskers = if group.summary.whisker_low.is_some() {
        2 * usize::from(style.rule_part.visible) + 2 * rectangle(&style.ticks_part)
    } else {
        0
    };
    let outliers = if style.outliers_part.visible {
        let dashed =
            !style.outliers_part.stroke_dash.is_empty() && style.outliers_part.stroke_width > 0.0;
        group
            .summary
            .outliers
            .len()
            .saturating_mul(1 + usize::from(dashed))
    } else {
        0
    };
    (rectangle(&style.box_part) + rectangle(&style.median_part) + whiskers).saturating_add(outliers)
}

/// Keep a point scale's domain within the caller's category and label limits.
pub(crate) fn validate_point_labels(
    channel: &str,
    labels: &[String],
    limits: &InputLimits,
) -> Result<(), String> {
    if labels.len() > limits.max_categories {
        return Err(format!(
            "Vega-Lite {channel} point scale category count {} exceeds max_categories limit {}",
            labels.len(),
            limits.max_categories
        ));
    }
    if let Some((index, label)) = labels
        .iter()
        .enumerate()
        .find(|(_, label)| label.len() > limits.max_label_bytes)
    {
        return Err(format!(
            "Vega-Lite {channel} point scale category label length {} exceeds max_label_bytes limit {} at index {index}",
            label.len(),
            limits.max_label_bytes
        ));
    }
    Ok(())
}

fn validate_size(width: f64, height: f64, limits: &InputLimits) -> Result<(), String> {
    for (name, value) in [("width", width), ("height", height)] {
        if !value.is_finite() || value < limits.min_dimension_px || value > limits.max_dimension_px
        {
            return Err(format!(
                "{name} {value:.0} は有効範囲 [{:.0}–{:.0}] を外れています",
                limits.min_dimension_px, limits.max_dimension_px,
            ));
        }
    }
    Ok(())
}

/// Check the paths that visit a category more than once
/// ([`crate::ir::DatasetLineStyle::row_categories`]).
fn validate_path_rows(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let mut vertices = 0usize;
    for (index, series) in spec.series.iter().enumerate() {
        if let Some(style) = series.line_style.as_deref()
            && style.vega_path.is_some()
            && !style.path_groups.is_empty()
            && style.path_groups.len() != series.points.len()
        {
            return Err(format!(
                "series {index}: path groups do not match the points"
            ));
        }
        let Some(rows) = series.row_categories() else {
            continue;
        };
        if !matches!(spec.kind, ChartKind::Line { .. } | ChartKind::Trail)
            || series.area_fill.is_some()
        {
            return Err(format!(
                "series {index}: several values per category are only valid for unfilled line and trail charts"
            ));
        }
        if rows.len() != series.values.len() || rows.iter().any(|&row| row >= spec.categories.len())
        {
            return Err(format!(
                "series {index}: row categories do not match the values and the category domain"
            ));
        }
        let groups = series
            .line_style
            .as_deref()
            .map_or(&[][..], |style| style.path_groups.as_slice());
        if !groups.is_empty() && groups.len() != rows.len() {
            return Err(format!(
                "series {index}: path groups do not match the values"
            ));
        }
        vertices = vertices.saturating_add(rows.len());
    }
    if vertices > limits.max_categorical_primitives {
        return Err(format!(
            "path vertex count {vertices} exceeds max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    Ok(())
}

fn validate_spec_base(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    // --- 寸法 ---
    // A Chart.js chart that keeps its aspect ratio fits its canvas inside the requested
    // size (the container); the requested size must be valid too, not only the fitted one.
    if let Some(fit) = &spec.chartjs_canvas_fit {
        validate_size(fit.container_width, fit.container_height, limits)?;
    }
    validate_size(spec.width, spec.height, limits)?;

    validate_error_mark(spec, limits.max_categorical_primitives)?;
    validate_vega_boxplot(spec, limits)?;
    validate_vega_text(spec, limits)?;
    validate_vega_arc_labels(spec, limits)?;
    validate_vega_rule(spec, limits)?;
    validate_vega_tick(spec, limits)?;
    validate_vega_image(spec, limits)?;
    for (channel, axis) in [("x", &spec.x_axis), ("y", &spec.y_axis)] {
        validate_point_labels(channel, &axis.ticks.point_labels, limits)?;
    }

    // --- 系列数 ---
    // Hidden Chart.js datasets leave `series` but keep a legend entry each.
    let hidden = &spec.legend_options;
    let dataset_count = spec
        .series
        .len()
        .saturating_add(hidden.hidden_entries.len().max(hidden.hidden_dataset_count));
    if dataset_count > limits.max_series {
        return Err(format!(
            "系列数 {} が上限 {} を超えています",
            dataset_count, limits.max_series,
        ));
    }
    validate_marker_radii(spec)?;
    check_symbol_path_commands(symbol_path_commands(spec))?;
    validate_marker_raster_area(spec)?;
    validate_axis_styles(spec, limits)?;
    validate_value_axes(spec, limits)?;
    validate_index_axes(spec, limits)?;
    validate_legend_fonts(spec, limits)?;
    validate_tick_fonts(spec, limits)?;
    validate_radial_scale(spec, limits)?;
    validate_data_labels(spec, limits)?;
    validate_annotations(spec, limits)?;
    validate_series_color_lengths(spec, limits)?;
    validate_financial_series(spec, limits)?;
    for (index, series) in spec.series.iter().enumerate() {
        if series
            .line_style
            .as_ref()
            .is_some_and(|style| style.border_dash.len() > MAX_BORDER_DASH_ELEMENTS)
        {
            return Err(format!(
                "datasets[{index}].borderDash must contain at most {MAX_BORDER_DASH_ELEMENTS} numbers"
            ));
        }
    }

    // --- カテゴリ数 ---
    if spec.categories.len() > limits.max_categories {
        return Err(format!(
            "カテゴリ数 {} が上限 {} を超えています",
            spec.categories.len(),
            limits.max_categories,
        ));
    }

    validate_path_rows(spec, limits)?;

    if matches!(spec.kind, ChartKind::Trail) {
        for (series_index, series) in spec.series.iter().enumerate() {
            if series.values.len() != series.expected_values(spec.categories.len()) {
                return Err(format!(
                    "trail series {series_index} value count {} does not match domain count {}",
                    series.values.len(),
                    spec.categories.len()
                ));
            }
            let widths = series.trail_widths_slice();
            if series.trail_widths.is_none() {
                return Err(format!(
                    "trail widths are missing for series {series_index}"
                ));
            }
            if widths.len() != series.expected_values(spec.categories.len()) {
                return Err(format!(
                    "trail width count {} does not match domain count {} for series {series_index}",
                    widths.len(),
                    spec.categories.len()
                ));
            }
            if widths.iter().any(|width| width.is_infinite()) {
                return Err(format!(
                    "trail widths must be finite for series {series_index}"
                ));
            }
            // NaN marks a missing size, where the trail breaks.
            if widths
                .iter()
                .any(|width| !width.is_nan() && !(1.0..=4.0).contains(width))
            {
                return Err(format!(
                    "trail widths must be between 1 and 4 pixels for series {series_index}"
                ));
            }
        }
    } else {
        for (index, series) in spec.series.iter().enumerate() {
            let Some(widths) = &series.trail_widths else {
                continue;
            };
            let is_path = matches!(spec.kind, ChartKind::Scatter)
                && series
                    .line_style
                    .as_ref()
                    .is_some_and(|style| style.vega_path.is_some());
            if !is_path {
                return Err("trail widths are only valid for trail charts".to_string());
            }
            if widths.len() != series.points.len() {
                return Err(format!(
                    "series {index}: trail widths do not match the points"
                ));
            }
            // NaN marks a missing size, where the trail breaks.
            if widths
                .iter()
                .any(|width| !width.is_nan() && !(0.0..=MAX_TRAIL_WIDTH_PX).contains(width))
            {
                return Err(format!(
                    "series {index}: trail widths must be from 0 to {MAX_TRAIL_WIDTH_PX} pixels"
                ));
            }
        }
    }

    let x_is_temporal_scale = matches!(
        spec.x_axis.scale_kind,
        crate::ir::ScaleKind::Time | crate::ir::ScaleKind::Timeseries
    );
    let y_is_temporal_scale = matches!(
        spec.y_axis.scale_kind,
        crate::ir::ScaleKind::Time | crate::ir::ScaleKind::Timeseries
    );
    if x_is_temporal_scale != spec.x_axis.time.is_some() {
        return Err("temporal x scale configuration is inconsistent".to_string());
    }
    if y_is_temporal_scale != spec.y_axis.time.is_some() {
        return Err("temporal y scale configuration is inconsistent".to_string());
    }
    for (name, axis, temporal) in [
        ("x", &spec.x_axis, x_is_temporal_scale),
        ("y", &spec.y_axis, y_is_temporal_scale),
    ] {
        if !temporal {
            continue;
        }
        for (bound_name, value) in [
            ("min", axis.min),
            ("max", axis.max),
            ("suggestedMin", axis.suggested_min),
            ("suggestedMax", axis.suggested_max),
        ] {
            if value.is_some_and(|value| !value.is_finite() || value.abs() > 8.64e15) {
                return Err(format!(
                    "temporal {name} axis {bound_name} is outside the supported date range"
                ));
            }
        }
    }
    // With several value scales Chart.js stacks per scale, so only datasets drawn on the
    // temporal primary scale decide.
    let primary_stacks = || {
        spec.series
            .iter()
            .any(|series| series.value_axis == 0 && spec.series_value_stacked(series))
    };
    let temporal_value_stacked = match spec.kind {
        ChartKind::Bar {
            horizontal: true,
            value_stacked: true,
            ..
        } => x_is_temporal_scale,
        ChartKind::Bar {
            horizontal: false,
            value_stacked: true,
            ..
        } => y_is_temporal_scale && primary_stacks(),
        ChartKind::Mixed {
            horizontal: true,
            value_stacked: true,
            ..
        } => x_is_temporal_scale,
        ChartKind::Line { stacked: true, .. }
        | ChartKind::Mixed {
            horizontal: false,
            value_stacked: true,
            ..
        } => y_is_temporal_scale && primary_stacks(),
        _ => false,
    };
    if temporal_value_stacked {
        return Err("temporal value axes cannot be value-stacked".to_string());
    }

    if let XPositions::Temporal { unix_millis } = &spec.x_positions {
        if !matches!(
            spec.kind,
            ChartKind::ErrorMark(_) | ChartKind::VegaRule(_) | ChartKind::VegaTick(_)
        ) && unix_millis.len() != spec.categories.len()
        {
            return Err(format!(
                "temporal x position count {} does not match category count {}",
                unix_millis.len(),
                spec.categories.len()
            ));
        }
        if !matches!(
            spec.kind,
            ChartKind::ErrorMark(_) | ChartKind::VegaRule(_) | ChartKind::VegaTick(_)
        ) && spec
            .series
            .iter()
            .any(|series| series.values.len() != series.expected_values(unix_millis.len()))
        {
            return Err("temporal x position count does not match every line series".to_string());
        }
        if !matches!(
            spec.kind,
            ChartKind::ErrorMark(_) | ChartKind::VegaRule(_) | ChartKind::VegaTick(_)
        ) && !x_is_temporal_scale
            && unix_millis.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return Err("temporal x positions must be strictly increasing".to_string());
        }
        let allowed = matches!(
            spec.kind,
            ChartKind::Line { .. }
                | ChartKind::Trail
                | ChartKind::Mixed {
                    horizontal: false,
                    ..
                }
        ) || matches!(spec.kind, ChartKind::VegaRule(_) | ChartKind::VegaTick(_))
            || matches!(
                spec.kind,
                ChartKind::Bar {
                    horizontal: false,
                    ..
                }
            )
            || matches!(spec.kind, ChartKind::ErrorMark(_));
        if !allowed {
            return Err(
                "temporal x positions are only supported on Cartesian index axes".to_string(),
            );
        }
    }
    if let XPositions::Linear { values } = &spec.x_positions {
        if !matches!(spec.kind, ChartKind::Line { .. } | ChartKind::Trail) {
            return Err("linear x positions are only supported on lines and trails".to_string());
        }
        if values.len() != spec.categories.len()
            || spec
                .series
                .iter()
                .any(|series| series.values.len() != series.expected_values(values.len()))
        {
            return Err("linear x position count does not match the categories".to_string());
        }
        if values.iter().any(|value| !value.is_finite())
            || !(values.windows(2).all(|pair| pair[0] < pair[1])
                || values.windows(2).all(|pair| pair[0] > pair[1]))
        {
            return Err("linear x positions must be finite and in strict order".to_string());
        }
    }
    if matches!(spec.y_positions, XPositions::Linear { .. }) {
        return Err("linear y positions are not supported".to_string());
    }
    if let XPositions::Temporal { unix_millis } = &spec.y_positions {
        if !matches!(
            spec.kind,
            ChartKind::ErrorMark(_) | ChartKind::VegaRule(_) | ChartKind::VegaTick(_)
        ) && unix_millis.len() != spec.categories.len()
        {
            return Err(format!(
                "temporal y position count {} does not match category count {}",
                unix_millis.len(),
                spec.categories.len()
            ));
        }
        if !matches!(
            spec.kind,
            ChartKind::ErrorMark(_) | ChartKind::VegaRule(_) | ChartKind::VegaTick(_)
        ) && spec
            .series
            .iter()
            .any(|series| series.values.len() != unix_millis.len())
        {
            return Err("temporal y position count does not match every bar series".to_string());
        }
        if (!y_is_temporal_scale
            || !matches!(
                spec.kind,
                ChartKind::Bar {
                    horizontal: true,
                    ..
                } | ChartKind::Mixed {
                    horizontal: true,
                    ..
                }
            ))
            && !matches!(
                spec.kind,
                ChartKind::ErrorMark(_) | ChartKind::VegaRule(_) | ChartKind::VegaTick(_)
            )
        {
            return Err(
                "temporal y positions are only supported on horizontal bar index axes".to_string(),
            );
        }
    }

    // --- series × categories の積(bar/line チャートのプリミティブ数) ---
    // MAX_SERIES と MAX_CATEGORIES を独立に設定すると積が膨大になるため、
    // 積を直接バウンドする。例: 1,000 series × 100,000 categories = 1億要素。
    let categorical_primitives = spec.series.len().saturating_mul(spec.categories.len());
    if categorical_primitives > limits.max_categorical_primitives {
        return Err(format!(
            "系列数 {} × カテゴリ数 {} = {} が上限 {} を超えています",
            spec.series.len(),
            spec.categories.len(),
            categorical_primitives,
            limits.max_categorical_primitives,
        ));
    }

    // violin は非空 group ごとに body/median/mean の最大 3 primitives を生成する。
    if matches!(spec.kind, crate::ir::ChartKind::Violin { .. }) {
        const PRIMS_PER_VIOLIN: usize = 3;
        let groups = violin_nonempty_group_count(spec);
        let violin_primitives = groups.saturating_mul(PRIMS_PER_VIOLIN);
        if violin_primitives > limits.max_categorical_primitives {
            return Err(format!(
                "violin groups {groups} require {violin_primitives} primitives, exceeding limit {}",
                limits.max_categorical_primitives,
            ));
        }
    }

    // --- progress バー数(プリミティブ数) ---
    // progress は series[0].values の各要素が 1 本のバーになり、バーごとに
    // トラック・前景・バー名・%ラベルで最大 4 プリミティブを生む。カテゴリ(labels)が
    // 空だと series×categories=0 で categorical 上限を素通りするため、バー数 ×
    // バーあたり最大プリミティブ数を categorical 上限で個別に検証する。
    if matches!(spec.kind, crate::ir::ChartKind::Progress) {
        const PRIMS_PER_BAR: usize = 4; // トラック + 前景 + バー名 + %ラベル(最大)
        let bars = spec.series.first().map(|s| s.values.len()).unwrap_or(0);
        let progress_primitives = bars.saturating_mul(PRIMS_PER_BAR);
        if progress_primitives > limits.max_categorical_primitives {
            return Err(format!(
                "progress バー数 {} (プリミティブ {}) が上限 {} を超えています",
                bars, progress_primitives, limits.max_categorical_primitives,
            ));
        }
    }

    // --- boxplot プリミティブ数 ---
    // 1 ボックスあたり fill rect + 中央値 + 枠 path + ヒゲ×4 + 平均点 = 8 プリミティブと、
    // 外れ値 1 個につき 1 プリミティブ。
    if matches!(spec.kind, crate::ir::ChartKind::BoxPlot) {
        const PRIMS_PER_BOX: usize = 8;
        let drawable = spec
            .series
            .iter()
            .flat_map(|s| s.box_points.iter())
            .filter(|p| p.is_drawable());
        let (boxes, outliers) = drawable.fold((0usize, 0usize), |(boxes, outliers), p| {
            (boxes + 1, outliers.saturating_add(p.outliers.len()))
        });
        let boxplot_primitives = boxes.saturating_mul(PRIMS_PER_BOX).saturating_add(outliers);
        if boxplot_primitives > limits.max_categorical_primitives {
            return Err(format!(
                "boxplot ボックス数 {} (プリミティブ {}) が上限 {} を超えています",
                boxes, boxplot_primitives, limits.max_categorical_primitives,
            ));
        }
    }

    // --- VegaRect ラベル・グリッドセル数 ---
    // VegaRect のラベルは spec.categories/spec.series を経由せず ChartKind に直接
    // 保持されるため、既存の max_label_bytes 検証(全カテゴリ・全系列名を走査)を
    // すり抜ける。加えて layout/build_rect は x_labels.len() × y_labels.len() の
    // dense grid を確保するため、sparse rect input(distinct ラベルは膨大だが
    // 観測ペアは少数)でも積が primitive 上限を超えうる。ここで両者を明示的に押さえる。
    if let crate::ir::ChartKind::VegaRect {
        x_labels,
        y_labels,
        cells,
    } = &spec.kind
    {
        for label in x_labels.iter().chain(y_labels.iter()) {
            if label.len() > limits.max_label_bytes {
                return Err(format!(
                    "VegaRect のラベル長 {} バイトが上限 {} を超えています",
                    label.len(),
                    limits.max_label_bytes,
                ));
            }
        }
        // rect ラベル数を bar/line 系と同じく max_categories で個別に押さえる。
        // (spec.categories は空なので既存ループはバイパスされる。) 1M × 1 のような
        // 非対称グリッドが primitive cap 単独では通過してしまうケースを塞ぐ。
        if x_labels.len() > limits.max_categories {
            return Err(format!(
                "VegaRect の x_labels 数 {} が max_categories 上限 {} を超えています",
                x_labels.len(),
                limits.max_categories,
            ));
        }
        if y_labels.len() > limits.max_categories {
            return Err(format!(
                "VegaRect の y_labels 数 {} が max_categories 上限 {} を超えています",
                y_labels.len(),
                limits.max_categories,
            ));
        }
        // 直接 ChartSpec を組む callers (bindings 等) 向けに cells 形状を検証する。
        // フロントエンドは build_rect で shape を保証しているが、guard は external
        // callers を守る境界。renderer 側は debug_assert のみで release では黙って
        // ミスレンダーするため、ここで明示 Err にする。
        if cells.len() != y_labels.len() {
            return Err(format!(
                "VegaRect cells 行数 {} と y_labels 数 {} が不一致",
                cells.len(),
                y_labels.len(),
            ));
        }
        for (row_i, row) in cells.iter().enumerate() {
            if row.len() != x_labels.len() {
                return Err(format!(
                    "VegaRect cells 行 {} の列数 {} と x_labels 数 {} が不一致",
                    row_i,
                    row.len(),
                    x_labels.len(),
                ));
            }
        }
        let grid = x_labels.len().saturating_mul(y_labels.len());
        if grid > limits.max_categorical_primitives {
            return Err(format!(
                "VegaRect の grid セル数 {} (x_labels {} × y_labels {}) が上限 {} を超えています",
                grid,
                x_labels.len(),
                y_labels.len(),
                limits.max_categorical_primitives,
            ));
        }
    }

    // --- outlabeledPie バリデーション ---
    if let crate::ir::ChartKind::OutlabeledPie { ref outlabel, .. } = spec.kind {
        // Left/Right 凡例は未サポート（pie.rs と挙動を揃えるため明示エラー）。
        if matches!(
            spec.legend,
            crate::ir::LegendPos::Left | crate::ir::LegendPos::Right
        ) {
            return Err("outlabeledPie では Left/Right 凡例はサポートされていません".to_string());
        }

        // テンプレート文字列長の上限チェック。
        if outlabel.text.len() > limits.max_label_bytes {
            return Err(format!(
                "outlabel.text の長さ {} バイトが上限 {} を超えています",
                outlabel.text.len(),
                limits.max_label_bytes,
            ));
        }

        // プリミティブ数上限: スライスごとに Path + Polyline + Rect + Text×N。
        // ゼロ/非有限値は描画でスキップされるため、有効スライスのみカウントする。
        let n_lines = outlabel.text.split('\n').count().max(1);
        let prims_per_slice = 3 + n_lines;
        let slices = spec
            .series
            .first()
            .map(|s| {
                s.values
                    .iter()
                    .filter(|v| v.is_finite() && **v > 0.0)
                    .count()
            })
            .unwrap_or(0);
        let outlabeled_primitives = slices.saturating_mul(prims_per_slice);
        if outlabeled_primitives > limits.max_categorical_primitives {
            return Err(format!(
                "outlabeledPie: スライス数 {} × {} プリミティブ = {} が上限 {} を超えます",
                slices, prims_per_slice, outlabeled_primitives, limits.max_categorical_primitives,
            ));
        }

        // テンプレートはスライスごとに展開・計測・SVG へ保持されるため、単体の
        // outlabel.text がラベル上限内でも「スライス数 × 展開後テキスト量」が
        // 大きい入力は拒否する。カテゴリ名と値の実データを使って、レンダリングで
        // 生成されるテキスト量の保守的な上限を見積もる。
        let expanded_text_bytes = estimate_outlabel_expanded_bytes(spec, &outlabel.text);
        if expanded_text_bytes > limits.max_categorical_primitives {
            return Err(format!(
                "outlabeledPie: 展開後ラベル文字列 {} バイトが上限 {} を超えます",
                expanded_text_bytes, limits.max_categorical_primitives,
            ));
        }
    }

    // --- violin KDE の仕事量 ---
    if matches!(spec.kind, crate::ir::ChartKind::Violin { .. }) {
        let finite_samples = violin_finite_sample_count(spec);
        if violin_kde_work_exceeds(finite_samples, limits.max_total_data_points) {
            let work = finite_samples.saturating_mul(VIOLIN_DENSITY_POSITIONS);
            let maximum = limits
                .max_total_data_points
                .saturating_mul(VIOLIN_DENSITY_POSITIONS);
            return Err(format!(
                "violin KDE work estimate {work} exceeds limit {maximum}"
            ));
        }
    }

    // --- 全データ点数の合計(scatter/bubble 向け) ---
    // values と points の大きい方を各系列のコストとして合算する。
    // treemap ツリーをノード数・深さ・ラベル長で検証する。深さ上限により本検証と
    // draw_nodes の再帰スタックが有界になり、IR 直接構築や他フロントエンド経由でも DoS を防ぐ。
    let mut tree_points = 0usize;
    for s in &spec.series {
        tree_points += validate_tree(&s.tree, 0, limits)?;
    }

    // sankey のリンクもデータ点として合算する(各リンク=1 リボン)。これにより
    // グローバルな max_total_data_points 上限が sankey にも効く。
    let link_points: usize = spec.series.iter().map(|s| s.links.len()).sum();

    let series_points = spec.series.iter().fold(0usize, |total, series| {
        let points = series
            .values
            .len()
            .max(series.points.len())
            .max(series.box_points.len())
            .max(box_sample_slots(series))
            .max(violin_raw_sample_slots(series))
            .max(series.violin_samples.len());
        total.saturating_add(points)
    });
    let total_points = series_points
        .saturating_add(tree_points)
        .saturating_add(link_points);
    if total_points > limits.max_total_data_points {
        return Err(format!(
            "全系列のデータ点数合計 {} が上限 {} を超えています",
            total_points, limits.max_total_data_points,
        ));
    }

    // --- 文字列長 ---
    if let Some(title) = &spec.title
        && title.len() > limits.max_label_bytes
    {
        return Err(format!(
            "タイトルの長さ {} バイトが上限 {} を超えています",
            title.len(),
            limits.max_label_bytes,
        ));
    }
    validate_titles(
        spec.chartjs_title.as_ref(),
        spec.chartjs_subtitle.as_ref(),
        limits,
    )?;
    if let Some(title) = &spec.legend_title
        && title.len() > limits.max_label_bytes
    {
        return Err(format!(
            "legend title length {} bytes exceeds limit {}",
            title.len(),
            limits.max_label_bytes,
        ));
    }
    validate_vega_legends(&spec.legend_options.vega_legends, limits)?;
    for (axis, title) in [
        ("x", spec.x_axis.title.as_ref()),
        ("y", spec.y_axis.title.as_ref()),
    ] {
        if let Some(title) = title
            && title.text.len() > limits.max_label_bytes
        {
            return Err(format!(
                "{axis}-axis title length {} bytes exceeds limit {}",
                title.text.len(),
                limits.max_label_bytes,
            ));
        }
    }
    for cat in &spec.categories {
        if cat.len() > limits.max_label_bytes {
            return Err(format!(
                "カテゴリラベルの長さ {} バイトが上限 {} を超えています",
                cat.len(),
                limits.max_label_bytes,
            ));
        }
    }
    let series_names = spec.series.iter().map(|ser| ser.name.as_str()).chain(
        spec.legend_options
            .hidden_entries
            .iter()
            .map(|entry| entry.name.as_str()),
    );
    for name in series_names {
        if name.len() > limits.max_label_bytes {
            return Err(format!(
                "系列名の長さ {} バイトが上限 {} を超えています",
                name.len(),
                limits.max_label_bytes,
            ));
        }
    }

    // --- matrix の矩形 ---
    if let crate::ir::ChartKind::MatrixCells(cells) = &spec.kind {
        let matching = cells.len() == spec.series.len()
            && cells
                .iter()
                .zip(&spec.series)
                .all(|(cells, series)| cells.len() == series.points.len());
        if !matching {
            return Err("matrix: every point needs one cell".to_owned());
        }
        // The border lies inside the cell.
        if !cells.iter().flatten().all(|cell| {
            let [top, right, bottom, left] = cell.border;
            left + right <= cell.width && top + bottom <= cell.height
        }) {
            return Err("matrix: a cell's border is wider than the cell".to_owned());
        }
        let length = |value: &f64| (0.0..=DEFAULT_MAX_DIMENSION_PX).contains(value);
        if !cells.iter().flatten().all(|cell| {
            length(&cell.width)
                && length(&cell.height)
                && cell.border.iter().chain(&cell.radius).all(length)
        }) {
            return Err(format!(
                "matrix: width / height / borderWidth / borderRadius must be between 0 and {DEFAULT_MAX_DIMENSION_PX}"
            ));
        }
    }

    // --- wordcloud 単語数・ラベル長・パラメータ ---
    if let crate::ir::ChartKind::WordCloud { entries, layout } = &spec.kind {
        let crate::ir::WordCloudLayout {
            min_rotation,
            max_rotation,
            padding,
            seed,
            scaling_factor,
            ..
        } = layout;
        if entries.len() > MAX_WORDCLOUD_WORDS {
            return Err(format!(
                "wordcloud の単語数 {} が上限 {} を超えています",
                entries.len(),
                MAX_WORDCLOUD_WORDS,
            ));
        }
        if !padding.is_finite() || *padding < 0.0 {
            return Err(format!(
                "wordcloud: padding は 0 以上の有限値でなければなりません: {padding}"
            ));
        }
        if !min_rotation.is_finite() || !max_rotation.is_finite() {
            return Err("wordcloud: 回転角度は有限値でなければなりません".to_string());
        }
        if !seed.is_finite() {
            return Err("wordcloud: randomRotationSeed は有限値でなければなりません".to_string());
        }
        if !scaling_factor.is_finite() || *scaling_factor <= 0.0 {
            return Err(
                "wordcloud: autoGrow.scalingFactor は正の有限値でなければなりません".to_string(),
            );
        }
        for e in entries {
            if e.text.len() > MAX_WORDCLOUD_WORD_BYTES {
                return Err(format!(
                    "wordcloud: 単語が長すぎます ({}バイト > 上限 {}バイト)",
                    e.text.len(),
                    MAX_WORDCLOUD_WORD_BYTES,
                ));
            }
            if !e.size.is_finite() || e.size <= 0.0 {
                return Err(format!(
                    "wordcloud: 単語サイズは正の有限値でなければなりません: {}",
                    e.size
                ));
            }
        }
    }

    // --- sankey リンク数・ノード数・ノードラベル長 ---
    // リンク数はリボン(プリミティブ)数・パースコストを、ノード数はレイアウトの
    // 再帰深さ(process_from/process_to/get_all_keys_forward)を抑える。MAX_SANKEY_NODES の
    // 再帰スタック根拠は定数の doc コメント参照(treemap の深さ上限と同趣旨)。
    if let crate::ir::ChartKind::Sankey {
        labels, columns, ..
    } = &spec.kind
    {
        let links = spec.series.first().map(|s| s.links.len()).unwrap_or(0);
        if links > MAX_SANKEY_LINKS {
            return Err(format!(
                "sankey link count {} exceeds limit {}",
                links, MAX_SANKEY_LINKS,
            ));
        }
        // ユニークノード集合 + 各ノードキーのバイト長 + 全フロー合計を一度に走査する。
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut total_flow = 0.0_f64;
        if let Some(s) = spec.series.first() {
            for link in &s.links {
                for key in [link.from.as_str(), link.to.as_str()] {
                    if seen.insert(key) && key.len() > limits.max_label_bytes {
                        return Err(format!(
                            "sankey node label length {} bytes exceeds limit {}",
                            key.len(),
                            limits.max_label_bytes,
                        ));
                    }
                }
                total_flow += link.flow;
            }
        }
        if seen.len() > MAX_SANKEY_NODES {
            return Err(format!(
                "sankey node count {} exceeds limit {}",
                seen.len(),
                MAX_SANKEY_NODES,
            ));
        }
        // 個々の flow が有限でも、合算で全フロー合計が ∞ に overflow すると、layout の
        // 列内サイズ合計や max_y も ∞ になり py(inf)=0 で幾何が潰れる。逆に合計が有限なら、
        // 各列のサイズ合計 ≈ 合計(保存則)も max_y も有限で、padding も(node_padding は上限済み)
        // 有限に収まる。よって「合計が有限であること」だけを検証すればよい(per-node を包含)。
        if !total_flow.is_finite() {
            return Err(format!(
                "sankey total flow is non-finite (values too large): {total_flow}"
            ));
        }
        // labels 上書き値も描画される(幅測定 + SVG 出力)ため max_label_bytes で検証する。
        for (key, label) in labels {
            if label.len() > limits.max_label_bytes {
                return Err(format!(
                    "sankey label override ({}) length {} bytes exceeds limit {}",
                    key,
                    label.len(),
                    limits.max_label_bytes,
                ));
            }
        }
        // 手動 column の巨大値は max_x を膨張させ fix_top / calculate_y_using_priority の
        // `0..=max_x` ループを暴走させる(DoS)。参照ノードの column を MAX_SANKEY_NODES 未満に制限する。
        for (key, &col) in columns {
            if seen.contains(key.as_str()) && col >= MAX_SANKEY_NODES {
                return Err(format!(
                    "sankey manual column ({})={} must be below limit {}",
                    key, col, MAX_SANKEY_NODES,
                ));
            }
        }
    }

    if let ChartKind::GeoShape { data } = &spec.kind {
        let projection = &data.projection;
        let finite_pair = |pair: [f64; 2]| pair.iter().all(|value| value.is_finite());
        if projection.center.is_some_and(|center| !finite_pair(center))
            || projection
                .rotate
                .is_some_and(|rotate| rotate.iter().any(|value| !value.is_finite()))
            || projection
                .translate
                .is_some_and(|translate| !finite_pair(translate))
            || projection
                .parallels
                .is_some_and(|parallels| !finite_pair(parallels))
        {
            return Err("geoshape projection coordinates must be finite".to_string());
        }
        if projection
            .clip_angle
            .is_some_and(|angle| !angle.is_finite() || angle <= 0.0 || angle > 180.0)
        {
            return Err("geoshape clipAngle must be in (0, 180]".to_string());
        }
        if projection.clip_extent.is_some_and(|[[x0, y0], [x1, y1]]| {
            ![x0, y0, x1, y1].iter().all(|value| value.is_finite()) || x1 < x0 || y1 < y0
        }) {
            return Err("geoshape clipExtent must have finite ordered corners".to_string());
        }
        if projection
            .scale
            .is_some_and(|scale| !scale.is_finite() || scale <= 0.0)
        {
            return Err("geoshape projection scale must be finite and positive".to_string());
        }
        if projection
            .precision
            .is_some_and(|precision| !precision.is_finite() || precision < 0.0)
        {
            return Err("geoshape precision must be finite and non-negative".to_string());
        }
        if !projection.point_radius.is_finite()
            || projection.point_radius < 0.0
            || projection.point_radius > MAX_MARKER_RADIUS_PX
        {
            return Err(
                "geoshape pointRadius must be finite and no greater than 32768".to_string(),
            );
        }
        if !data.style.stroke_width.is_finite() || data.style.stroke_width < 0.0 {
            return Err("geoshape strokeWidth must be finite and non-negative".to_string());
        }
        if data.features.len() > limits.max_geo_features {
            return Err(format!(
                "geoshape feature count {} exceeds limit {}",
                data.features.len(),
                limits.max_geo_features,
            ));
        }
        let mut vertices = 0usize;
        let mut primitives = 0usize;
        for (feature_index, feature) in data.features.iter().enumerate() {
            let Some(geometry) = &feature.geometry else {
                continue;
            };
            let mut pending = vec![(geometry, 0usize)];
            while let Some((geometry, depth)) = pending.pop() {
                if matches!(geometry, crate::ir::GeoGeometry::GeometryCollection(_)) && depth >= 64
                {
                    return Err(format!(
                        "geoshape GeometryCollection nesting exceeds 64 at feature {feature_index}"
                    ));
                }
                let mut count_positions = |positions: &[[f64; 2]]| -> Result<(), String> {
                    for point in positions {
                        if !finite_pair(*point) {
                            return Err(format!(
                                "geoshape coordinate must be finite at feature {feature_index}"
                            ));
                        }
                    }
                    vertices = vertices.saturating_add(positions.len());
                    if vertices > limits.max_geo_vertices {
                        return Err(format!(
                            "geoshape coordinate vertex count {} exceeds limit {}",
                            vertices, limits.max_geo_vertices,
                        ));
                    }
                    Ok(())
                };
                let check_line = |line: &[[f64; 2]], name: &str| -> Result<(), String> {
                    if !line.is_empty() && line.len() < 2 {
                        return Err(format!(
                            "geoshape {name} requires at least two positions at feature {feature_index}"
                        ));
                    }
                    Ok(())
                };
                let check_ring = |ring: &[[f64; 2]]| -> Result<(), String> {
                    if ring.len() < 4 {
                        return Err(format!(
                            "geoshape polygon ring requires at least four positions at feature {feature_index}"
                        ));
                    }
                    if ring.first() != ring.last() {
                        return Err(format!(
                            "geoshape polygon ring must be closed at feature {feature_index}"
                        ));
                    }
                    Ok(())
                };
                let add_primitives =
                    |amount: usize, primitives: &mut usize| -> Result<(), String> {
                        *primitives = primitives.saturating_add(amount);
                        if *primitives > limits.max_geo_primitives {
                            return Err(format!(
                                "geoshape primitive count {} exceeds limit {}",
                                *primitives, limits.max_geo_primitives,
                            ));
                        }
                        Ok(())
                    };
                match geometry {
                    crate::ir::GeoGeometry::Point(point) => {
                        count_positions(std::slice::from_ref(point))?;
                        add_primitives(1, &mut primitives)?;
                    }
                    crate::ir::GeoGeometry::MultiPoint(points) => {
                        count_positions(points)?;
                        add_primitives(points.len(), &mut primitives)?;
                    }
                    crate::ir::GeoGeometry::LineString(points) => {
                        check_line(points, "LineString")?;
                        count_positions(points)?;
                        add_primitives(usize::from(!points.is_empty()), &mut primitives)?;
                    }
                    crate::ir::GeoGeometry::MultiLineString(lines) => {
                        for line in lines {
                            check_line(line, "MultiLineString")?;
                            count_positions(line)?;
                        }
                        add_primitives(lines.len(), &mut primitives)?;
                    }
                    crate::ir::GeoGeometry::Polygon(rings) => {
                        for ring in rings {
                            check_ring(ring)?;
                            count_positions(ring)?;
                        }
                        add_primitives(usize::from(!rings.is_empty()), &mut primitives)?;
                    }
                    crate::ir::GeoGeometry::MultiPolygon(polygons) => {
                        for polygon in polygons {
                            for ring in polygon {
                                check_ring(ring)?;
                                count_positions(ring)?;
                            }
                        }
                        add_primitives(polygons.len(), &mut primitives)?;
                    }
                    crate::ir::GeoGeometry::GeometryCollection(geometries) => {
                        if geometries.is_empty() {
                            add_primitives(1, &mut primitives)?;
                        }
                        pending.extend(geometries.iter().map(|geometry| (geometry, depth + 1)));
                    }
                }
            }
        }
    }

    Ok(())
}

/// Validate retained Vega-Lite image references before any backend builds a scene.
/// Escaped `href` bytes SVG serialization emits for one Vega-Lite image leaf (0 otherwise).
fn vega_image_href_bytes(spec: &ChartSpec) -> usize {
    let ChartKind::VegaImage(data) = &spec.kind else {
        return 0;
    };
    match &data.urls {
        crate::ir::VegaImageUrls::Constant(href) => {
            let images = spec.series.first().map_or(0, |series| series.points.len());
            crate::svg::xml_escape_attr_len(href).saturating_mul(images)
        }
        crate::ir::VegaImageUrls::PerPoint(hrefs) => hrefs.iter().fold(0usize, |total, href| {
            total.saturating_add(crate::svg::xml_escape_attr_len(href))
        }),
    }
}

pub(crate) fn validate_vega_image(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    if let ChartKind::VegaComposition(root) = &spec.kind {
        fn visit(
            node: &crate::ir::VegaCompositionNode,
            limits: &InputLimits,
        ) -> Result<(), String> {
            match node {
                crate::ir::VegaCompositionNode::Unit(leaf) => {
                    validate_vega_image(&leaf.spec, limits)
                        .map_err(|error| format!("{}: {error}", leaf.path))
                }
                crate::ir::VegaCompositionNode::Layer(layer) => {
                    for child in &layer.children {
                        visit(child, limits)?;
                    }
                    Ok(())
                }
                crate::ir::VegaCompositionNode::Concat(concat) => {
                    for child in &concat.children {
                        visit(child, limits)?;
                    }
                    Ok(())
                }
            }
        }
        return visit(root, limits);
    }
    let ChartKind::VegaImage(data) = &spec.kind else {
        return Ok(());
    };
    if spec.series.len() != 1 {
        return Err("Vega-Lite image references must align with one image series".into());
    }
    let points = &spec.series[0].points;
    if points.len() > limits.max_total_data_points
        || points.len() > limits.max_categorical_primitives
    {
        return Err(format!(
            "Vega-Lite image count {} exceeds the configured point or primitive limit",
            points.len()
        ));
    }
    if !data.width.is_finite()
        || data.width <= 0.0
        || data.width > 32_768.0
        || data.width > limits.max_dimension_px
        || !data.height.is_finite()
        || data.height <= 0.0
        || data.height > 32_768.0
        || data.height > limits.max_dimension_px
    {
        return Err("Vega-Lite image width and height must be finite positive dimensions".into());
    }
    if points
        .iter()
        .any(|point| !point.x.is_finite() || !point.y.is_finite())
    {
        return Err("Vega-Lite image positions must be finite".into());
    }
    match &data.urls {
        crate::ir::VegaImageUrls::Constant(href) => {
            crate::image_url::validate_image_url(href, limits.max_label_bytes)?;
        }
        crate::ir::VegaImageUrls::PerPoint(hrefs) => {
            if hrefs.len() != points.len() {
                return Err(
                    "Vega-Lite image references must align with the image point data".into(),
                );
            }
            for href in hrefs {
                crate::image_url::validate_image_url(href, limits.max_label_bytes)?;
            }
        }
    }
    // URLs are shared in memory, but SVG serializes one escaped `href` per image. Bound the
    // emitted bytes so one long constant URL cannot amplify into a huge document (FCHART-6).
    let emitted_href_bytes = vega_image_href_bytes(spec);
    if emitted_href_bytes > limits.max_total_text_bytes {
        return Err(format!(
            "Vega-Lite image href bytes {emitted_href_bytes} exceed max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

/// マーカー 1 個あたりのラスタ化コストは塗り面積(キャンバス面積で頭打ち)に比例する。
/// 巨大な `pointRadius` を多数の点に付けると PNG/WebP で全面 fill_path が点数分走るため、
/// 合計面積に上限を設ける(FCHART-22)。通常のチャート(100 万点 × 半径 3px で約 2.8e7)は
/// 十分下回る。
pub const MAX_MARKER_RASTER_AREA_PX: f64 = 1.0e9;

/// 既定マーカー半径(px)。layout 側の `MARKER_R` と揃える。
const DEFAULT_MARKER_RADIUS_PX: f64 = 3.0;
/// layout/scatter.rs の `DEFAULT_BUBBLE_R` と同じ bubble の既定半径。
const DEFAULT_BUBBLE_RADIUS_PX: f64 = 3.0;

/// Vega-Lite square の既定半辺長(px)。layout 側の `DEFAULT_SQUARE_HALF_SIDE` と揃える。
const DEFAULT_SQUARE_HALF_SIDE_PX: f64 = 2.738_612_787_525_830_6;

fn validate_marker_raster_area(spec: &ChartSpec) -> Result<(), String> {
    if let ChartKind::MatrixCells(cells) = &spec.kind {
        let total: f64 = cells
            .iter()
            .flatten()
            .map(|cell| {
                // The border is another shape over the same area. Radii are not limited,
                // so the corners' arcs reach up to the largest radius past each side.
                let shapes = if cell.stroke.is_some() { 2.0 } else { 1.0 };
                let reach = 2.0 * cell.radius.iter().fold(0.0_f64, |most, r| most.max(*r));
                shapes
                    * (cell.width + reach).min(spec.width)
                    * (cell.height + reach).min(spec.height)
            })
            .sum();
        if total > MAX_MARKER_RASTER_AREA_PX {
            return Err(format!(
                "total matrix cell area exceeds limit {MAX_MARKER_RASTER_AREA_PX:.0} px; reduce width, height or the number of data"
            ));
        }
    }
    check_marker_raster_area(marker_raster_area(spec))
}

fn check_marker_raster_area(total: f64) -> Result<(), String> {
    if total > MAX_MARKER_RASTER_AREA_PX {
        return Err(format!(
            "total marker area exceeds limit {MAX_MARKER_RASTER_AREA_PX:.0} px; reduce pointRadius, pointBorderWidth or the number of points"
        ));
    }
    Ok(())
}

/// マーカーを描く chart の合計マーカー塗り面積(各マーカーはキャンバス面積で頭打ち)。
/// 上限を超えた時点で打ち切って返す(呼び出し側は上限との比較だけに使う)。
fn marker_raster_area(spec: &ChartSpec) -> f64 {
    if !matches!(
        spec.kind,
        ChartKind::Line { .. }
            | ChartKind::Mixed { .. }
            | ChartKind::Radar
            | ChartKind::Scatter
            | ChartKind::Bubble
            | ChartKind::Square
    ) {
        return 0.0;
    }
    let canvas_area = (spec.width * spec.height).max(1.0);
    let marker_area = |radius: f64| {
        let radius = radius.max(0.0);
        (std::f64::consts::PI * radius * radius).min(canvas_area)
    };
    // Square の `point.r` は半辺長: 辺長 2r の正方形として面積を取る。
    let square_area = |half_side: f64| {
        let side = 2.0 * half_side.max(0.0);
        (side * side).min(canvas_area)
    };
    let is_square = matches!(spec.kind, ChartKind::Square);
    let mut total = 0.0f64;
    for series in &spec.series {
        // Bubble sizing is per dataset: a point chart may mix scatter and bubble datasets.
        let is_bubble = !is_square && crate::layout::scatter::is_bubble_series(&spec.kind, series);
        // Mixed の bar dataset はマーカーを描かない(`draw_bar_dataset`)ので数えない。
        if matches!(spec.kind, ChartKind::Mixed { .. }) && series.series_type == SeriesType::Bar {
            continue;
        }
        // `pointStyle: false` はマーカーを一切描かない(`dataset_point_marker`)。
        // ただし Square は layout が常に `Rect` で描くので、指定に関係なく数える。
        // `rect` / `rectRounded` は一辺 2r の正方形で描く(`dataset_point_marker`)ので、
        // 円ではなく 4r² で数える。Vega の cross / triangle も 2r 四方に収まるが円からは
        // はみ出すので同様に数える。他のスタイルは半径 r の円に収まる。
        // Chart.js markers (`chartjs_point_marker`) are all inscribed in the circle.
        let chartjs = series
            .line_style
            .as_ref()
            .is_some_and(|style| style.chartjs);
        // Chart.js `pointStyle` arrays give each marker its own shape.
        let style_at = |i: usize| {
            if is_square {
                None
            } else {
                series.marker_style_at(i)
            }
        };
        let hidden_at = |i: usize| style_at(i) == Some(crate::ir::DatasetPointStyle::Hidden);
        let rect_like_at = |i: usize| {
            !chartjs
                && matches!(
                    style_at(i),
                    Some(
                        crate::ir::DatasetPointStyle::Rect
                            | crate::ir::DatasetPointStyle::RectRounded
                            | crate::ir::DatasetPointStyle::VegaCross
                            | crate::ir::DatasetPointStyle::VegaTriangleUp
                            | crate::ir::DatasetPointStyle::VegaTriangleDown
                            | crate::ir::DatasetPointStyle::VegaTriangleLeft
                            | crate::ir::DatasetPointStyle::VegaTriangleRight
                    )
                )
        };
        // A Chart.js point outline straddles the marker edge, so each marker grows by half
        // of its own resolved `pointBorderWidth`.
        // So does a Vega-Lite symbol, whose outline is the series stroke.
        let vega_outline = if (is_square || is_bubble || matches!(spec.kind, ChartKind::Scatter))
            && series
                .line_style
                .as_ref()
                .is_none_or(|style| !style.chartjs)
        {
            series.stroke_width
        } else {
            0.0
        };
        let outline_at = |i: usize| {
            let width = series
                .line_style
                .as_ref()
                .filter(|style| !style.points.border_width.is_empty())
                .map_or(vega_outline, |_| series.marker_border_width_at(i));
            if width.is_finite() {
                width.max(0.0) / 2.0
            } else {
                0.0
            }
        };
        let radius_area = |i: usize, radius: f64, outline: f64| {
            // Zero-radius markers are not drawn at all, so their outline costs nothing.
            if radius.is_nan() || radius <= 0.0 {
                return 0.0;
            }
            if let Some(crate::ir::DatasetPointStyle::VegaPath(path)) = style_at(i) {
                square_area(radius * path.reach() + outline)
            } else if rect_like_at(i) {
                square_area(radius + outline)
            } else {
                marker_area(radius + outline)
            }
        };
        // A non-finite or negative bubble radius draws nothing, as in layout (`point_radius`).
        let bubble_radius = |radius: f64| {
            if radius.is_finite() && radius >= 0.0 {
                radius
            } else {
                0.0
            }
        };
        let default_area = |i: usize| {
            if is_square {
                square_area(DEFAULT_SQUARE_HALF_SIDE_PX + outline_at(i))
            } else if hidden_at(i) {
                0.0
            } else if is_bubble {
                radius_area(
                    i,
                    bubble_radius(
                        series
                            .marker_radius_at(i)
                            .unwrap_or(DEFAULT_BUBBLE_RADIUS_PX),
                    ),
                    outline_at(i),
                )
            } else {
                radius_area(
                    i,
                    series
                        .marker_radius_at(i)
                        .unwrap_or(DEFAULT_MARKER_RADIUS_PX),
                    outline_at(i),
                )
            }
        };
        // カテゴリ軸の値は layout が `0..categories.len()` だけ点にするので、それ以降は数えない。
        for (i, _) in series
            .values
            .iter()
            .take(series.expected_values(spec.categories.len()))
            .enumerate()
            .filter(|(_, value)| value.is_finite())
        {
            total += default_area(i);
        }
        // Mixed の line dataset は `values` だけを描き、`points` は参照しない(layout/mixed.rs)。
        // Its scatter / bubble datasets draw their points.
        if matches!(spec.kind, ChartKind::Mixed { .. })
            && !matches!(series.series_type, SeriesType::Scatter | SeriesType::Bubble)
        {
            continue;
        }
        for (i, point) in series
            .points
            .iter()
            .enumerate()
            .filter(|(_, point)| point.x.is_finite() && point.y.is_finite())
        {
            let area = match point.r {
                Some(_) if hidden_at(i) => 0.0,
                Some(radius) if is_bubble => radius_area(i, bubble_radius(radius), outline_at(i)),
                Some(half_side) if is_square && half_side.is_finite() && half_side >= 0.0 => {
                    square_area(half_side)
                }
                _ => default_area(i),
            };
            total += area;
        }
        if total > MAX_MARKER_RASTER_AREA_PX {
            return total;
        }
    }
    total
}

/// 軸の線幅・目盛長・dash を検証する。巨大値は raster の固定小数点座標域を超え、
/// 長大な dash 配列は全 primitive に複製されるため上限を設ける(FCHART-18, FCHART-23)。
fn validate_axis_styles(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let extra_axes = spec
        .value_axes
        .iter()
        .flat_map(|axes| axes.extra.iter())
        .map(|extra| (extra.id.as_str(), &extra.axis));
    let index_axes = spec
        .index_axes
        .iter()
        .flat_map(|axes| axes.extra.iter())
        .map(|extra| (extra.id.as_str(), &extra.axis));
    for (axis_name, axis) in [("x", &spec.x_axis), ("y", &spec.y_axis)]
        .into_iter()
        .chain(extra_axes)
        .chain(index_axes)
        .flat_map(|(name, axis)| axis.sides().map(move |axis| (name, axis)))
    {
        let border = &axis.border;
        if border.dash.len() > MAX_BORDER_DASH_ELEMENTS
            || border
                .dash
                .iter()
                .any(|dash| !dash.is_finite() || *dash < 0.0)
        {
            return Err(format!(
                "scales.{axis_name}.border.dash must contain at most {MAX_BORDER_DASH_ELEMENTS} finite non-negative numbers"
            ));
        }
        for (name, value) in [
            ("border.width", Some(border.width)),
            ("grid.lineWidth", Some(axis.grid.line_width)),
            ("grid.tickWidth", axis.grid.tick_width),
            ("grid.tickLength", Some(axis.grid.tick_length)),
            ("ticks.padding", axis.ticks.label_padding),
            (
                "ticks.minRotation",
                axis.ticks.label_layout.map(|layout| layout.min_rotation),
            ),
            (
                "ticks.maxRotation",
                axis.ticks.label_layout.map(|layout| layout.max_rotation),
            ),
            (
                "ticks.autoSkipPadding",
                axis.ticks
                    .label_layout
                    .map(|layout| layout.auto_skip_padding),
            ),
        ]
        .into_iter()
        .chain(axis.tick_changes().map(|change| change.length()))
        {
            if let Some(value) = value
                && (!value.is_finite() || value.abs() > limits.max_dimension_px)
            {
                return Err(format!(
                    "scales.{axis_name}.{name} must be finite with magnitude at most {}",
                    limits.max_dimension_px
                ));
            }
        }
    }
    Ok(())
}

/// Most value axes a chart may draw beside its plot (Chart.js multi-axis).
const MAX_VALUE_AXES: usize = 32;

/// Extra value axes: their count, ids, titles and scale kinds, and each series' axis index.
fn validate_value_axes(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let count = spec.value_axis_count();
    if count > MAX_VALUE_AXES {
        return Err(format!(
            "value axis count {count} exceeds limit {MAX_VALUE_AXES}"
        ));
    }
    if let Some(series) = spec.series.iter().find(|series| series.value_axis >= count) {
        return Err(format!(
            "series value axis {} is out of range for {count} value axes",
            series.value_axis
        ));
    }
    for extra in spec.value_axes.iter().flat_map(|axes| axes.extra.iter()) {
        if extra.id.len() > limits.max_label_bytes {
            return Err(format!(
                "value axis id length {} bytes exceeds limit {}",
                extra.id.len(),
                limits.max_label_bytes
            ));
        }
        if let Some(title) = &extra.axis.title
            && title.text.len() > limits.max_label_bytes
        {
            return Err(format!(
                "scales.{}.title length {} bytes exceeds limit {}",
                extra.id,
                title.text.len(),
                limits.max_label_bytes
            ));
        }
        if !matches!(
            extra.axis.scale_kind,
            crate::ir::ScaleKind::Linear | crate::ir::ScaleKind::Logarithmic
        ) || extra.axis.time.is_some()
        {
            return Err(format!(
                "scales.{}: an extra value axis must be linear or logarithmic",
                extra.id
            ));
        }
        validate_point_labels(&extra.id, &extra.axis.ticks.point_labels, limits)?;
    }
    Ok(())
}

/// Extra index (x) axes: their count, ids, titles and labels, and each series' bar slot
/// group. Their labels are measured and drawn like the categories.
fn validate_index_axes(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let Some(axes) = &spec.index_axes else {
        return Ok(());
    };
    if axes.extra.len() > MAX_VALUE_AXES {
        return Err(format!(
            "extra x axis count {} exceeds limit {MAX_VALUE_AXES}",
            axes.extra.len()
        ));
    }
    if axes.dataset_scale_count > limits.max_series.max(1) {
        return Err(format!(
            "x axis count {} named by datasets exceeds max_series limit {}",
            axes.dataset_scale_count, limits.max_series
        ));
    }
    if let Some(series) = spec
        .series
        .iter()
        .find(|series| series.index_scale >= axes.dataset_scale_count.max(1))
    {
        return Err(format!(
            "series x axis group {} is out of range for {} x axes",
            series.index_scale, axes.dataset_scale_count
        ));
    }
    let mut total = 0usize;
    for extra in &axes.extra {
        if extra.id.len() > limits.max_label_bytes {
            return Err(format!(
                "x axis id length {} bytes exceeds limit {}",
                extra.id.len(),
                limits.max_label_bytes
            ));
        }
        if let Some(title) = &extra.axis.title
            && title.text.len() > limits.max_label_bytes
        {
            return Err(format!(
                "scales.{}.title length {} bytes exceeds limit {}",
                extra.id,
                title.text.len(),
                limits.max_label_bytes
            ));
        }
        if extra.labels.len() > limits.max_categories {
            return Err(format!(
                "scales.{} label count {} exceeds max_categories limit {}",
                extra.id,
                extra.labels.len(),
                limits.max_categories
            ));
        }
        for (index, label) in extra.labels.iter().enumerate() {
            if label.len() > limits.max_label_bytes {
                return Err(format!(
                    "scales.{} label length {} exceeds max_label_bytes limit {} at index {index}",
                    extra.id,
                    label.len(),
                    limits.max_label_bytes
                ));
            }
            total = total.saturating_add(label.len());
        }
    }
    if total > limits.max_total_text_bytes {
        return Err(format!(
            "extra x axis label bytes {total} exceed max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

/// Legend の font 文字列は凡例エントリごとに複製されるため、単体長と
/// (エントリ数 × 合計長) の展開後サイズを制限する(FCHART-14)。
fn validate_legend_fonts(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let options = &spec.legend_options;
    for (name, value) in [
        ("labels.font.family", options.labels_font_family.as_deref()),
        ("labels.font.weight", options.labels_font_weight.as_deref()),
        ("labels.font.style", options.labels_font_style.as_deref()),
        ("title.font.family", options.title_font_family.as_deref()),
        ("title.font.weight", options.title_font_weight.as_deref()),
        ("title.font.style", options.title_font_style.as_deref()),
    ] {
        let Some(value) = value else { continue };
        if value.len() > limits.max_label_bytes {
            return Err(format!(
                "legend {name} length {} bytes exceeds limit {}",
                value.len(),
                limits.max_label_bytes
            ));
        }
    }
    let expanded = legend_font_expansion_bytes(spec);
    if expanded > limits.max_total_text_bytes {
        return Err(format!(
            "legend label font attribute bytes {expanded} exceeds max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

/// 凡例ラベルの font 属性がエントリごとに複製される総バイト数。凡例エントリは
/// pie / polarArea 系ではカテゴリ単位、それ以外は系列単位で生成され、凡例を描かない
/// (`LegendPos::None`)場合は複製されない。
fn legend_font_expansion_bytes(spec: &ChartSpec) -> usize {
    if spec.legend == crate::ir::LegendPos::None {
        return 0;
    }
    let per_category = matches!(
        spec.kind,
        ChartKind::Pie { .. } | ChartKind::PolarArea | ChartKind::OutlabeledPie { .. }
    );
    // 凡例は、名前付きエントリ(pie / polarArea 系はカテゴリ、他は系列)か凡例タイトルが
    // あるときだけ描かれる(layout の `has_legend` / pie・polar_area の凡例判定)。
    let has_named_entry = if per_category {
        spec.categories.iter().any(|category| !category.is_empty())
    } else {
        spec.series.iter().any(|series| !series.name.is_empty())
            || options_has_named_hidden_entry(spec)
    };
    if !has_named_entry && crate::layout::common::legend_title(spec).is_none() {
        return 0;
    }
    let options = &spec.legend_options;
    let per_entry_bytes = [
        options.labels_font_family.as_deref(),
        options.labels_font_weight.as_deref(),
        options.labels_font_style.as_deref(),
    ]
    .into_iter()
    .flatten()
    .fold(0usize, |total, value| {
        total.saturating_add(crate::svg::xml_escape_attr_len(value))
    });
    let entries = match spec.kind {
        ChartKind::Pie { .. } | ChartKind::PolarArea | ChartKind::OutlabeledPie { .. } => {
            spec.categories.len()
        }
        _ => spec
            .series
            .len()
            .saturating_add(spec.legend_options.hidden_entries.len()),
    };
    per_entry_bytes.saturating_mul(entries)
}

/// Whether a hidden Chart.js dataset keeps a named legend entry.
fn options_has_named_hidden_entry(spec: &ChartSpec) -> bool {
    spec.legend_options
        .hidden_entries
        .iter()
        .any(|entry| !entry.name.is_empty())
}

/// Tick label font strings are copied onto every tick label of their axis, so each one is
/// limited on its own and their total over the most labels an axis can draw. Axis title
/// font strings are limited on their own.
fn validate_tick_fonts(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let expanded = tick_font_expansion_bytes(spec, [0, 0], limits)?;
    if expanded > limits.max_total_text_bytes {
        return Err(format!(
            "tick label font attribute bytes {expanded} exceeds max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

/// Bytes of tick label font attributes the spec's axes write: each axis's attributes times
/// the most labels it can draw. `shared_labels` are the x and y labels of a shared
/// composition domain, which become the leaf's point-scale labels at layout time.
fn tick_font_expansion_bytes(
    spec: &ChartSpec,
    shared_labels: [usize; 2],
    limits: &InputLimits,
) -> Result<usize, String> {
    let axes = [
        ("x", &spec.x_axis, shared_labels[0]),
        ("y", &spec.y_axis, shared_labels[1]),
    ]
    .into_iter()
    .chain(
        spec.value_axes
            .iter()
            .flat_map(|axes| axes.extra.iter())
            .map(|extra| (extra.id.as_str(), &extra.axis, 0)),
    )
    .chain(
        spec.index_axes
            .iter()
            .flat_map(|axes| axes.extra.iter())
            .map(|extra| (extra.id.as_str(), &extra.axis, extra.labels.len())),
    );
    // Numeric and time axes stop at about a thousand ticks; a category axis can label
    // every category.
    let labels_per_axis = (crate::scale::MAX_TICK_INTERVALS + 1)
        .max(spec.categories.len())
        .max(crate::temporal::MAX_TEMPORAL_TICKS + 1);
    let mut expanded = 0usize;
    for (id, axis, shared) in axes {
        // A Chart.js title draws one text per line, each with the title font.
        if let Some(title) = &axis.title {
            let lines = title.chartjs.map_or(1, |metrics| metrics.lines);
            if lines > MAX_CHARTJS_TITLE_LINES {
                return Err(format!(
                    "scales.{id}.title.text has {lines} lines; limit is {MAX_CHARTJS_TITLE_LINES}"
                ));
            }
            let mut per_line = 0usize;
            for (name, value) in [
                ("family", title.font_family.as_deref()),
                ("weight", title.font_weight.as_deref()),
                ("style", title.font_style.as_deref()),
            ] {
                let Some(value) = value else { continue };
                if value.len() > limits.max_label_bytes {
                    return Err(format!(
                        "scales.{id}.title.font.{name} length {} bytes exceeds limit {}",
                        value.len(),
                        limits.max_label_bytes
                    ));
                }
                per_line = per_line.saturating_add(crate::svg::xml_escape_attr_len(value));
            }
            if lines > 1 {
                expanded = expanded.saturating_add(per_line.saturating_mul(lines));
            }
        }
        // Only one side of the axis is drawn.
        let mut per_label = 0usize;
        for axis in axis.sides() {
            let ticks = &axis.ticks;
            let own = [
                (0, "family", ticks.label_font_family.as_deref()),
                (1, "weight", ticks.label_font_weight.as_deref()),
                (2, "style", ticks.label_font_style.as_deref()),
            ];
            let own = own
                .into_iter()
                .filter_map(|(part, name, value)| Some((part, name, value?)));
            let changes = axis.tick_changes().filter_map(|change| change.font());
            let mut longest = [0usize; 3];
            for (part, name, value) in own.chain(changes) {
                if value.len() > limits.max_label_bytes {
                    return Err(format!(
                        "scales.{id}.ticks.font.{name} length {} bytes exceeds limit {}",
                        value.len(),
                        limits.max_label_bytes
                    ));
                }
                longest[part] = longest[part].max(crate::svg::xml_escape_attr_len(value));
            }
            per_label = per_label.max(longest.into_iter().fold(0, usize::saturating_add));
        }
        // A Vega-Lite point scale labels each of its positions.
        let axis_labels = labels_per_axis
            .max(axis.ticks.point_labels.len())
            .max(shared);
        expanded = expanded.saturating_add(per_label.saturating_mul(axis_labels));
    }
    Ok(expanded)
}

/// Chart.js `scales.r` options: sizes, widths and paddings stay finite and within the
/// canvas limit, fonts are positive, and font strings (written on every tick and point
/// label) stay within the label byte limit.
fn validate_radial_scale(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let Some(style) = &spec.radial_scale else {
        return Ok(());
    };
    let max = limits.max_dimension_px;
    for (name, value) in [
        ("startAngle", Some(style.start_angle)),
        ("angleLines.lineWidth", Some(style.angle_lines.line_width)),
        ("grid.lineWidth", Some(style.grid.line_width)),
        ("pointLabels.padding", Some(style.point_labels.padding)),
        (
            "pointLabels.backdropPadding",
            Some(style.point_labels.backdrop_padding),
        ),
        ("ticks.backdropPadding", Some(style.tick_backdrop_padding)),
    ] {
        if let Some(value) = value
            && (!value.is_finite() || value.abs() > max)
        {
            return Err(format!(
                "scales.r.{name} must be finite with magnitude at most {max}"
            ));
        }
    }
    for (name, size) in [
        ("pointLabels.font.size", Some(style.point_labels.font_size)),
        ("ticks.font.size", style.ticks.label_font_size),
    ] {
        if let Some(size) = size
            && (!size.is_finite() || size <= 0.0 || size > max)
        {
            return Err(format!(
                "scales.r.{name} must be positive and at most {max}"
            ));
        }
    }
    for (name, value) in [
        ("pointLabels.font.family", &style.point_labels.font_family),
        ("pointLabels.font.weight", &style.point_labels.font_weight),
        ("pointLabels.font.style", &style.point_labels.font_style),
        ("ticks.font.family", &style.ticks.label_font_family),
        ("ticks.font.weight", &style.ticks.label_font_weight),
        ("ticks.font.style", &style.ticks.label_font_style),
    ] {
        if let Some(value) = value
            && value.len() > limits.max_label_bytes
        {
            return Err(format!(
                "scales.r.{name} length {} bytes exceeds limit {}",
                value.len(),
                limits.max_label_bytes
            ));
        }
    }
    // Every point label and tick label carries the font attributes.
    let per_label = |fields: [&Option<String>; 3]| {
        fields
            .iter()
            .filter_map(|value| value.as_deref())
            .map(crate::svg::xml_escape_attr_len)
            .fold(0usize, usize::saturating_add)
    };
    let point = per_label([
        &style.point_labels.font_family,
        &style.point_labels.font_weight,
        &style.point_labels.font_style,
    ])
    .saturating_mul(spec.categories.len());
    let ticks = per_label([
        &style.ticks.label_font_family,
        &style.ticks.label_font_weight,
        &style.ticks.label_font_style,
    ])
    .saturating_mul(crate::scale::MAX_TICK_INTERVALS + 1);
    let expanded = point.saturating_add(ticks);
    if expanded > limits.max_total_text_bytes {
        return Err(format!(
            "scales.r font attribute bytes {expanded} exceeds max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

/// Data label text and font strings are written once per label, so each string is limited
/// on its own and the text plus the font attributes copied onto every label in total.
/// Numbers are checked to be finite so placement stays finite.
fn validate_data_labels(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let mut expanded = 0usize;
    // Every line of a label becomes its own text primitive.
    let mut lines_total = 0usize;
    for (index, series) in spec.series.iter().enumerate() {
        let Some(main) = series.data_label.as_deref() else {
            continue;
        };
        // Named labels each draw every text again, with their own fonts.
        for style in std::iter::once(main).chain(main.extra.iter()) {
            let numbers = [
                style.offset,
                style.rotation,
                style.font_size,
                style.line_height,
                style.border_width,
                style.border_radius,
                style.opacity,
                style.text_stroke_width,
                style.text_shadow_blur,
            ];
            if numbers
                .iter()
                .chain(style.padding.iter())
                .any(|value| !value.is_finite())
            {
                return Err(format!(
                    "series[{index}].datalabels has a non-finite number"
                ));
            }
            let mut per_label = 0usize;
            for (name, value) in [
                ("family", style.font_family.as_deref()),
                ("weight", style.font_weight.as_deref()),
                ("style", style.font_style.as_deref()),
            ] {
                let Some(value) = value else { continue };
                if value.len() > limits.max_label_bytes {
                    return Err(format!(
                        "series[{index}].datalabels.font.{name} length {} bytes exceeds limit {}",
                        value.len(),
                        limits.max_label_bytes
                    ));
                }
                per_label = per_label.saturating_add(crate::svg::xml_escape_attr_len(value));
            }
            for text in main.texts.iter().flatten() {
                if text.len() > limits.max_label_bytes {
                    return Err(format!(
                        "series[{index}] data label length {} bytes exceeds limit {}",
                        text.len(),
                        limits.max_label_bytes
                    ));
                }
                // Every line of a label carries its own copy of the font attributes.
                let lines = text.split('\n').count();
                lines_total = lines_total.saturating_add(lines);
                expanded = expanded
                    .saturating_add(text.len())
                    .saturating_add(per_label.saturating_mul(lines));
            }
        }
    }
    if lines_total > limits.max_categorical_primitives {
        return Err(format!(
            "data label lines {lines_total} exceed max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    if expanded > limits.max_total_text_bytes {
        return Err(format!(
            "data label bytes {expanded} exceeds max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

/// Most chartjs-plugin-annotation annotations a chart may have.
pub const MAX_ANNOTATIONS: usize = 1_000;

/// Most corners a polygon annotation may have; one with more draws nothing (strict mode
/// rejects it).
pub const MAX_ANNOTATION_POLYGON_SIDES: f64 = 1_000.0;

/// chartjs-plugin-annotation annotations: their count, their dash lists and the text their
/// labels expand to (every line carries its own font attributes).
fn validate_annotations(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    use crate::ir::AnnotationShape;
    let annotations = &spec.chartjs_annotations;
    if annotations.len() > MAX_ANNOTATIONS {
        return Err(format!(
            "options.plugins.annotation has {} annotations, more than the limit {MAX_ANNOTATIONS}",
            annotations.len()
        ));
    }
    let mut lines_total = 0usize;
    let mut expanded = 0usize;
    for (index, annotation) in annotations.iter().enumerate() {
        let label = match &annotation.shape {
            AnnotationShape::Line { label, .. }
            | AnnotationShape::Box { label, .. }
            | AnnotationShape::Ellipse { label, .. } => label.as_deref(),
            AnnotationShape::Label(label) => Some(label.as_ref()),
            AnnotationShape::Point { .. } | AnnotationShape::Polygon { .. } => None,
        };
        // Arrow heads take their own dash (non-strict input is not checked by the frontend).
        let head_dash_too_long = match &annotation.shape {
            AnnotationShape::Line {
                arrows: Some(arrows),
                ..
            } => [&arrows.start, &arrows.end]
                .into_iter()
                .flatten()
                .any(|head| {
                    head.border_dash
                        .as_ref()
                        .is_some_and(|dash| dash.len() > MAX_BORDER_DASH_ELEMENTS)
                }),
            _ => false,
        };
        let dash_too_long = annotation.border_dash.len() > MAX_BORDER_DASH_ELEMENTS
            || head_dash_too_long
            || label.is_some_and(|label| {
                label.border_dash.len() > MAX_BORDER_DASH_ELEMENTS
                    || label
                        .callout
                        .as_ref()
                        .is_some_and(|callout| callout.border_dash.len() > MAX_BORDER_DASH_ELEMENTS)
            });
        if dash_too_long {
            return Err(format!(
                "annotation {index}: borderDash must contain at most {MAX_BORDER_DASH_ELEMENTS} numbers"
            ));
        }
        let Some(label) = label else { continue };
        if label.fonts.is_empty() || label.colors.is_empty() {
            return Err(format!(
                "annotation {index}: label needs at least one font and one color"
            ));
        }
        if label.fonts.len() > limits.max_categorical_primitives
            || label.colors.len() > limits.max_categorical_primitives
        {
            return Err(format!(
                "annotation {index}: label font / color arrays exceed max_categorical_primitives limit {}",
                limits.max_categorical_primitives
            ));
        }
        // A line's text attributes are those of its own font (the last one past the end).
        let mut per_font = Vec::with_capacity(label.fonts.len());
        for font in &label.fonts {
            let mut bytes = 0usize;
            for (name, value) in [
                ("family", font.family.as_deref()),
                ("weight", font.weight.as_deref()),
                ("style", font.style.as_deref()),
            ] {
                let Some(value) = value else { continue };
                if value.len() > limits.max_label_bytes {
                    return Err(format!(
                        "annotation {index}: label font.{name} length {} bytes exceeds limit {}",
                        value.len(),
                        limits.max_label_bytes
                    ));
                }
                bytes = bytes.saturating_add(crate::svg::xml_escape_attr_len(value));
            }
            per_font.push(bytes);
        }
        for (line_index, line) in label.content.iter().enumerate() {
            if line.len() > limits.max_label_bytes {
                return Err(format!(
                    "annotation {index}: label line length {} bytes exceeds limit {}",
                    line.len(),
                    limits.max_label_bytes
                ));
            }
            let per_line = per_font[line_index.min(per_font.len() - 1)];
            lines_total = lines_total.saturating_add(1);
            expanded = expanded.saturating_add(line.len()).saturating_add(per_line);
        }
    }
    if lines_total > limits.max_categorical_primitives {
        return Err(format!(
            "annotation label lines {lines_total} exceed max_categorical_primitives limit {}",
            limits.max_categorical_primitives
        ));
    }
    if expanded > limits.max_total_text_bytes {
        return Err(format!(
            "annotation label bytes {expanded} exceeds max_total_text_bytes limit {}",
            limits.max_total_text_bytes
        ));
    }
    Ok(())
}

/// 系列ごとの色配列は点数と無関係に指定できるため、全系列の合計要素数を
/// データ点上限で制限する(FCHART-40)。
/// Candlestick / OHLC data: per-category open / close values no longer than the
/// categories, and a finite candlestick outline width.
fn validate_financial_series(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    for (index, series) in spec.series.iter().enumerate() {
        let Some(financial) = series.financial.as_deref() else {
            continue;
        };
        let categories = spec.categories.len();
        if financial.open.len() > categories || financial.close.len() > categories {
            return Err(format!(
                "series {index}: financial open / close values exceed the {categories} categories"
            ));
        }
        let width = financial.border_width;
        if !width.is_finite() || width < 0.0 || width > limits.max_dimension_px {
            return Err(format!(
                "series {index}: candlestick border width must be finite and within [0, {}]",
                limits.max_dimension_px
            ));
        }
    }
    Ok(())
}

fn validate_series_color_lengths(spec: &ChartSpec, limits: &InputLimits) -> Result<(), String> {
    let total = spec.series.iter().fold(0usize, |total, series| {
        // Chart.js point colors, widths, radii and styles given per point are kept per entry
        // like the dataset colors. A single value (such as the default point width) is not.
        let per_point = |len: usize| if len > 1 { len } else { 0 };
        let points = series.line_style.as_deref().map_or(0, |style| {
            per_point(style.points.fill.len())
                .saturating_add(per_point(style.points.stroke.len()))
                .saturating_add(per_point(style.points.border_width.len()))
                .saturating_add(per_point(style.points.radius.len()))
                .saturating_add(per_point(style.points.style.len()))
                .saturating_add(per_point(style.points.rotation.len()))
        });
        total
            .saturating_add(series.fill.len())
            .saturating_add(series.stroke.len())
            .saturating_add(points)
    });
    // A hidden first pie ring keeps its fills for the legend swatches.
    let total = total.saturating_add(
        spec.legend_options
            .hidden_first_fills
            .as_ref()
            .map_or(0, Vec::len),
    );
    let limit = limits.max_total_data_points.saturating_mul(2);
    if total > limit {
        return Err(format!(
            "total color entries {total} across datasets exceeds limit {limit}"
        ));
    }
    Ok(())
}

pub(crate) fn validate_marker_radii(spec: &ChartSpec) -> Result<(), String> {
    let unsupported = |radius: f64| !radius.is_finite() || radius > MAX_MARKER_RADIUS_PX;
    let point_radius_error =
        || Err("pointRadius must be finite and no greater than 32768".to_string());
    let point_r_error = || Err("point.r must be finite and no greater than 32768".to_string());
    // A scatter / bubble dataset is sized like the layout sizes it: by `r` for bubbles, by
    // `pointRadius` otherwise.
    let check_point_dataset = |series: &crate::ir::Series| -> Result<(), String> {
        let drawn = series
            .points
            .iter()
            .enumerate()
            .filter(|(_, point)| point.x.is_finite() && point.y.is_finite());
        let bubble = crate::layout::scatter::is_bubble_series(&spec.kind, series);
        for (index, point) in drawn {
            match point.r {
                Some(radius) if bubble => {
                    if unsupported(radius) {
                        return point_r_error();
                    }
                }
                _ => {
                    if series.marker_radius_at(index).is_some_and(unsupported) {
                        return point_radius_error();
                    }
                }
            }
        }
        Ok(())
    };
    // Line markers sit on the category values; each takes its own indexed radius.
    let check_value_markers = |series: &crate::ir::Series| -> Result<(), String> {
        let unsupported_marker = series
            .values
            .iter()
            .take(series.expected_values(spec.categories.len()))
            .enumerate()
            .any(|(index, value)| {
                value.is_finite() && series.marker_radius_at(index).is_some_and(unsupported)
            });
        if unsupported_marker {
            return point_radius_error();
        }
        Ok(())
    };

    match &spec.kind {
        // Radar markers sit on the category values like line markers.
        ChartKind::Line { .. } | ChartKind::Radar => {
            for series in &spec.series {
                check_value_markers(series)?;
            }
        }
        ChartKind::Mixed { .. } => {
            // Mixed の line dataset も明示 pointRadius をそのままマーカーへ渡す
            // (decimation 経路を含む)ため、Line と同じ上限を適用する(FCHART-54)。
            // bar dataset はマーカーを描かないため対象外。
            for series in spec
                .series
                .iter()
                .filter(|series| series.series_type != SeriesType::Bar)
            {
                // Scatter / bubble datasets draw their `points` at category positions.
                if matches!(series.series_type, SeriesType::Scatter | SeriesType::Bubble) {
                    check_point_dataset(series)?;
                    continue;
                }
                // Mixed の line dataset はカテゴリ範囲内の `values` だけを点にし、`points` は参照しない。
                check_value_markers(series)?;
            }
        }
        ChartKind::Scatter | ChartKind::Bubble => {
            for series in &spec.series {
                check_point_dataset(series)?;
            }
        }
        ChartKind::Square => {
            for series in &spec.series {
                for point in series
                    .points
                    .iter()
                    .filter(|point| point.x.is_finite() && point.y.is_finite())
                {
                    if point.r.is_some_and(unsupported) {
                        return point_r_error();
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn validate_plot_area_scene_with_measurer(
    spec: &ChartSpec,
    limits: &InputLimits,
    measurer: &crate::text::TextMeasurer<'_>,
) -> Result<(), String> {
    if !has_measured_size(spec) {
        return Ok(());
    }
    if crate::layout::is_framed(spec) {
        // The image is at least as large as its view, so do not lay out a view that is too
        // large by itself.
        validate_image_size((spec.width, spec.height), limits)?;
    }
    // The canvas grows around the view by axes, legends, titles and padding.
    let size = crate::layout::checked_chart_size(spec, measurer, limits)?;
    validate_image_size((size.width, size.height), limits)
}

/// Whether the image size depends on what is drawn around the chart.
fn has_measured_size(spec: &ChartSpec) -> bool {
    matches!(
        spec.size_mode,
        crate::ir::SizeMode::VegaView | crate::ir::SizeMode::PlotArea
    ) || matches!(spec.kind, ChartKind::VegaComposition(_))
}

/// Check a size measured after [`validate_spec_before_layout`].
pub(crate) fn validate_measured_size(
    spec: &ChartSpec,
    size: crate::layout::ChartSize,
    limits: &InputLimits,
) -> Result<(), String> {
    if has_measured_size(spec) {
        validate_image_size((size.width, size.height), limits)?;
    }
    Ok(())
}

fn validate_image_size((width, height): (f64, f64), limits: &InputLimits) -> Result<(), String> {
    for (name, value) in [("width", width), ("height", height)] {
        if !value.is_finite() || value > limits.max_dimension_px {
            return Err(format!(
                "scene {name} {value:.0} exceeds limit {:.0}",
                limits.max_dimension_px
            ));
        }
    }
    Ok(())
}

/// [`validate_spec_with_measurer`] for callers that lay the chart out next: the layout of
/// a Vega-Lite view checks its image size itself, so it is not measured twice.
pub(crate) fn validate_spec_before_layout(
    spec: &ChartSpec,
    limits: &InputLimits,
    measurer: &crate::text::TextMeasurer<'_>,
) -> Result<(), String> {
    if !crate::layout::is_framed(spec) {
        return validate_spec_with_measurer(spec, limits, measurer);
    }
    if matches!(spec.kind, ChartKind::VegaComposition(_)) {
        validate_vega_composition(spec, limits)?;
    } else {
        validate_spec_base(spec, limits)?;
    }
    if has_measured_size(spec) {
        validate_image_size((spec.width, spec.height), limits)?;
    }
    Ok(())
}

fn estimate_outlabel_expanded_bytes(spec: &ChartSpec, template: &str) -> usize {
    let Some(series) = spec.series.first() else {
        return 0;
    };

    // テンプレートを1回だけ解析してプレースホルダー数とリテラル長を取得する。
    // これにより O(N × T) の二重ループを O(T + N) に削減し、ガード自体が
    // DoS ベクターにならないようにする。
    let mut num_l = 0usize;
    let mut num_v = 0usize;
    let mut num_p = 0usize;
    let mut other_len = 0usize;
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            match chars.peek() {
                Some(&'l') => {
                    chars.next();
                    num_l = num_l.saturating_add(1);
                }
                Some(&'v') => {
                    chars.next();
                    num_v = num_v.saturating_add(1);
                }
                Some(&'p') => {
                    chars.next();
                    num_p = num_p.saturating_add(1);
                }
                _ => {
                    other_len = other_len.saturating_add(c.len_utf8());
                }
            }
        } else {
            other_len = other_len.saturating_add(c.len_utf8());
        }
    }

    series
        .values
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite() && **v > 0.0)
        .map(|(idx, value)| {
            let label_len = spec.categories.get(idx).map(|s| s.len()).unwrap_or(0);
            let value_len = fmt_num(*value).len();
            // pct は `(frac * 100.0).round() as i64` で frac ∈ (0, 1] なので
            // pct ∈ [0, 100] → i64::to_string() の最大長は 3 バイト ("100")。
            const PCT_LEN_BOUND: usize = 3;
            other_len
                .saturating_add(num_l.saturating_mul(label_len))
                .saturating_add(num_v.saturating_mul(value_len))
                .saturating_add(num_p.saturating_mul(PCT_LEN_BOUND))
        })
        .fold(0usize, usize::saturating_add)
}

#[cfg(test)]
mod tests {
    #[test]
    fn extra_x_axes_are_held_to_the_input_limits() {
        let long = "w".repeat(DEFAULT_MAX_LABEL_BYTES + 1);
        let cases = [
            format!(
                r#"{{"type":"line","data":{{"labels":["a"],"datasets":[{{"data":[1]}}]}},
                  "options":{{"scales":{{"x":{{}},"x2":{{"axis":"x","labels":["{long}"]}}}}}}}}"#
            ),
            r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{},"x2":{"axis":"x","border":{"width":1e12}}}}}"#
                .to_owned(),
            r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{},"x2":{"axis":"x","grid":{"tickLength":1e12}}}}}"#
                .to_owned(),
        ];
        for case in cases {
            let spec = crate::frontend::chartjs::parse(&case, true).expect("parses");
            assert!(spec.index_axes.is_some());
            assert!(
                validate_spec(&spec, &InputLimits::default()).is_err(),
                "accepted {case}"
            );
        }
    }

    use super::*;
    use crate::frontend::chartjs;
    #[cfg(feature = "vegalite")]
    use crate::frontend::vegalite;
    use crate::ir::XPositions;

    fn base_spec() -> ChartSpec {
        chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap()
    }

    fn default_limits() -> InputLimits {
        InputLimits::default()
    }

    #[test]
    fn tick_font_budget_counts_every_point_label() {
        let mut spec = base_spec();
        spec.x_axis.ticks.label_font_family = Some("Georgia".into());
        let fits = 7 * (crate::scale::MAX_TICK_INTERVALS + 1);
        let limits = InputLimits {
            max_total_text_bytes: fits,
            ..default_limits()
        };
        assert!(validate_spec(&spec, &limits).is_ok());
        spec.x_axis.ticks.point_labels = vec![String::new(); 2_000];
        let error = validate_spec(&spec, &limits).unwrap_err();
        assert!(
            error.contains("tick label font attribute bytes 14000"),
            "{error}"
        );
    }

    #[test]
    fn composition_tick_font_budget_counts_shared_domain_labels() {
        use crate::ir::{VegaCompositionLeaf, VegaCompositionNode, VegaLeafScaleDomains};
        let mut leaf = base_spec();
        leaf.x_axis.ticks.label_font_family = Some("Georgia".into());
        let limits = InputLimits {
            max_total_text_bytes: 7 * (crate::scale::MAX_TICK_INTERVALS + 1),
            ..default_limits()
        };
        let composition = |labels: usize| {
            let mut spec = base_spec();
            spec.kind = ChartKind::VegaComposition(Box::new(VegaCompositionNode::Unit(Box::new(
                VegaCompositionLeaf {
                    path: "layer[0]".into(),
                    spec: Box::new(leaf.clone()),
                    scales: VegaLeafScaleDomains {
                        x: Some(crate::ir::VegaScaleDomain::Categories(
                            (0..labels).map(|i| i.to_string()).collect(),
                        )),
                        ..Default::default()
                    },
                    title: None,
                    legends: Default::default(),
                },
            ))));
            spec
        };
        assert!(validate_vega_composition(&composition(10), &limits).is_ok());
        let error = validate_vega_composition(&composition(2_000), &limits).unwrap_err();
        assert!(
            error.contains("composition tick label font attribute bytes 14000"),
            "{error}"
        );
    }

    #[test]
    fn chartjs_point_colors_count_toward_the_color_entry_budget() {
        let colors = vec!["\"#ff0000\""; 100].join(",");
        let limit = InputLimits {
            max_total_data_points: 1,
            ..default_limits()
        };
        for key in [
            "backgroundColor",
            "pointBackgroundColor",
            "pointBorderColor",
        ] {
            let spec = crate::frontend::chartjs::parse(
                &format!(
                    r#"{{"type":"scatter","data":{{"datasets":[{{"data":[{{"x":1,"y":1}}],"{key}":[{colors}]}}]}}}}"#
                ),
                true,
            )
            .unwrap();
            let error = validate_spec(&spec, &limit).unwrap_err();
            assert!(error.contains("total color entries"), "{key}: {error}");
        }
        // The single default point width of a plain dataset takes no allowance.
        let plain = crate::frontend::chartjs::parse(
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":1}]}]}}"#,
            true,
        )
        .unwrap();
        validate_spec(&plain, &limit).unwrap();
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_text_guard_enforces_point_label_and_primitive_limits() {
        let standalone = vegalite::parse(
            r#"{"mark":"text","data":{"values":[{"x":0,"y":1,"label":"A"},{"x":1,"y":2,"label":"B"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"text":{"field":"label"}}}"#,
            true,
        )
        .unwrap();
        let point_limit = InputLimits {
            max_total_data_points: 1,
            ..default_limits()
        };
        let error = validate_spec(&standalone, &point_limit).unwrap_err();
        assert!(error.contains("text point count"), "{error}");

        let primitive_limit = InputLimits {
            max_categorical_primitives: 1,
            ..default_limits()
        };
        let error = validate_spec(&standalone, &primitive_limit).unwrap_err();
        assert!(error.contains("text primitive count"), "{error}");

        let total_text_limit = InputLimits {
            max_total_text_bytes: 1,
            ..default_limits()
        };
        let error = validate_spec(&standalone, &total_text_limit).unwrap_err();
        assert!(error.contains("text label bytes 2"), "{error}");

        let font_chart = vegalite::parse(
            r#"{"mark":{"type":"text","font":"&"},"data":{"values":[{"x":0,"y":1,"label":"A"},{"x":1,"y":2,"label":"B"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}}}"#,
            true,
        )
        .unwrap();
        let font_attribute_limit = InputLimits {
            max_total_text_bytes: 11,
            ..default_limits()
        };
        let error = validate_spec(&font_chart, &font_attribute_limit).unwrap_err();
        assert!(
            error.contains("font-family SVG attribute bytes 12"),
            "{error}"
        );

        let long_font = vegalite::parse(
            r#"{"mark":{"type":"text","font":"serif"},"data":{"values":[{"x":0,"y":1,"label":"A"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}}}"#,
            true,
        )
        .unwrap();
        let font_label_limit = InputLimits {
            max_label_bytes: 4,
            ..default_limits()
        };
        let error = validate_spec(&long_font, &font_label_limit).unwrap_err();
        assert!(error.contains("mark.font length 5 bytes"), "{error}");

        let measurer = crate::text::TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let error = crate::layout::build_scene_checked_with_limits(
            &standalone,
            &measurer,
            &primitive_limit,
        )
        .unwrap_err();
        assert!(error.contains("text primitive count"), "{error}");

        let unicode = vegalite::parse(
            r#"{"mark":"text","data":{"values":[{"x":0,"y":1,"label":"あ"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"text":{"field":"label"}}}"#,
            true,
        )
        .unwrap();
        let label_limit = InputLimits {
            max_label_bytes: 2,
            ..default_limits()
        };
        let error = validate_spec(&unicode, &label_limit).unwrap_err();
        assert!(error.contains("text label length 3 bytes"), "{error}");

        let composition = vegalite::parse(
            r#"{"layer":[{"mark":{"type":"text","font":"x"},"data":{"values":[{"x":0,"y":1,"label":"AB"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"text":{"field":"label"}}},{"mark":{"type":"text","font":"x"},"data":{"values":[{"x":1,"y":2,"label":"AB"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"text":{"field":"label"}}}]}"#,
            true,
        )
        .unwrap();
        let composition_point_limit = InputLimits {
            max_total_data_points: 1,
            ..default_limits()
        };
        let error = validate_spec(&composition, &composition_point_limit).unwrap_err();
        assert!(error.contains("composition point count 2"), "{error}");

        let composition_primitive_limit = InputLimits {
            max_categorical_primitives: 1,
            ..default_limits()
        };
        let error = validate_spec(&composition, &composition_primitive_limit).unwrap_err();
        assert!(error.contains("composition primitive count 2"), "{error}");

        let composition_text_limit = InputLimits {
            max_total_text_bytes: 3,
            ..default_limits()
        };
        let error = validate_spec(&composition, &composition_text_limit).unwrap_err();
        assert!(error.contains("composition text label bytes 4"), "{error}");

        let font_composition = vegalite::parse(
            r#"{"data":{"values":[{"x":0,"y":1,"label":"A"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}},"layer":[{"mark":{"type":"text","font":"&"}},{"mark":{"type":"text","font":"&"}}]}"#,
            true,
        )
        .unwrap();
        let composition_font_limit = InputLimits {
            max_total_text_bytes: 11,
            ..default_limits()
        };
        let error = validate_spec(&font_composition, &composition_font_limit).unwrap_err();
        assert!(
            error.contains("composition text and font-family SVG attribute bytes 12"),
            "{error}"
        );

        let composition_label = vegalite::parse(
            r#"{"layer":[{"mark":"text","data":{"values":[{"x":0,"y":1,"label":"あ"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"text":{"field":"label"}}}]}"#,
            true,
        )
        .unwrap();
        let composition_label_limit = InputLimits {
            max_label_bytes: 2,
            ..default_limits()
        };
        let error = validate_spec(&composition_label, &composition_label_limit).unwrap_err();
        assert!(error.contains("layer[0]"), "{error}");
        assert!(error.contains("text label length 3 bytes"), "{error}");
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_text_guard_counts_default_font_attribute_bytes() {
        let default_font_family = "Noto Sans JP, sans-serif";
        let standalone = vegalite::parse(
            r#"{"mark":"text","data":{"values":[{"x":0,"y":1,"label":"A"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}}}"#,
            true,
        )
        .unwrap();
        let standalone_bytes = default_font_family.len() + 1;
        let standalone_limit = InputLimits {
            max_total_text_bytes: standalone_bytes - 1,
            ..default_limits()
        };
        let error = validate_spec(&standalone, &standalone_limit).unwrap_err();
        assert!(
            error.contains(&format!(
                "font-family SVG attribute bytes {standalone_bytes}"
            )),
            "{error}"
        );

        let composition = vegalite::parse(
            r#"{"data":{"values":[{"x":0,"y":1,"label":"A"}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"},"text":{"field":"label"}},"layer":[{"mark":"text"},{"mark":"text"}]}"#,
            true,
        )
        .unwrap();
        let composition_bytes = default_font_family.len() * 2 + 2;
        let composition_limit = InputLimits {
            max_total_text_bytes: composition_bytes - 1,
            ..default_limits()
        };
        let error = validate_spec(&composition, &composition_limit).unwrap_err();
        assert!(
            error.contains(&format!(
                "composition text and font-family SVG attribute bytes {composition_bytes}"
            )),
            "{error}"
        );
    }

    fn effective_dataset_radius_specs(point_radius: Option<f64>) -> Vec<ChartSpec> {
        [
            r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1]}]}}"#,
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2}]}]}}"#,
            r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":2}]}]}}"#,
        ]
        .into_iter()
        .map(|json| {
            let mut spec = chartjs::parse(json, false).unwrap();
            spec.series[0].point_radius = point_radius;
            spec
        })
        .collect()
    }

    fn effective_bubble_point_r_spec(radius: Option<f64>) -> ChartSpec {
        let mut spec = chartjs::parse(
            r#"{"type":"bubble","data":{"datasets":[{"data":[{"x":1,"y":2}]}]}}"#,
            false,
        )
        .unwrap();
        spec.series[0].points[0].r = radius;
        spec
    }

    #[cfg(feature = "vegalite")]
    fn effective_square_point_r_spec(radius: Option<f64>) -> ChartSpec {
        let mut spec = vegalite::parse(
            r#"{"mark":"square","data":{"values":[{"x":1,"y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y"}}}"#,
            true,
        )
        .unwrap();
        spec.series[0].points[0].r = radius;
        spec
    }

    #[test]
    fn violin_raw_sample_slots_including_nulls_count_toward_point_limit() {
        let mut spec = chartjs::parse(
            r#"{"type":"violin","data":{"labels":["A"],"datasets":[{"data":[[1,null,null]]}]}}"#,
            false,
        )
        .unwrap();
        spec.series[0].violin_samples[0] = vec![Some(1.0), None, None];
        let limits = InputLimits {
            max_total_data_points: 2,
            ..default_limits()
        };

        let err = validate_spec(&spec, &limits).unwrap_err();
        assert!(err.contains("データ点数合計"), "unexpected error: {err}");
    }

    #[test]
    fn violin_empty_groups_count_toward_point_limit() {
        let spec = chartjs::parse(
            r#"{"type":"violin","data":{"labels":["A","B","C"],"datasets":[{"data":[null,[],[]]}]}}"#,
            false,
        )
        .unwrap();
        let limits = InputLimits {
            max_total_data_points: 2,
            ..default_limits()
        };

        let err = validate_spec(&spec, &limits).unwrap_err();
        assert!(err.contains("データ点数合計"), "unexpected error: {err}");
    }

    #[test]
    fn violin_kde_work_limit_uses_saturating_arithmetic() {
        assert!(violin_kde_work_exceeds(3, 2));
        assert!(!violin_kde_work_exceeds(2, 2));
        assert!(violin_kde_work_exceeds(usize::MAX, usize::MAX / 100));
        assert!(!violin_kde_work_exceeds(usize::MAX, usize::MAX));
    }

    #[test]
    fn violin_primitive_bound_counts_three_per_nonempty_group() {
        let spec = chartjs::parse(
            r#"{"type":"violin","data":{"labels":["A","B"],"datasets":[{"data":[[1,2],[3,4]]}]}}"#,
            false,
        )
        .unwrap();
        let limits = InputLimits {
            max_categorical_primitives: 5,
            ..default_limits()
        };

        let err = validate_spec(&spec, &limits).unwrap_err();
        assert!(err.contains("violin"), "unexpected error: {err}");
    }

    #[test]
    fn temporal_positions_must_match_categories() {
        let mut spec = base_spec();
        spec.categories = vec!["a".into(), "b".into()];
        spec.x_positions = XPositions::Temporal {
            unix_millis: vec![1],
        };
        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("temporal x position count"));
    }

    #[test]
    fn temporal_positions_must_be_strictly_increasing() {
        let mut spec = base_spec();
        spec.categories = vec!["a".into(), "b".into()];
        spec.series[0].values = vec![1.0, 2.0];
        spec.x_positions = XPositions::Temporal {
            unix_millis: vec![2, 2],
        };
        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("strictly increasing"));
    }

    #[test]
    fn temporal_positions_must_match_every_series() {
        let mut spec = base_spec();
        spec.categories = vec!["a".into(), "b".into()];
        spec.x_positions = XPositions::Temporal {
            unix_millis: vec![1, 2],
        };
        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("every line series"));
    }

    #[test]
    fn temporal_positions_require_cartesian_index_chart() {
        let mut spec = base_spec();
        spec.kind = ChartKind::Pie {
            cutout: crate::ir::PieCutout::Percent(0.0),
            dataset_options: Vec::new(),
            rotation_rad: 0.0,
            circumference_rad: std::f64::consts::TAU,
            vega: None,
        };
        spec.x_positions = XPositions::Temporal {
            unix_millis: vec![1],
        };
        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("only supported on Cartesian index axes"));
    }

    #[test]
    fn chartjs_time_axis_preserves_unsorted_duplicate_input_positions() {
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["1970-01-02","1970-01-01","1970-01-01"],"datasets":[{"data":[1,2,3]}]},"options":{"scales":{"x":{"type":"time"}}}}"#,
            false,
        )
        .unwrap();
        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn temporal_value_axes_cannot_be_value_stacked() {
        let mut spec = base_spec();
        spec.kind = crate::ir::ChartKind::Bar {
            horizontal: false,
            placement_stacked: true,
            value_stacked: true,
            group_explicit_stacks: false,
            implicit_value_stacks: false,
        };
        spec.y_axis.scale_kind = crate::ir::ScaleKind::Time;
        spec.y_axis.time = Some(crate::ir::TimeOptions::default());

        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("temporal value axes cannot be value-stacked"));
    }

    #[test]
    fn temporal_line_value_axis_cannot_be_stacked() {
        let spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"data":["1970-01-01","1970-01-02"]}]},
              "options":{"scales":{"y":{"type":"time","stacked":true}}}}"#,
            false,
        )
        .unwrap();

        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("temporal value axes cannot be value-stacked"));
    }

    #[test]
    fn temporal_mixed_value_axis_cannot_be_stacked() {
        let mut spec = base_spec();
        spec.kind = crate::ir::ChartKind::Mixed {
            horizontal: false,
            placement_stacked: false,
            value_stacked: true,
            group_explicit_stacks: false,
            implicit_value_stacks: false,
        };
        spec.y_axis.scale_kind = crate::ir::ScaleKind::Time;
        spec.y_axis.time = Some(crate::ir::TimeOptions::default());
        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("temporal value axes cannot be value-stacked"));

        // An unstacked mixed chart keeps its temporal value axis.
        spec.kind = crate::ir::ChartKind::Mixed {
            horizontal: false,
            placement_stacked: true,
            value_stacked: false,
            group_explicit_stacks: false,
            implicit_value_stacks: false,
        };
        assert!(
            validate_spec(&spec, &default_limits())
                .err()
                .is_none_or(|err| !err.contains("value-stacked"))
        );
    }

    #[test]
    fn temporal_axis_bounds_must_fit_the_supported_date_range() {
        let mut spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["1970-01-01"],"datasets":[{"data":[1]}]},
              "options":{"scales":{"x":{"type":"time"}}}}"#,
            false,
        )
        .unwrap();
        spec.x_axis.max = Some(8_640_000_000_000_001.0);

        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(err.contains("temporal x axis max is outside the supported date range"));
    }

    #[test]
    fn direct_ir_border_dash_is_bounded() {
        let mut spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a","b"],"datasets":[{"data":[1,2],"borderDash":[1]}]}}"#,
            false,
        ).unwrap();
        for length in [0, 64, 65, 28_500] {
            spec.series[0].line_style.as_mut().unwrap().border_dash = vec![1.0; length];
            let result = validate_spec(&spec, &default_limits());
            if length <= 64 {
                assert!(result.is_ok());
            } else {
                assert!(result.unwrap_err().contains("borderDash"));
            }
        }
    }

    #[test]
    fn valid_spec_passes() {
        assert!(validate_spec(&base_spec(), &default_limits()).is_ok());
    }

    #[test]
    fn unused_marker_radii_are_accepted() {
        for json in [
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1],"pointRadius":1e40}]}}"#,
            r#"{"type":"pie","data":{"labels":["a"],"datasets":[{"data":[1],"pointRadius":1e40}]}}"#,
            r#"{"type":"scatter","data":{"datasets":[{"data":[{"x":1,"y":2,"r":1e40}]}]}}"#,
            r#"{"type":"bubble","data":{"datasets":[{"pointRadius":1e40,"data":[{"x":1,"y":2,"r":3}]}]}}"#,
        ] {
            let spec = chartjs::parse(json, false).unwrap();
            assert!(validate_spec(&spec, &default_limits()).is_ok(), "{json}");
        }
    }

    #[test]
    fn effective_dataset_point_radius_accepts_supported_boundaries() {
        for point_radius in [None, Some(0.0), Some(-1.0), Some(32_768.0)] {
            for spec in effective_dataset_radius_specs(point_radius) {
                assert!(
                    validate_spec(&spec, &default_limits()).is_ok(),
                    "kind={:?}, pointRadius={point_radius:?}",
                    spec.kind
                );
            }
        }
    }

    #[test]
    fn effective_dataset_point_radius_rejects_unsupported_boundaries() {
        const ERROR: &str = "pointRadius must be finite and no greater than 32768";

        for point_radius in [32_769.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for spec in effective_dataset_radius_specs(Some(point_radius)) {
                assert_eq!(
                    validate_spec(&spec, &default_limits()),
                    Err(ERROR.to_string()),
                    "kind={:?}, pointRadius={point_radius:?}",
                    spec.kind
                );
            }
        }
    }

    #[test]
    fn effective_bubble_point_r_accepts_supported_boundaries() {
        for radius in [None, Some(0.0), Some(-1.0), Some(32_768.0)] {
            let spec = effective_bubble_point_r_spec(radius);
            assert!(
                validate_spec(&spec, &default_limits()).is_ok(),
                "point.r={radius:?}"
            );
        }
    }

    #[test]
    fn effective_bubble_point_r_rejects_unsupported_boundaries() {
        const ERROR: &str = "point.r must be finite and no greater than 32768";

        for radius in [32_769.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let spec = effective_bubble_point_r_spec(Some(radius));
            assert_eq!(
                validate_spec(&spec, &default_limits()),
                Err(ERROR.to_string()),
                "point.r={radius:?}"
            );
        }
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn effective_square_point_r_accepts_supported_boundaries() {
        // The image of the largest square is larger than the default limit.
        let limits = InputLimits {
            max_dimension_px: 1e6,
            ..default_limits()
        };
        for radius in [None, Some(0.0), Some(-1.0), Some(32_768.0)] {
            let spec = effective_square_point_r_spec(radius);
            assert!(
                validate_spec(&spec, &limits).is_ok(),
                "square point.r={radius:?}"
            );
        }
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn effective_square_point_r_rejects_unsupported_boundaries() {
        const ERROR: &str = "point.r must be finite and no greater than 32768";

        for radius in [32_769.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let spec = effective_square_point_r_spec(Some(radius));
            assert_eq!(
                validate_spec(&spec, &default_limits()),
                Err(ERROR.to_string()),
                "square point.r={radius:?}"
            );
        }
    }

    #[test]
    fn bubble_dataset_radius_is_ignored_when_every_finite_point_has_safe_r() {
        let spec = chartjs::parse(
            r#"{"type":"bubble","data":{"datasets":[{"pointRadius":1e40,"data":[{"x":1,"y":2,"r":3},{"x":3,"y":4,"r":5}]}]}}"#,
            false,
        )
        .unwrap();

        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn bubble_dataset_radius_is_rejected_when_a_finite_point_omits_r() {
        const ERROR: &str = "pointRadius must be finite and no greater than 32768";
        let spec = chartjs::parse(
            r#"{"type":"bubble","data":{"datasets":[{"pointRadius":1e40,"data":[{"x":1,"y":2,"r":3},{"x":3,"y":4}]}]}}"#,
            false,
        )
        .unwrap();

        assert_eq!(
            validate_spec(&spec, &default_limits()),
            Err(ERROR.to_string())
        );
    }

    #[test]
    fn non_finite_points_do_not_activate_marker_radius_validation() {
        for json in [
            r#"{"type":"scatter","data":{"datasets":[{"pointRadius":1e40,"data":[{"x":1,"y":2}]}]}}"#,
            r#"{"type":"bubble","data":{"datasets":[{"pointRadius":1e40,"data":[{"x":1,"y":2,"r":1e40}]}]}}"#,
        ] {
            let mut spec = chartjs::parse(json, false).unwrap();
            spec.series[0].points[0].x = f64::NAN;
            assert!(validate_spec(&spec, &default_limits()).is_ok(), "{json}");
        }
    }

    #[test]
    fn values_outside_line_categories_do_not_activate_marker_radius_validation() {
        let mut spec = chartjs::parse(
            r#"{"type":"line","data":{"labels":["a"],"datasets":[{"data":[1,2],"pointRadius":1e40}]}}"#,
            false,
        )
        .unwrap();
        spec.series[0].values[0] = f64::NAN;

        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn axis_and_legend_titles_accept_exact_label_limit() {
        use crate::ir::{AxisTitle, AxisTitleAlign};

        let limits = InputLimits {
            max_label_bytes: 4,
            ..default_limits()
        };
        let mut spec = base_spec();
        spec.legend_title = Some("xxxx".into());
        spec.x_axis.title = Some(AxisTitle {
            text: "xxxx".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        spec.y_axis.title = Some(AxisTitle {
            text: "xxxx".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        });
        assert!(validate_spec(&spec, &limits).is_ok());
    }

    #[test]
    fn axis_and_legend_titles_reject_over_label_limit() {
        use crate::ir::{AxisTitle, AxisTitleAlign};

        let limits = InputLimits {
            max_label_bytes: 4,
            ..default_limits()
        };
        let title = AxisTitle {
            text: "xxxxx".into(),
            color: None,
            font_size: None,
            align: AxisTitleAlign::Center,
            ..Default::default()
        };
        let mut legend_spec = base_spec();
        legend_spec.legend_title = Some("xxxxx".into());
        assert!(validate_spec(&legend_spec, &limits).is_err());

        let mut x_spec = base_spec();
        x_spec.x_axis.title = Some(title.clone());
        assert!(validate_spec(&x_spec, &limits).is_err());

        let mut y_spec = base_spec();
        y_spec.y_axis.title = Some(title);
        assert!(validate_spec(&y_spec, &limits).is_err());
    }

    #[test]
    fn zero_width_is_rejected() {
        let mut s = base_spec();
        s.width = 0.0;
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn negative_height_is_rejected() {
        let mut s = base_spec();
        s.height = -1.0;
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn max_dimension_is_accepted() {
        let mut s = base_spec();
        s.width = DEFAULT_MAX_DIMENSION_PX;
        s.height = DEFAULT_MAX_DIMENSION_PX;
        assert!(validate_spec(&s, &default_limits()).is_ok());
    }

    #[test]
    fn over_max_dimension_is_rejected() {
        let mut s = base_spec();
        s.width = DEFAULT_MAX_DIMENSION_PX + 1.0;
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn nan_dimension_is_rejected() {
        let mut s = base_spec();
        s.width = f64::NAN;
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn too_many_series_is_rejected() {
        use crate::ir::{Color, Series, SeriesType};
        let mut s = base_spec();
        let dummy = Series {
            legend_stroke: None,
            name: String::new(),
            values: vec![1.0],
            points: vec![],
            fill: vec![Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            }],
            stroke: vec![],
            stroke_width: 1.0,
            area: false,
            area_fill: None,
            interpolation: crate::ir::LineInterpolation::Linear,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            stack: None,
            bar_geometry: None,
            series_type: SeriesType::Bar,
            point_radius: None,
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        };
        s.series = vec![dummy; DEFAULT_MAX_SERIES + 1];
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn too_many_categories_is_rejected() {
        let mut s = base_spec();
        s.categories = vec!["x".to_string(); DEFAULT_MAX_CATEGORIES + 1];
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn too_many_categorical_primitives_is_rejected() {
        use crate::ir::{Color, Series, SeriesType};
        // 100 series × 10,001 categories = 1,000,100 > 1,000,000
        let mut s = base_spec();
        let dummy = Series {
            legend_stroke: None,
            name: String::new(),
            values: vec![1.0],
            points: vec![],
            fill: vec![Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            }],
            stroke: vec![],
            stroke_width: 1.0,
            area: false,
            area_fill: None,
            interpolation: crate::ir::LineInterpolation::Linear,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            stack: None,
            bar_geometry: None,
            series_type: SeriesType::Bar,
            point_radius: None,
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        };
        s.series = vec![dummy; 100];
        s.categories = vec!["x".to_string(); 10_001];
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn categorical_primitives_at_limit_is_accepted() {
        use crate::ir::{Color, Series, SeriesType};
        // 100 series × 10,000 categories = 1,000,000 (exactly at limit)
        let mut s = base_spec();
        let dummy = Series {
            legend_stroke: None,
            name: String::new(),
            values: vec![1.0],
            points: vec![],
            fill: vec![Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            }],
            stroke: vec![],
            stroke_width: 1.0,
            area: false,
            area_fill: None,
            interpolation: crate::ir::LineInterpolation::Linear,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            stack: None,
            bar_geometry: None,
            series_type: SeriesType::Bar,
            point_radius: None,
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        };
        s.series = vec![dummy; 100];
        s.categories = vec!["x".to_string(); 10_000];
        assert!(validate_spec(&s, &default_limits()).is_ok());
    }

    #[test]
    fn too_many_total_data_points_is_rejected() {
        use crate::ir::{Color, Series, SeriesType};
        let mut s = base_spec();
        let big_series = Series {
            legend_stroke: None,
            name: String::new(),
            values: vec![1.0; DEFAULT_MAX_TOTAL_DATA_POINTS + 1],
            points: vec![],
            fill: vec![Color {
                r: 0,
                g: 0,
                b: 0,
                a: 1.0,
            }],
            stroke: vec![],
            stroke_width: 1.0,
            area: false,
            area_fill: None,
            interpolation: crate::ir::LineInterpolation::Linear,
            span_gaps: false,
            step_mode: None,
            line_style: None,
            stack: None,
            bar_geometry: None,
            series_type: SeriesType::Bar,
            point_radius: None,
            point_fill: None,
            trail_widths: None,
            violin_samples: vec![],
            box_points: vec![],
            tree: vec![],
            links: vec![],
            value_axis: 0,
            index_scale: 0,
            color_index_offset: 0,
            past_label_values: Vec::new(),
            flex_spans: None,
            arc_border_widths: None,
            data_label: None,
            bar_starts: None,
            financial: None,
        };
        s.series = vec![big_series];
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn too_many_progress_bars_is_rejected() {
        // progress は 1 バー = 最大 4 プリミティブ。total_data_points(1M)は通るが
        // categorical 上限(1M)を 4 倍係数で超える本数を拒否する。
        let mut s = chartjs::parse(
            r#"{"type":"progress","data":{"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap();
        // 250,001 本 × 4 = 1,000,004 > 1,000,000（total_points 250,001 は上限内）
        s.series[0].values = vec![1.0; DEFAULT_MAX_CATEGORICAL_PRIMITIVES / 4 + 1];
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn progress_bars_within_limit_is_accepted() {
        let mut s = chartjs::parse(
            r#"{"type":"progress","data":{"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap();
        // 250,000 本 × 4 = 1,000,000 <= 1,000,000
        s.series[0].values = vec![1.0; DEFAULT_MAX_CATEGORICAL_PRIMITIVES / 4];
        assert!(validate_spec(&s, &default_limits()).is_ok());
    }

    #[test]
    fn long_label_is_rejected() {
        let mut s = base_spec();
        s.categories = vec!["x".repeat(DEFAULT_MAX_LABEL_BYTES + 1)];
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn long_series_name_is_rejected() {
        let mut s = base_spec();
        s.series[0].name = "x".repeat(DEFAULT_MAX_LABEL_BYTES + 1);
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn long_title_is_rejected() {
        let mut s = base_spec();
        s.title = Some("x".repeat(DEFAULT_MAX_LABEL_BYTES + 1));
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    fn chartjs_title_spec() -> ChartSpec {
        chartjs::parse(
            r#"{"type":"bar","data":{"labels":["a"],"datasets":[{"data":[1]}]},"options":{"plugins":{"title":{"display":true,"text":"title"},"subtitle":{"display":true,"text":"subtitle"}}}}"#,
            false,
        )
        .unwrap()
    }

    #[test]
    fn chartjs_title_and_subtitle_reject_oversized_text_lines() {
        for is_subtitle in [false, true] {
            let mut spec = chartjs_title_spec();
            let title = if is_subtitle {
                spec.chartjs_subtitle.as_mut().unwrap()
            } else {
                spec.chartjs_title.as_mut().unwrap()
            };
            title.text = vec!["x".repeat(DEFAULT_MAX_LABEL_BYTES + 1)];

            let error = validate_spec(&spec, &default_limits()).unwrap_err();
            assert!(
                error.contains(if is_subtitle { "subtitle" } else { "title" }),
                "unexpected error: {error}"
            );
        }
    }

    #[test]
    fn chartjs_title_rejects_aggregate_text_over_label_byte_limit() {
        let mut spec = chartjs_title_spec();
        spec.chartjs_title.as_mut().unwrap().text = vec![
            "x".repeat(DEFAULT_MAX_LABEL_BYTES / 2 + 1),
            "y".repeat(DEFAULT_MAX_LABEL_BYTES / 2 + 1),
        ];

        let error = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(error.contains("total"), "unexpected error: {error}");
    }

    #[test]
    fn chartjs_title_text_at_byte_and_line_limits_is_accepted() {
        let mut spec = chartjs_title_spec();
        spec.chartjs_title.as_mut().unwrap().text =
            vec!["x".repeat(DEFAULT_MAX_LABEL_BYTES - 1), "y".to_string()];
        spec.chartjs_subtitle.as_mut().unwrap().text = vec![String::new(); 1_024];

        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn chartjs_title_and_subtitle_reject_oversized_font_attributes() {
        for is_subtitle in [false, true] {
            for attribute in ["family", "weight", "style"] {
                let mut spec = chartjs_title_spec();
                let title = if is_subtitle {
                    spec.chartjs_subtitle.as_mut().unwrap()
                } else {
                    spec.chartjs_title.as_mut().unwrap()
                };
                let oversized = Some("x".repeat(DEFAULT_MAX_LABEL_BYTES + 1));
                match attribute {
                    "family" => title.font_family = oversized,
                    "weight" => title.font_weight = oversized,
                    "style" => title.font_style = oversized,
                    _ => unreachable!(),
                }

                let error = validate_spec(&spec, &default_limits()).unwrap_err();
                let plugin = if is_subtitle { "subtitle" } else { "title" };
                assert!(
                    error.contains(&format!("Chart.js {plugin} font.{attribute}")),
                    "unexpected error: {error}"
                );
            }
        }
    }

    #[test]
    fn chartjs_title_font_attributes_at_label_limit_are_accepted() {
        let mut spec = chartjs_title_spec();
        for title in [&mut spec.chartjs_title, &mut spec.chartjs_subtitle] {
            let title = title.as_mut().unwrap();
            title.font_family = Some("f".repeat(DEFAULT_MAX_LABEL_BYTES));
            title.font_weight = Some("w".repeat(DEFAULT_MAX_LABEL_BYTES));
            title.font_style = Some("s".repeat(DEFAULT_MAX_LABEL_BYTES));
        }

        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn chartjs_title_font_attributes_respect_custom_byte_limit() {
        for plugin in ["title", "subtitle"] {
            for attribute in ["family", "weight", "style"] {
                let json = serde_json::json!({
                    "type": "bar",
                    "data": {"labels": ["a"], "datasets": [{"data": [1]}]},
                    "options": {"plugins": {(plugin): {
                        "display": true, "text": "x", "font": {(attribute): "日本語"}
                    }}}
                });
                let spec = chartjs::parse(&json.to_string(), true).unwrap();
                let mut limits = default_limits();
                limits.max_label_bytes = 8;
                let error = validate_spec(&spec, &limits).unwrap_err();
                assert!(
                    error.contains(&format!("Chart.js {plugin} font.{attribute}")),
                    "unexpected error: {error}"
                );
                limits.max_label_bytes = 9;
                assert!(validate_spec(&spec, &limits).is_ok());
            }
        }
    }

    #[test]
    fn chartjs_title_plot_area_dimension_limit_applies_to_non_line_kinds() {
        let mut spec = chartjs_title_spec();
        spec.size_mode = crate::ir::SizeMode::PlotArea;
        let title = spec.chartjs_title.as_mut().unwrap();
        title.font_size = 2_000.0;
        title.line_height = 2_400.0;
        let mut limits = default_limits();
        limits.max_dimension_px = 900.0;

        let error = validate_spec(&spec, &limits).unwrap_err();
        assert!(error.contains("scene height"), "unexpected error: {error}");
    }

    #[test]
    fn chartjs_subtitle_rejects_too_many_text_lines() {
        let mut spec = chartjs_title_spec();
        spec.chartjs_subtitle.as_mut().unwrap().text = vec![String::new(); 1_025];

        let error = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(error.contains("lines"), "unexpected error: {error}");
    }

    #[test]
    fn outlabeled_pie_primitive_guard_rejects_too_many_slices() {
        use crate::ir::OutlabelConfig;
        let mut spec = chartjs::parse(
            r#"{"type":"outlabeledPie","data":{"labels":["A"],"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap();
        spec.kind = crate::ir::ChartKind::OutlabeledPie {
            donut_ratio: 0.0,
            outlabel: OutlabelConfig::default(),
        };
        // デフォルトテンプレート "%l\n%p%" は 2 行 → prims_per_slice = 3 + 2 = 5
        // 200,001 スライス × 5 プリミティブ = 1,000,005 > 1,000,000 limit
        spec.series[0].values = vec![1.0; 200_001];
        let limits = default_limits();
        let result = validate_spec(&spec, &limits);
        assert!(result.is_err(), "must reject too many outlabel primitives");
    }

    #[test]
    fn outlabeled_pie_rejects_amplified_outlabel_text() {
        use crate::ir::OutlabelConfig;
        let mut spec = chartjs::parse(
            r#"{"type":"outlabeledPie","data":{"labels":["A"],"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap();
        let outlabel = OutlabelConfig {
            text: "x".repeat(DEFAULT_MAX_LABEL_BYTES),
            ..OutlabelConfig::default()
        };
        spec.kind = crate::ir::ChartKind::OutlabeledPie {
            donut_ratio: 0.0,
            outlabel,
        };
        // 1,000 スライス × 4,096 バイト = 約 4 MiB。プリミティブ数は
        // 4,000 と上限内だが、保持・計測・シリアライズされる文字列量が過大。
        spec.categories = vec!["A".to_string(); 1_000];
        spec.series[0].values = vec![1.0; 1_000];
        let result = validate_spec(&spec, &default_limits());
        assert!(
            result.is_err(),
            "must reject aggregate outlabel text amplification"
        );
    }

    #[test]
    fn outlabeled_pie_allows_default_template_many_slices() {
        // デフォルトテンプレート "%l\n%p%" × 100,000 スライスは合法。
        // PCT_LEN_BOUND を過大に設定すると誤拒否されていたケースの回帰テスト。
        // pct ∈ [0, 100] なので最大 3 バイト。
        // 推定: 100,000 × (2 + 1 + 3) = 600,000 bytes ≤ 1,000,000
        let mut spec = chartjs::parse(
            r#"{"type":"outlabeledPie","data":{"labels":["A"],"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap();
        // OutlabelConfig::default().text == "%l\n%p%"
        spec.kind = crate::ir::ChartKind::OutlabeledPie {
            donut_ratio: 0.0,
            outlabel: crate::ir::OutlabelConfig::default(),
        };
        spec.categories = vec!["A".to_string(); 100_000];
        spec.series[0].values = vec![1.0; 100_000];
        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn outlabeled_pie_allows_small_template_many_slices() {
        use crate::ir::OutlabelConfig;
        let mut spec = chartjs::parse(
            r#"{"type":"outlabeledPie","data":{"labels":["A"],"datasets":[{"data":[1]}]}}"#,
            false,
        )
        .unwrap();
        let outlabel = OutlabelConfig {
            text: "%l".to_string(),
            ..OutlabelConfig::default()
        };
        spec.kind = crate::ir::ChartKind::OutlabeledPie {
            donut_ratio: 0.0,
            outlabel,
        };
        // プリミティブ数・展開後文字列量の両方がデフォルト上限内。
        // %l は 1 バイトラベルに展開されるため 100,000 × 1 = 100,000 bytes < 1,000,000。
        spec.categories = vec!["A".to_string(); 100_000];
        spec.series[0].values = vec![1.0; 100_000];
        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn custom_limits_override_defaults() {
        let mut s = base_spec();
        // デフォルトでは通る series=1 を、カスタム上限 max_series=0 で拒否する
        let strict = InputLimits {
            max_series: 0,
            ..InputLimits::default()
        };
        assert!(validate_spec(&s, &strict).is_err());

        // デフォルトでは拒否される width=50,000 を、カスタム上限で通す
        s.width = 50_000.0;
        let relaxed = InputLimits {
            max_dimension_px: 100_000.0,
            ..InputLimits::default()
        };
        assert!(validate_spec(&s, &relaxed).is_ok());
    }

    #[test]
    fn treemap_tree_nodes_count_toward_total_points() {
        let spec = crate::frontend::chartjs::parse(
            r#"{"type":"treemap","data":{"datasets":[{"tree":[1,2,3,4,5]}]}}"#,
            false,
        )
        .unwrap();
        let mut limits = default_limits();
        limits.max_total_data_points = 4; // 5 ノード > 4
        assert!(validate_spec(&spec, &limits).is_err());
        limits.max_total_data_points = 5;
        assert!(validate_spec(&spec, &limits).is_ok());
    }

    #[test]
    fn treemap_deep_tree_is_rejected() {
        // 深さ DEFAULT_MAX_TREE_DEPTH+2 の手組みツリー
        use crate::ir::TreeNode;
        let mut node = TreeNode {
            label: "leaf".into(),
            value: 1.0,
            children: vec![],
        };
        for _ in 0..(DEFAULT_MAX_TREE_DEPTH + 2) {
            node = TreeNode {
                label: "g".into(),
                value: 1.0,
                children: vec![node],
            };
        }
        let mut spec = crate::frontend::chartjs::parse(
            r#"{"type":"treemap","data":{"datasets":[{"tree":[1]}]}}"#,
            false,
        )
        .unwrap();
        spec.series[0].tree = vec![node];
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[test]
    fn treemap_tree_at_max_depth_is_accepted() {
        // 深さちょうど DEFAULT_MAX_TREE_DEPTH の葉を持つツリーは受理される(境界)。
        use crate::ir::TreeNode;
        let mut node = TreeNode {
            label: "leaf".into(),
            value: 1.0,
            children: vec![],
        };
        for _ in 0..DEFAULT_MAX_TREE_DEPTH {
            node = TreeNode {
                label: "g".into(),
                value: 1.0,
                children: vec![node],
            };
        }
        let mut spec = crate::frontend::chartjs::parse(
            r#"{"type":"treemap","data":{"datasets":[{"tree":[1]}]}}"#,
            false,
        )
        .unwrap();
        spec.series[0].tree = vec![node];
        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn treemap_oversized_label_is_rejected() {
        use crate::ir::TreeNode;
        let mut spec = crate::frontend::chartjs::parse(
            r#"{"type":"treemap","data":{"datasets":[{"tree":[1]}]}}"#,
            false,
        )
        .unwrap();
        spec.series[0].tree = vec![TreeNode {
            label: "x".repeat(DEFAULT_MAX_LABEL_BYTES + 1),
            value: 1.0,
            children: vec![],
        }];
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[test]
    fn wordcloud_too_many_words() {
        use crate::ir::{ChartKind, WordEntry};
        let entries: Vec<WordEntry> = (0..=500)
            .map(|i| WordEntry {
                text: format!("word{i}"),
                size: 12.0,
                color: None,
            })
            .collect();
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries,
                layout: crate::ir::WordCloudLayout {
                    padding: 2.0,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn wordcloud_label_too_long() {
        use crate::ir::{ChartKind, WordEntry};
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries: vec![WordEntry {
                    text: "a".repeat(201),
                    size: 12.0,
                    color: None,
                }],
                layout: crate::ir::WordCloudLayout {
                    padding: 2.0,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn wordcloud_valid_passes_guard() {
        use crate::ir::{ChartKind, WordEntry};
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries: vec![
                    WordEntry {
                        text: "Rust".to_string(),
                        size: 80.0,
                        color: None,
                    },
                    WordEntry {
                        text: "SVG".to_string(),
                        size: 60.0,
                        color: None,
                    },
                ],
                layout: crate::ir::WordCloudLayout {
                    padding: 2.0,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_ok());
    }

    #[test]
    fn wordcloud_negative_padding_rejected() {
        use crate::ir::{ChartKind, WordEntry};
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries: vec![WordEntry {
                    text: "A".to_string(),
                    size: 12.0,
                    color: None,
                }],
                layout: crate::ir::WordCloudLayout {
                    padding: -1.0,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn wordcloud_nonfinite_padding_rejected() {
        use crate::ir::{ChartKind, WordEntry};
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries: vec![WordEntry {
                    text: "A".to_string(),
                    size: 12.0,
                    color: None,
                }],
                layout: crate::ir::WordCloudLayout {
                    padding: f64::NAN,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn wordcloud_nonfinite_rotation_rejected() {
        use crate::ir::{ChartKind, WordEntry};
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries: vec![WordEntry {
                    text: "A".to_string(),
                    size: 12.0,
                    color: None,
                }],
                layout: crate::ir::WordCloudLayout {
                    min_rotation: f64::INFINITY,
                    padding: 2.0,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn wordcloud_zero_size_rejected() {
        use crate::ir::{ChartKind, WordEntry};
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries: vec![WordEntry {
                    text: "A".to_string(),
                    size: 0.0,
                    color: None,
                }],
                layout: crate::ir::WordCloudLayout {
                    padding: 2.0,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    // ── sankey ガード ──

    /// 最小の sankey spec を作り、リンク配列を差し替えるヘルパ。
    fn sankey_spec_with_links(links: Vec<crate::ir::SankeyLink>) -> ChartSpec {
        let mut s = chartjs::parse(
            r#"{"type":"sankey","data":{"datasets":[{"data":[{"from":"A","to":"B","flow":1}]}]}}"#,
            false,
        )
        .unwrap();
        s.series[0].links = links;
        s
    }

    fn link(from: &str, to: &str) -> crate::ir::SankeyLink {
        crate::ir::SankeyLink {
            from: from.to_string(),
            to: to.to_string(),
            flow: 1.0,
            color_from: None,
            color_to: None,
        }
    }

    #[test]
    fn sankey_link_count_over_limit_rejected() {
        // A→B を MAX_SANKEY_LINKS+1 本。ノードは 2 つだけなので link 数チェックを単離する。
        let links = vec![link("A", "B"); MAX_SANKEY_LINKS + 1];
        let spec = sankey_spec_with_links(links);
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[test]
    fn sankey_node_count_over_limit_rejected() {
        // 自己ループ n_i→n_i を MAX_SANKEY_NODES+1 本。各リンク 1 ユニークキーで
        // ノード数 = MAX_SANKEY_NODES+1、リンク数は MAX_SANKEY_LINKS 未満に収め node 数チェックを単離する。
        let links: Vec<_> = (0..=MAX_SANKEY_NODES)
            .map(|i| {
                let key = format!("n{i}");
                link(&key, &key)
            })
            .collect();
        let spec = sankey_spec_with_links(links);
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[test]
    fn sankey_within_limits_ok() {
        let links = vec![
            link("A", "B"),
            link("A", "C"),
            link("B", "D"),
            link("C", "D"),
        ];
        let spec = sankey_spec_with_links(links);
        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[test]
    fn sankey_node_label_too_long_rejected() {
        let long = "x".repeat(DEFAULT_MAX_LABEL_BYTES + 1);
        let spec = sankey_spec_with_links(vec![link(&long, "B")]);
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[test]
    fn sankey_links_count_toward_total_points() {
        let spec = sankey_spec_with_links(vec![link("A", "B"), link("B", "C"), link("C", "D")]);
        let mut limits = default_limits();
        limits.max_total_data_points = 2; // 3 リンク > 2
        assert!(validate_spec(&spec, &limits).is_err());
        limits.max_total_data_points = 3;
        assert!(validate_spec(&spec, &limits).is_ok());
    }

    #[test]
    fn sankey_huge_manual_column_rejected() {
        // 参照ノードの巨大 column は max_x を膨張させ DoS になるため拒否。
        let mut spec = sankey_spec_with_links(vec![link("A", "B")]);
        if let crate::ir::ChartKind::Sankey { columns, .. } = &mut spec.kind {
            columns.insert("B".to_string(), MAX_SANKEY_NODES);
        }
        assert!(validate_spec(&spec, &default_limits()).is_err());
        // 上限未満は OK。
        let mut ok = sankey_spec_with_links(vec![link("A", "B")]);
        if let crate::ir::ChartKind::Sankey { columns, .. } = &mut ok.kind {
            columns.insert("B".to_string(), MAX_SANKEY_NODES - 1);
        }
        assert!(validate_spec(&ok, &default_limits()).is_ok());
    }

    #[test]
    fn sankey_oversized_label_override_rejected() {
        // labels 上書き値も描画されるため node キー同様にバイト長を検証する。
        let long = "x".repeat(DEFAULT_MAX_LABEL_BYTES + 1);
        let mut spec = sankey_spec_with_links(vec![link("A", "B")]);
        if let crate::ir::ChartKind::Sankey { labels, .. } = &mut spec.kind {
            labels.insert("A".to_string(), long);
        }
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    fn flow_link(from: &str, to: &str, flow: f64) -> crate::ir::SankeyLink {
        crate::ir::SankeyLink {
            from: from.into(),
            to: to.into(),
            flow,
            color_from: None,
            color_to: None,
        }
    }

    #[test]
    fn sankey_non_finite_flow_total_rejected() {
        // 同一ソースからの 2 本の 1e308 で合計が +inf に overflow → 拒否。
        let spec =
            sankey_spec_with_links(vec![flow_link("A", "B", 1e308), flow_link("A", "C", 1e308)]);
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[test]
    fn sankey_aggregate_flow_overflow_rejected() {
        // 別ソースの 2 本(各 1e308)でも合計が ∞ に overflow → 全フロー合計の有限性で弾く。
        let spec =
            sankey_spec_with_links(vec![flow_link("A", "B", 1e308), flow_link("C", "D", 1e308)]);
        assert!(validate_spec(&spec, &default_limits()).is_err());
        // 単一の大きい有限 flow は合計も有限なので受理される(下流も保存則で有限に収まる)。
        let ok = sankey_spec_with_links(vec![flow_link("A", "B", 1e308)]);
        assert!(validate_spec(&ok, &default_limits()).is_ok());
    }

    // ── VegaRect ガード ──

    /// 最小の有効な VegaRect spec を vegalite フロントエンド経由で作るヘルパ。
    #[cfg(feature = "vegalite")]
    fn rect_spec_2x2() -> ChartSpec {
        crate::frontend::vegalite::parse(
            r#"{
                "mark": "rect",
                "data": {"values": [
                    {"x":"A","y":"X","v":1},
                    {"x":"B","y":"X","v":2},
                    {"x":"A","y":"Y","v":3},
                    {"x":"B","y":"Y","v":4}
                ]},
                "encoding": {
                    "x": {"field":"x"},
                    "y": {"field":"y"},
                    "color": {"field":"v","type":"quantitative"}
                }
            }"#,
            false,
        )
        .unwrap()
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_rect_oversized_label_is_rejected() {
        // VegaRect のラベルは spec.categories 経由ではなく ChartKind::VegaRect の
        // x_labels/y_labels に直接持たれる。既存 max_label_bytes 検証を通り抜けないよう
        // guard が明示的に走査することを pin する。
        let mut spec = rect_spec_2x2();
        if let crate::ir::ChartKind::VegaRect { x_labels, .. } = &mut spec.kind {
            x_labels[0] = "x".repeat(DEFAULT_MAX_LABEL_BYTES + 1);
        }
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_rect_grid_over_primitive_cap_is_rejected() {
        // x_labels.len() × y_labels.len() が categorical primitive 上限を超える
        // sparse rect(観測ペアはわずかだが distinct ラベルが膨大)を拒否する。
        // build_rect が dense に grid を確保するため、この積を先取りで押さえる。
        let mut spec = rect_spec_2x2();
        if let crate::ir::ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } = &mut spec.kind
        {
            *x_labels = (0..1001).map(|i| format!("x{i}")).collect();
            *y_labels = (0..1001).map(|i| format!("y{i}")).collect();
            // cells の形状不変条件は layout が debug_assert! で検証するが、
            // guard 側は積さえ確認できればよいので dummy 形状で OK。
            *cells = vec![vec![None; x_labels.len()]; y_labels.len()];
        }
        // 1001 × 1001 = 1,002,001 > 1,000,000
        assert!(validate_spec(&spec, &default_limits()).is_err());
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_rect_within_grid_cap_is_accepted() {
        // 通常の小さい rect は validate_spec を通る。上のテストが誤って全 VegaRect を
        // 拒否していないことを確認する回帰ガード。
        let spec = rect_spec_2x2();
        assert!(validate_spec(&spec, &default_limits()).is_ok());
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_rect_asymmetric_x_over_max_categories_is_rejected() {
        // x_labels = max_categories + 1, y_labels = 1 の非対称グリッドは
        // primitive cap (1M) 単体だと通過してしまう (100k+1 × 1 < 1M) が、
        // max_categories 単独ガードで拒否されるべき。
        let limits = default_limits();
        let n = limits.max_categories + 1;
        let mut spec = rect_spec_2x2();
        if let crate::ir::ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } = &mut spec.kind
        {
            *x_labels = (0..n).map(|i| format!("x{i}")).collect();
            *y_labels = vec!["y".to_string()];
            *cells = vec![vec![None; n]];
        }
        let err = validate_spec(&spec, &limits).unwrap_err();
        assert!(
            err.contains("x_labels"),
            "expected x_labels error, got: {err}"
        );
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_rect_asymmetric_y_over_max_categories_is_rejected() {
        // 逆方向 (y のみ肥大化) も同じく個別ガードで拒否されること。
        let limits = default_limits();
        let n = limits.max_categories + 1;
        let mut spec = rect_spec_2x2();
        if let crate::ir::ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } = &mut spec.kind
        {
            *x_labels = vec!["x".to_string()];
            *y_labels = (0..n).map(|i| format!("y{i}")).collect();
            *cells = vec![vec![None]; n];
        }
        let err = validate_spec(&spec, &limits).unwrap_err();
        assert!(
            err.contains("y_labels"),
            "expected y_labels error, got: {err}"
        );
    }

    #[cfg(feature = "vegalite")]
    #[test]
    fn vega_rect_cells_shape_mismatch_is_rejected() {
        // 直接 ChartSpec を組む callers 向けの境界。cells 行数が y_labels 数と
        // 不一致 (または各行の列数が x_labels 数と不一致) の場合、renderer の
        // debug_assert に依存せず guard で明示 Err にする。
        let mut spec = rect_spec_2x2();
        if let crate::ir::ChartKind::VegaRect {
            x_labels,
            y_labels,
            cells,
        } = &mut spec.kind
        {
            *x_labels = vec!["A".to_string(), "B".to_string()];
            *y_labels = vec!["X".to_string()];
            // 意図的な不整合: 行は 1 だが列が 1 (x_labels は 2)。
            *cells = vec![vec![None]];
        }
        let err = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(
            err.contains("cells") || err.contains("不一致"),
            "expected shape mismatch error, got: {err}"
        );
    }

    #[test]
    fn geoshape_guard_rejects_feature_vertex_and_primitive_over_limits() {
        use crate::ir::{GeoFeature, GeoGeometry, GeoProjection, GeoShape, GeoShapeStyle};

        let make_spec = |geometries: Vec<Option<GeoGeometry>>| {
            let mut spec = base_spec();
            spec.series.clear();
            spec.categories.clear();
            spec.kind = ChartKind::GeoShape {
                data: Box::new(GeoShape {
                    features: geometries
                        .into_iter()
                        .map(|geometry| GeoFeature {
                            geometry,
                            fill: None,
                        })
                        .collect(),
                    projection: GeoProjection::default(),
                    style: GeoShapeStyle::default(),
                }),
            };
            spec
        };

        let feature_spec = make_spec(vec![None, None]);
        let feature_limits = InputLimits {
            max_geo_features: 1,
            ..default_limits()
        };
        let error = validate_spec(&feature_spec, &feature_limits).unwrap_err();
        assert!(error.contains("feature count"), "unexpected error: {error}");

        let multipoint = GeoGeometry::MultiPoint(vec![[0.0, 0.0], [1.0, 1.0]]);
        let vertex_spec = make_spec(vec![Some(multipoint.clone())]);
        let vertex_limits = InputLimits {
            max_geo_vertices: 1,
            ..default_limits()
        };
        let error = validate_spec(&vertex_spec, &vertex_limits).unwrap_err();
        assert!(
            error.contains("coordinate vertex count"),
            "unexpected error: {error}"
        );

        let primitive_spec = make_spec(vec![Some(multipoint)]);
        let primitive_limits = InputLimits {
            max_geo_primitives: 1,
            ..default_limits()
        };
        let error = validate_spec(&primitive_spec, &primitive_limits).unwrap_err();
        assert!(
            error.contains("primitive count"),
            "unexpected error: {error}"
        );

        let empty_collection_spec = make_spec(vec![Some(GeoGeometry::GeometryCollection(vec![]))]);
        let empty_collection_limits = InputLimits {
            max_geo_primitives: 0,
            ..default_limits()
        };
        let error = validate_spec(&empty_collection_spec, &empty_collection_limits).unwrap_err();
        assert!(
            error.contains("primitive count"),
            "empty GeometryCollections must consume the bounded primitive budget: {error}"
        );
    }

    #[test]
    fn geoshape_guard_matches_parser_collection_depth_limit() {
        use crate::ir::{GeoFeature, GeoGeometry, GeoProjection, GeoShape, GeoShapeStyle};

        let mut geometry = GeoGeometry::GeometryCollection(Vec::new());
        for _ in 0..64 {
            geometry = GeoGeometry::GeometryCollection(vec![geometry]);
        }
        let mut spec = base_spec();
        spec.series.clear();
        spec.categories.clear();
        spec.kind = ChartKind::GeoShape {
            data: Box::new(GeoShape {
                features: vec![GeoFeature {
                    geometry: Some(geometry),
                    fill: None,
                }],
                projection: GeoProjection::default(),
                style: GeoShapeStyle::default(),
            }),
        };
        let error = validate_spec(&spec, &default_limits()).unwrap_err();
        assert!(
            error.contains("GeometryCollection nesting exceeds 64"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn wordcloud_negative_size_rejected() {
        use crate::ir::{ChartKind, WordEntry};
        let s = ChartSpec {
            kind: ChartKind::WordCloud {
                entries: vec![WordEntry {
                    text: "A".to_string(),
                    size: -5.0,
                    color: None,
                }],
                layout: crate::ir::WordCloudLayout {
                    padding: 2.0,
                    ..Default::default()
                },
            },
            series: vec![],
            categories: vec![],
            ..base_spec()
        };
        assert!(validate_spec(&s, &default_limits()).is_err());
    }

    #[test]
    fn chartjs_title_expansion_over_dimension_limit_is_rejected() {
        let json = r#"{"type":"line","data":{"labels":["A","B"],"datasets":[{"data":[1,2]}]},"options":{"plugins":{"title":{"display":true,"text":"Title","font":{"size":32768,"lineHeight":"32768px"},"padding":0}}}}"#;
        let mut spec = chartjs::parse(json, false).unwrap();
        spec.size_mode = crate::ir::SizeMode::PlotArea;
        let measurer = crate::text::TextMeasurer::new(crate::font::TEST_FONT).unwrap();
        let error = validate_spec_with_measurer(&spec, &default_limits(), &measurer).unwrap_err();
        assert!(error.contains("scene height"), "unexpected error: {error}");
        assert!(error.contains("exceeds limit"), "unexpected error: {error}");
    }
}

#[cfg(all(test, feature = "vegalite"))]
mod trail_guard_tests {
    use super::*;
    use crate::frontend::vegalite;

    fn trail_spec() -> ChartSpec {
        vegalite::parse(
            r#"{"mark":"trail","data":{"values":[{"x":"a","y":1},{"x":"b","y":2}]},"encoding":{"x":{"field":"x"},"y":{"field":"y","type":"quantitative"}}}"#,
            true,
        )
        .expect("valid trail fixture")
    }

    #[test]
    fn trail_widths_must_align_with_the_domain_and_be_in_range() {
        let mut spec = trail_spec();
        spec.series[0].trail_widths.as_mut().unwrap().pop();
        let error = validate_spec(&spec, &InputLimits::default()).unwrap_err();
        assert!(
            error.contains("trail width count"),
            "unexpected error: {error}"
        );

        let mut spec = trail_spec();
        spec.series[0].trail_widths.as_mut().unwrap()[0] = f64::NAN;
        assert!(validate_spec(&spec, &InputLimits::default()).is_ok());
        spec.series[0].trail_widths.as_mut().unwrap()[0] = f64::INFINITY;
        let error = validate_spec(&spec, &InputLimits::default()).unwrap_err();
        assert!(
            error.contains("trail widths must be finite"),
            "unexpected error: {error}"
        );

        let mut spec = trail_spec();
        spec.series[0].trail_widths.as_mut().unwrap()[0] = 4.1;
        let error = validate_spec(&spec, &InputLimits::default()).unwrap_err();
        assert!(
            error.contains("trail widths must be between 1 and 4"),
            "unexpected error: {error}"
        );
    }
}
