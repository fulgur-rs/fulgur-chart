//! radar(レーダー)チャート。極座標でカテゴリをスポークに割り当て、系列ごとに
//! 多角形を重ねる。軸・グリッドは多角形状(chart.js 既定)。`common::compute` は
//! 直交カテゴリ x を前提とするため使わず、pie.rs と同様に自前でタイトル・凡例・
//! 極座標ジオメトリを構築する。

use super::common;
use crate::ir::{ChartSpec, Color, LegendPos};
use crate::num::fmt_num;
use crate::scale::nice_ticks;
use crate::scene::{Anchor, Prim, Scene};
use crate::text::TextMeasurer;
use std::f64::consts::PI;
use std::fmt::Write;

/// 頂点マーカー(点)の半径。
const MARKER_R: f64 = 3.0;
/// 円の外接半径に対する使用率(軸ラベルの余白を残す)。
const RADIUS_RATIO: f64 = 0.8;
/// カテゴリラベルを外周からどれだけ離すか(px)。
const LABEL_OFFSET: f64 = 12.0;

pub fn build(spec: &ChartSpec, m: &TextMeasurer) -> Scene {
    let mut items: Vec<Prim> = Vec::new();

    let ink = spec.theme.text_color;
    let label_font = spec.theme.font_size;

    let legend_title = common::legend_title(spec);
    // 凡例の有無(系列ベース: Top/Bottom/Left/Right かつ名前付き系列またはタイトルあり)。
    let has_legend = matches!(
        spec.legend,
        LegendPos::Top | LegendPos::Bottom | LegendPos::Left | LegendPos::Right
    ) && (spec.series.iter().any(|s| !s.name.is_empty())
        || legend_title.is_some());

    // 1. タイトル。
    let title_band = if spec.title.is_some() {
        common::TITLE_BAND
    } else {
        0.0
    };
    if let Some(title) = &spec.title {
        items.push(Prim::Text {
            x: spec.width / 2.0,
            y: common::OUTER_PAD + common::TITLE_FONT,
            size: common::TITLE_FONT,
            anchor: Anchor::Middle,
            fill: ink,
            content: title.clone(),
            rotate_deg: None,
        });
    }

    // 2. 凡例の帯を確保(系列ベース)。
    let legend_font = common::legend_label_font_size(&spec.legend_options, label_font);
    let legend_height = common::legend_horizontal_band_height(
        &spec.legend_options,
        label_font,
        legend_title.is_some(),
    );
    let legend_top = if has_legend && spec.legend == LegendPos::Top {
        legend_height
    } else {
        0.0
    };
    let legend_bottom = if has_legend && spec.legend == LegendPos::Bottom {
        legend_height
    } else {
        0.0
    };
    let mut series_names: Vec<String> = spec.series.iter().map(|s| s.name.clone()).collect();
    series_names.extend(legend_title.map(str::to_owned));
    let legend_left = if has_legend && spec.legend == LegendPos::Left {
        common::legend_band_width_vertical_styled(
            m,
            &series_names,
            legend_font,
            &spec.legend_options,
        )
    } else {
        0.0
    };
    let legend_right = if has_legend && spec.legend == LegendPos::Right {
        common::legend_band_width_vertical_styled(
            m,
            &series_names,
            legend_font,
            &spec.legend_options,
        )
    } else {
        0.0
    };

    // 2a. 凡例(Top/Bottom: 横並び、系列別)。draw_frame の横並び実装に倣う。
    if has_legend && matches!(spec.legend, LegendPos::Top | LegendPos::Bottom) {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|series| (series.name.clone(), series.fill_at(0)))
            .collect();
        let legend_cy = if spec.legend == LegendPos::Top {
            common::OUTER_PAD + title_band + legend_height / 2.0
        } else {
            spec.height - common::OUTER_PAD - legend_height / 2.0
        };
        common::draw_horizontal_legend(
            &mut items,
            &entries,
            legend_title,
            spec.width,
            legend_cy,
            label_font,
            ink,
            m,
            &spec.legend_options,
        );
    }

    // 2b. 凡例(Left/Right: 縦並び、系列別)。
    if has_legend && matches!(spec.legend, LegendPos::Left | LegendPos::Right) {
        let entries: Vec<(String, Color)> = spec
            .series
            .iter()
            .map(|s| (s.name.clone(), s.fill_at(0)))
            .collect();
        let band_w = if spec.legend == LegendPos::Left {
            legend_left
        } else {
            legend_right
        };
        let band_x = if spec.legend == LegendPos::Left {
            common::OUTER_PAD
        } else {
            spec.width - common::OUTER_PAD - band_w
        };
        let area_top = common::OUTER_PAD + title_band + legend_top;
        let area_bottom = spec.height - common::OUTER_PAD - legend_bottom;
        common::draw_vertical_legend_styled(
            &mut items,
            &entries,
            legend_title,
            band_x,
            area_top,
            area_bottom,
            ink,
            label_font,
            &spec.legend_options,
            Some(m),
        );
    }

    // 3. プロット(円)領域。タイトル・凡例を除いた残り。
    let area_top = common::OUTER_PAD + title_band + legend_top;
    let area_bottom = spec.height - common::OUTER_PAD - legend_bottom;
    let area_left = common::OUTER_PAD + legend_left;
    let area_right = spec.width - common::OUTER_PAD - legend_right;
    let cx = (area_left + area_right) / 2.0;
    let cy = (area_top + area_bottom) / 2.0;
    let radius =
        ((area_right - area_left).min(area_bottom - area_top) / 2.0 * RADIUS_RATIO).max(0.0);

    let n = spec.categories.len();
    if n == 0 || radius <= 0.0 {
        // スポークが無い/領域が無い → タイトル・凡例のみの有効 SVG を返す。
        return Scene {
            width: spec.width,
            height: spec.height,
            items,
        };
    }

    // 各スポークの角度(上始点・時計回り。SVG は y 下向きなので sin が下方向に効き時計回り)。
    let angle = |i: usize| -PI / 2.0 + i as f64 * (2.0 * PI / n as f64);

    // 4. 値スケール。radial_axis があれば min/max/suggested*/beginAtZero を反映する。
    //    無ければ従来通り nice_ticks(0.0, max_val) — snapshot 破壊回避。
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    let mut max_val = 0.0_f64;
    for ser in &spec.series {
        for &v in &ser.values {
            if v.is_finite() {
                if v < data_min {
                    data_min = v;
                }
                if v > data_max {
                    data_max = v;
                }
                if v >= 0.0 && v > max_val {
                    max_val = v;
                }
            }
        }
    }
    // `max_val` は既存 default パス用 (0 で床止め、byte-identical 維持)。
    // radial_axis 経路には `data_max` を渡す: 有限データが無いときに 0 ではなく
    // NEG_INFINITY となり、`resolve_radial_domain` が片側 `suggested*` を
    // 暫定レンジとして拾えるようにするため。radar は負値を parse 時に拒否するので、
    // データがある場合の data_max と max_val は一致する。

    // rr_lo / rr_hi は「値→半径」マッピングに使う raw ドメイン。
    //
    // ドメインは「側ごと」に硬さが違う。`min` / `max` が明示された側は hard bound として
    // raw 値をそのまま使い (Codex Fix 5: `max: 95` が nice.max=100 に丸められて
    // データ最大値が外周に届かなくなるバグの回避)、明示されていない側 —— 自動計算のみ、
    // または `suggested*` によって広げられただけの側 —— は従来通り nice_ticks の
    // 丸めた境界を使う (Codex Fix 11: `min: 0` だけ指定したとき data [95,95,95] が
    // 0..95 になってしまい、既定の 0..100 から不必要にズレる問題の回避)。
    //
    // radial_axis 無し時は既存の byte-identical パスを維持するため nice.min / nice.max を使う。
    let (nice, rr_lo, rr_hi) = if let Some(ra) = &spec.radial_axis {
        // ドメイン解決は polar_area と共有する (common::resolve_radial_domain)。
        let (lo, hi) = common::resolve_radial_domain(ra, data_min, data_max);
        // nice_ticks は外側へ丸める (nice.min <= lo かつ nice.max >= hi) ため、
        // 自動側に採用してもデータがクリップされることはない。
        let n = nice_ticks(lo, hi, 10);
        let rr_lo = if ra.min.is_some() { lo } else { n.min };
        let rr_hi = if ra.max.is_some() { hi } else { n.max };
        (n, rr_lo, rr_hi)
    } else {
        // 既存 default: byte-identical を維持。
        let n = nice_ticks(0.0, max_val, 10);
        let (mn, mx) = (n.min, n.max);
        (n, mn, mx)
    };
    // 値→半径。縮退 (幅 0) は中心へ落とす。
    // span が f64 で表現できないほど広いドメインでも比率が壊れないよう
    // common::radial_ratio を使う (hard bound を書き換えずに済む)。
    let rr = |v: f64| -> f64 { common::radial_ratio(v, rr_lo, rr_hi) * radius };

    // 5. グリッド(多角形状)。tick レベルごとに n 頂点を結ぶ閉多角形を描く。
    //
    // 先に描画する半径を集める。tick 由来のリングに加え、hard な `max` が
    // nice tick 上に無い場合は外周の境界リングを補う必要があるため。
    let mut ring_radii: Vec<f64> = Vec::new();
    for &t in &nice.ticks {
        // ドメイン上端を超える tick は描かない。rr() のクランプで外周リングが
        // 二重に重なるのを防ぐ。
        if t > rr_hi {
            continue;
        }
        let r = rr(t);
        // 半径 0 に潰れるリング (t <= rr_lo) は描かない。
        //
        // これは従来の `t <= 0.0` スキップを一般化したもの。default パス
        // (radial_axis == None) では rr_lo == nice.min == 0 なので
        // `r <= 0` ⟺ `t <= 0` となり厳密に等価 → 既存 snapshot は不変。
        // 一方 radial_axis 経路で `min: -10, max: 10` のようにドメインが負を含む場合、
        // 負および 0 の tick も正の半径へ写るため、従来は丸ごと落ちていた内側の
        // グリッドリングとゼロ境界が描かれるようになる。
        if r <= 0.0 {
            continue;
        }
        ring_radii.push(r);
    }
    // hard な `max` がちょうど nice tick に乗らない場合、上の `t > rr_hi` で
    // 外側の tick が落ちるため外周に境界リングが無くなる
    // (例 `min:0, max:95` → ticks は 100 まであるが 100 は落ち、最外周が 90 になる)。
    // 設定した最大値の位置にグリッド境界を補う。
    // default パスでは rr_hi == nice.max が必ず tick に含まれるので影響しない。
    if spec.radial_axis.as_ref().is_some_and(|ra| ra.max.is_some()) {
        let tol = f64::EPSILON * rr_hi.abs().max(1.0);
        if !nice.ticks.iter().any(|t| (*t - rr_hi).abs() <= tol) {
            let r = rr(rr_hi);
            if r > 0.0 {
                ring_radii.push(r);
            }
        }
    }
    for r in ring_radii {
        let mut d = String::new();
        for i in 0..n {
            let a = angle(i);
            let x = cx + r * a.cos();
            let y = cy + r * a.sin();
            let cmd = if i == 0 { 'M' } else { 'L' };
            write!(d, "{} {} {} ", cmd, fmt_num(x), fmt_num(y)).unwrap();
        }
        d.push('Z');
        items.push(Prim::Path {
            d,
            fill: None,
            stroke: Some(spec.theme.grid_color),
            stroke_width: 1.0,
        });
    }

    // スポーク線(中心→各外周頂点)。
    for i in 0..n {
        let a = angle(i);
        items.push(Prim::Line {
            x1: cx,
            y1: cy,
            x2: cx + radius * a.cos(),
            y2: cy + radius * a.sin(),
            stroke: spec.theme.grid_color,
            stroke_width: 1.0,
            dash: Vec::new(),
        });
    }

    // 6. 系列(重ねる多角形)。Chart.js は最後のデータセットから描くので、先頭が最前面になる。
    for ser in spec.series.iter().rev() {
        let verts: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let v = ser.values.get(i).copied().unwrap_or(0.0);
                let v = if v.is_finite() { v } else { 0.0 };
                let a = angle(i);
                let r = rr(v);
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();

        // 多角形(閉path)。半透明塗り + 系列ストローク。
        let mut d = String::new();
        for (i, (x, y)) in verts.iter().enumerate() {
            let cmd = if i == 0 { 'M' } else { 'L' };
            write!(d, "{} {} {} ", cmd, fmt_num(*x), fmt_num(*y)).unwrap();
        }
        d.push('Z');
        let Some(style) = ser.line_style.as_deref().filter(|style| style.chartjs) else {
            items.push(Prim::Path {
                d,
                fill: Some(ser.fill_at(0)),
                stroke: Some(ser.stroke_at(0)),
                stroke_width: ser.stroke_width,
            });
            // 頂点マーカー。
            for (x, y) in &verts {
                items.push(Prim::Circle {
                    cx: *x,
                    cy: *y,
                    r: MARKER_R,
                    fill: ser.stroke_at(0),
                    stroke: ser.stroke_at(0),
                    stroke_width: 0.0,
                });
            }
            continue;
        };

        // Chart.js radar datasets: the fill, then the closed line with the dataset's line
        // options, then the points with their own options (like a line dataset).
        let line_width = style.line_width.unwrap_or(ser.stroke_width);
        items.push(Prim::Path {
            d: d.clone(),
            fill: Some(ser.fill_at(0)),
            stroke: None,
            stroke_width: 0.0,
        });
        let line_start = items.len();
        if style.show_line && line_width > 0.0 {
            if style.border_dash.is_empty() {
                items.push(Prim::Path {
                    d,
                    fill: None,
                    stroke: Some(ser.stroke_at(0)),
                    stroke_width: line_width,
                });
            } else {
                items.push(Prim::StyledPath {
                    d,
                    stroke: ser.stroke_at(0),
                    stroke_width: line_width,
                    dash: style.border_dash.clone(),
                    dash_offset: style.border_dash_offset,
                });
            }
        }
        common::wrap_line_cap_join(&mut items, line_start, Some(style));
        for (index, &(x, y)) in verts.iter().enumerate() {
            // Chart.js skips the point of a missing or non-numeric value.
            if !ser.values.get(index).is_some_and(|value| value.is_finite()) {
                continue;
            }
            let radius = ser.marker_radius_at(index).unwrap_or(MARKER_R);
            if radius.is_nan() || radius <= 0.0 {
                continue;
            }
            common::chartjs_point_marker(
                &mut items,
                x,
                y,
                radius,
                ser.marker_fill_at(index),
                ser.marker_stroke_at(index),
                ser.marker_border_width_at(index),
                ser.marker_style_at(index),
                ser.marker_rotation_at(index),
            );
        }
    }

    // 7. カテゴリ(軸)ラベル。各スポーク外端の少し外側に描く。
    let label_r = radius + LABEL_OFFSET;
    for (i, cat) in spec.categories.iter().enumerate() {
        if cat.is_empty() {
            continue;
        }
        let a = angle(i);
        let lx = cx + label_r * a.cos();
        let ly = cy + label_r * a.sin();
        // アンカーは角度の cos で決める(右半=Start, 左半=End, 上下付近=Middle)。
        let c = a.cos();
        let anchor = if c > 0.1 {
            Anchor::Start
        } else if c < -0.1 {
            Anchor::End
        } else {
            Anchor::Middle
        };
        items.push(Prim::Text {
            x: lx,
            y: ly + label_font * common::TEXT_BASELINE_RATIO,
            size: label_font,
            anchor,
            fill: ink,
            content: cat.clone(),
            rotate_deg: None,
        });
    }

    Scene {
        width: spec.width,
        height: spec.height,
        items,
    }
}
