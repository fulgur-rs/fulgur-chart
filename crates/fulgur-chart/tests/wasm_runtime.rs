//! wasm32-unknown-unknown ランタイム検証。
//!
//! 目的: 「ビルドが通る」だけでなく、実際に wasm 上で SVG/PNG を生成し、
//! フォントロードとラスタライズが wasm ランタイムで panic せず動くこと、
//! および決定論が保たれることを確認する。同一テストを native(`#[test]`)と
//! wasm(`#[wasm_bindgen_test]`)の両方で走らせる。
//!
//! ## このプロジェクトの決定論の前提（重要）
//! - SVG は cross-platform で byte 決定的。`render_*` のスナップショット(insta)が全 OS の
//!   CI マトリクスで exact 一致して green なのが根拠。SVG は全プラットフォーム共通で exact
//!   比較してよい。
//! - PNG(tiny-skia ラスタライズ)は浮動小数/AA のプラットフォーム差があり、native 間でも byte
//!   一致しない(`golden_png.rs` がピクセル許容差で比較している理由)。よって PNG の exact byte
//!   比較は同一プラットフォーム間でしか成立しない。全 OS 共通テストでは「有効な PNG・期待寸法」
//!   までを検証し、exact 比較は wasm 限定テストに隔離する(CI の wasm ジョブは
//!   ubuntu=linux-x86_64 なので ubuntu native と byte 一致する)。OS 跨ぎの視覚一致は
//!   `golden_png.rs` の許容差比較が担保する。
//!
//! 実行:
//!   native: cargo test -p fulgur-chart --test wasm_runtime
//!   wasm:   wasm-pack test --node crates/fulgur-chart --test wasm_runtime

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test;

use fulgur_chart::font::DEFAULT_FONT;
use fulgur_chart::frontend::chartjs;
#[cfg(feature = "vegalite")]
use fulgur_chart::frontend::vegalite;
#[cfg(feature = "vegalite")]
use fulgur_chart::ir::VegaCompositionNode;
use fulgur_chart::raster_direct::{render_chart_to_png_default, render_chart_to_webp};
use fulgur_chart::render::render_chart;

/// 依存なしの決定論的ハッシュ(FNV-1a 64bit)。
/// Pixel size the layout reports for `spec` at scale 1.
#[cfg(feature = "vegalite")]
fn reported_pixels(spec: &fulgur_chart::ir::ChartSpec) -> (u32, u32) {
    let measurer = fulgur_chart::text::TextMeasurer::new(DEFAULT_FONT).unwrap();
    fulgur_chart::layout::chart_size(spec, &measurer).pixel_dimensions(1.0)
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// 軸・ラベル・棒(=テキストグリフ輪郭 + 塗り)を含む非自明な spec。
/// bar チャートは超越関数(sin/cos)を経由しないため SVG は f64 演算 + 文字列化のみで
/// 決定的になり、cross-platform で byte 一致する。
fn sample_spec() -> fulgur_chart::ir::ChartSpec {
    let json = r#"{
        "type": "bar",
        "data": {
            "labels": ["Mon", "Tue", "Wed", "Thu"],
            "datasets": [{
                "label": "Sales",
                "backgroundColor": "rgba(54, 162, 235, 0.7)",
                "borderColor": "rgb(54, 162, 235)",
                "data": [12, 19, 7, 15]
            }]
        },
        "options": {"maintainAspectRatio": false}
    }"#;
    chartjs::parse(json, false).expect("spec parses")
}

#[cfg(feature = "vegalite")]
#[cfg(feature = "geo")]
fn sample_geoshape_spec() -> fulgur_chart::ir::ChartSpec {
    vegalite::parse(
        include_str!("../../../examples/specs/vegalite_geoshape.json"),
        true,
    )
    .expect("geoshape fixture parses")
}

#[cfg(feature = "vegalite")]
fn sample_boxplot_spec() -> fulgur_chart::ir::ChartSpec {
    vegalite::parse(
        include_str!("../../../examples/specs/vegalite-boxplot.json"),
        true,
    )
    .expect("boxplot fixture parses")
}

#[cfg(feature = "vegalite")]
fn sample_image_spec() -> fulgur_chart::ir::ChartSpec {
    vegalite::parse(
        include_str!("../../../examples/specs/vegalite-image.json"),
        true,
    )
    .expect("image fixture parses")
}

#[cfg(feature = "vegalite")]
fn sample_text_spec() -> fulgur_chart::ir::ChartSpec {
    vegalite::parse(
        include_str!("../../../examples/specs/vegalite_text.json"),
        true,
    )
    .expect("text fixture parses")
}

#[cfg(feature = "vegalite")]
fn sample_tick_spec() -> fulgur_chart::ir::ChartSpec {
    vegalite::parse(
        include_str!("../../../examples/specs/vegalite-tick.json"),
        true,
    )
    .expect("tick fixture parses")
}

#[cfg(feature = "vegalite")]
fn composition_examples() -> [(&'static str, &'static str); 2] {
    [
        (
            "vegalite-layer",
            include_str!("../../../examples/specs/vegalite-layer.json"),
        ),
        (
            "vegalite-nested-concat",
            include_str!("../../../examples/specs/vegalite-nested-concat.json"),
        ),
    ]
}

#[cfg(feature = "vegalite")]
fn composition_leaf_count(node: &VegaCompositionNode) -> usize {
    match node {
        VegaCompositionNode::Unit(_) => 1,
        VegaCompositionNode::Layer(layer) => {
            layer.children.iter().map(composition_leaf_count).sum()
        }
        VegaCompositionNode::Concat(concat) => {
            concat.children.iter().map(composition_leaf_count).sum()
        }
    }
}

const PNG_SCALE: f32 = 2.0;
const PNG_SIGNATURE: &[u8; 8] = &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];
// デフォルト 800x450 を PNG_SCALE 倍した寸法。
const PNG_WIDTH: u32 = 1600;
const PNG_HEIGHT: u32 = 900;

/// Recursive composition parsing accepts both checked-in examples through the native/WASM API.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_composition_examples_parse_in_native_and_wasm() {
    for (name, json) in composition_examples() {
        let spec = vegalite::parse(json, true)
            .unwrap_or_else(|error| panic!("{name} composition example did not parse: {error}"));
        let fulgur_chart::ir::ChartKind::VegaComposition(root) = &spec.kind else {
            panic!("{name} must parse to recursive composition IR");
        };
        let expected_leaves = if name == "vegalite-layer" { 2 } else { 4 };
        assert_eq!(composition_leaf_count(root), expected_leaves, "{name}");
        if name == "vegalite-nested-concat" {
            assert!(
                matches!(root.as_ref(), VegaCompositionNode::Concat(root) if root.layout.is_column())
            );
            let VegaCompositionNode::Concat(vconcat) = root.as_ref() else {
                unreachable!()
            };
            assert!(matches!(
                &vconcat.children[0],
                VegaCompositionNode::Concat(row) if row.layout.is_row()
            ));
            assert!(matches!(vconcat.children[1], VegaCompositionNode::Unit(_)));
        }
    }
}

/// Composition examples use the same deterministic SVG path on native and WASM.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_composition_svg_is_deterministic() {
    for (name, json) in composition_examples() {
        let spec = vegalite::parse(json, true)
            .unwrap_or_else(|error| panic!("{name} composition example did not parse: {error}"));
        let svg = render_chart(&spec);
        assert_eq!(
            svg,
            render_chart(&spec),
            "{name} SVG should be deterministic"
        );
        let expected = match name {
            "vegalite-layer" => (5_053, 0x8d54_d989_eb0c_a81d),
            "vegalite-nested-concat" => (13_840, 0x8f1b_36de_642e_c69b),
            _ => unreachable!("composition fixture list is fixed"),
        };
        assert_eq!(
            (svg.len(), fnv1a(svg.as_bytes())),
            expected,
            "{name} SVG must match the checked native/WASM reference bytes"
        );
        assert!(svg.starts_with("<svg"), "{name} did not render SVG");
        assert!(
            svg.contains("<path") || svg.contains("<rect"),
            "{name} has no marks"
        );
        let lower = svg.to_ascii_lowercase().replace("dominant-baseline", "");
        assert!(
            !lower.contains("nan") && !lower.contains("inf"),
            "{name}: {svg}"
        );
    }
}

/// Composition PNGs decode with the dimensions reported by their recursively composed scenes.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_composition_png_is_valid_on_native_and_wasm() {
    for (name, json) in composition_examples() {
        let spec = vegalite::parse(json, true)
            .unwrap_or_else(|error| panic!("{name} composition example did not parse: {error}"));
        let png = render_chart_to_png_default(&spec, 1.0)
            .unwrap_or_else(|error| panic!("{name} PNG render failed: {error}"));
        assert_eq!(&png[..8], PNG_SIGNATURE, "{name} PNG signature is invalid");
        let pixmap = tiny_skia::Pixmap::decode_png(&png)
            .unwrap_or_else(|error| panic!("{name} PNG failed to decode: {error}"));
        assert_eq!(
            (pixmap.width(), pixmap.height()),
            reported_pixels(&spec),
            "{name} PNG dimensions must match the composed view"
        );
    }
}

/// Unsupported descendants keep stable paths in both strict and permissive parser modes.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_composition_errors_are_path_qualified_on_native_and_wasm() {
    let unsupported = r#"{
      "vconcat":[{"layer":[{"mark":"bar","transform":[{"fold":["x"]}]}]}]
    }"#;
    for strict in [false, true] {
        let error = vegalite::parse(unsupported, strict).unwrap_err();
        assert!(
            error.contains("vconcat[0].layer[0].transform"),
            "strict={strict}: {error}"
        );
    }

    let image = vegalite::parse(
        r#"{
          "hconcat":[
            {"mark":{"type":"image","width":12,"height":8},"data":{"values":[{"x":1,"y":2,"src":"https://example.test/a.png"}]},"encoding":{"x":{"field":"x","type":"quantitative"},"y":{"field":"y","type":"quantitative"},"url":{"field":"src"}}}
          ]
        }"#,
        true,
    )
    .expect("composed image spec parses");
    let error = render_chart_to_png_default(&image, 1.0).unwrap_err();
    assert!(
        error.contains("image marks") && error.contains("SVG"),
        "{error}"
    );
}

// SVG は cross-platform 決定的なので全プラットフォーム共通の期待値。
// (native の linux-x86_64 で観測。SVG の決定論は insta スナップショットが全 OS で実証。)
const SVG_LEN: usize = 5154;
const SVG_HASH: u64 = 0x7d64_33a3_5fce_c4b7;

// PNG の exact 期待値は wasm32 と linux-x86_64 native の同一レンダリング環境用。
// それ以外の native では cfg で除外する
// (dead_code 警告回避)。
// 既定圧縮 Balanced(fdeflate + 適応フィルタ)での値。Fast/High に既定を変えた場合は再生成すること。
#[cfg(any(
    target_arch = "wasm32",
    all(target_os = "linux", target_arch = "x86_64")
))]
const PNG_LEN_LINUX_X86: usize = 44302;
#[cfg(any(
    target_arch = "wasm32",
    all(target_os = "linux", target_arch = "x86_64")
))]
const PNG_HASH_LINUX_X86: u64 = 0xed14_549a_03e3_d3af;

/// SVG: 全プラットフォーム共通で exact byte 一致を検証(cross-platform 決定的)。
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn svg_is_byte_identical_across_platforms() {
    let svg = render_chart(&sample_spec());
    assert!(svg.starts_with("<svg"), "出力が SVG ではない");
    assert_eq!(svg.len(), SVG_LEN, "SVG 長が期待値と不一致");
    assert_eq!(
        fnv1a(svg.as_bytes()),
        SVG_HASH,
        "SVG byte が期待値と不一致(cross-platform 決定論の破れ)"
    );
}

/// PNG: 全プラットフォーム共通の不変条件。wasm ランタイムでラスタライズが panic せず
/// 完走し、有効な PNG と期待寸法を返すこと。浮動小数差を主張しないので OS 跨ぎでも安全。
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn png_renders_validly_on_every_platform() {
    let png = render_chart_to_png_default(&sample_spec(), PNG_SCALE).expect("PNG 生成成功");
    assert_eq!(&png[..8], PNG_SIGNATURE, "PNG シグネチャ不正");
    let pix = tiny_skia::Pixmap::decode_png(&png).expect("生成 PNG がデコード可能");
    assert_eq!(
        (pix.width(), pix.height()),
        (PNG_WIDTH, PNG_HEIGHT),
        "PNG 寸法が期待値と不一致"
    );
}

#[cfg(feature = "vegalite")]
#[cfg(feature = "geo")]
/// Vega-Lite GeoJSON uses the shared native/WASM projection, path and raster pipelines.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn geoshape_svg_and_png_render_validly_and_deterministically() {
    let spec = sample_geoshape_spec();
    let svg = render_chart(&spec);
    let svg_again = render_chart(&spec);
    assert_eq!(svg, svg_again, "geoshape SVG should be deterministic");
    assert!(svg.contains("<path") && svg.contains("d=\"M "));
    assert!(!svg.contains("NaN") && !svg.contains("inf"));

    let png = render_chart_to_png_default(&spec, 1.0).expect("geoshape PNG 生成成功");
    let png_again = render_chart_to_png_default(&spec, 1.0).expect("geoshape PNG 生成成功(2回目)");
    assert_eq!(png, png_again, "geoshape PNG should be deterministic");
    assert_eq!(&png[..8], PNG_SIGNATURE);
    let image = tiny_skia::Pixmap::decode_png(&png).expect("生成 PNG がデコード可能");
    // The 480x280 view plus 5 px of padding, the 17 px title above it and the legend beside it.
    assert_eq!((image.width(), image.height()), (548, 307));
}

/// Image URLs pass through the same synchronous SVG path on native and WASM; raster output is rejected.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn image_mark_emits_svg_references_and_rejects_raster_output() {
    let spec = sample_image_spec();
    let svg = render_chart(&spec);
    assert_eq!(svg.matches("<image ").count(), 2);
    assert!(svg.contains("href=\"data:image/svg+xml,"));

    let png_error = render_chart_to_png_default(&spec, 1.0).unwrap_err();
    assert!(png_error.contains("image marks") && png_error.contains("SVG"));
    let webp_error = render_chart_to_webp(&spec, 1.0, DEFAULT_FONT).unwrap_err();
    assert!(webp_error.contains("image marks") && webp_error.contains("SVG"));
}

#[cfg(feature = "vegalite")]
#[cfg(feature = "geo")]
/// Projection failures travel back as render errors in native and WASM builds.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn geoshape_projection_errors_are_returned_on_every_platform() {
    let spec = vegalite::parse(
        r#"{
            "mark":"geoshape",
            "data":{"values":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[2,0]}}]},
            "encoding":{},
            "projection":{"type":"identity","scale":1.7976931348623157e308}
        }"#,
        true,
    )
    .expect("geoshape spec parses");
    let error = fulgur_chart::render::render_chart_with_limits(
        &spec,
        &fulgur_chart::guard::InputLimits::default(),
    )
    .expect_err("non-finite projected coordinates should be a render error");
    assert!(error.contains("non-finite"), "{error}");
}

#[cfg(feature = "vegalite")]
fn error_mark_fixtures() -> [(&'static str, &'static str); 4] {
    [
        (
            "vegalite-errorbar-raw",
            include_str!("../../../examples/specs/vegalite-errorbar-raw.json"),
        ),
        (
            "vegalite-errorbar-preaggregated",
            include_str!("../../../examples/specs/vegalite-errorbar-preaggregated.json"),
        ),
        (
            "vegalite-errorband-raw",
            include_str!("../../../examples/specs/vegalite-errorband-raw.json"),
        ),
        (
            "vegalite-errorband-preaggregated",
            include_str!("../../../examples/specs/vegalite-errorband-preaggregated.json"),
        ),
    ]
}

/// Error mark examples parse and use the same Scene geometry on native and wasm32.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn error_mark_examples_render_svg_and_png_deterministically() {
    for (name, json) in error_mark_fixtures() {
        let spec = vegalite::parse(json, true)
            .unwrap_or_else(|error| panic!("{name} error mark example did not parse: {error}"));
        let svg = render_chart(&spec);
        let svg_again = render_chart(&spec);
        assert_eq!(svg, svg_again, "{name} SVG should be deterministic");
        assert!(svg.starts_with("<svg"), "{name} did not render SVG");
        let lower_svg = svg.to_ascii_lowercase().replace("dominant-baseline", "");
        assert!(
            !lower_svg.contains("nan") && !lower_svg.contains("inf"),
            "{name} SVG contains a non-finite coordinate"
        );
        if name.contains("errorbar") {
            assert!(
                svg.contains("<line"),
                "{name} has no errorbar line geometry"
            );
        } else {
            assert!(
                svg.contains("d=\"M "),
                "{name} has no errorband path geometry"
            );
        }

        let png = render_chart_to_png_default(&spec, 1.0)
            .unwrap_or_else(|error| panic!("{name} PNG render failed: {error}"));
        let png_again = render_chart_to_png_default(&spec, 1.0)
            .unwrap_or_else(|error| panic!("{name} PNG rerender failed: {error}"));
        assert_eq!(png, png_again, "{name} PNG should be deterministic");
        assert_eq!(&png[..8], PNG_SIGNATURE, "{name} PNG signature is invalid");
        let pixmap = tiny_skia::Pixmap::decode_png(&png)
            .unwrap_or_else(|error| panic!("{name} PNG failed to decode: {error}"));
        assert_eq!(
            (pixmap.width(), pixmap.height()),
            reported_pixels(&spec),
            "{name} PNG dimensions are invalid"
        );
    }
}

/// Vega-Lite rule marks use the shared native/WASM Scene geometry.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_rule_example_renders_deterministic_svg_and_png() {
    let spec = vegalite::parse(
        include_str!("../../../examples/specs/vegalite-rule.json"),
        true,
    )
    .expect("rule example parses");
    let svg = render_chart(&spec);
    assert_eq!(svg, render_chart(&spec), "rule SVG should be deterministic");
    assert!(
        svg.contains("<line"),
        "rule SVG should contain line geometry"
    );
    let lower_svg = svg.to_ascii_lowercase().replace("dominant-baseline", "");
    assert!(!lower_svg.contains("nan") && !lower_svg.contains("inf"));

    let png = render_chart_to_png_default(&spec, 1.0).expect("rule PNG should render");
    assert_eq!(png, render_chart_to_png_default(&spec, 1.0).unwrap());
    assert_eq!(&png[..8], PNG_SIGNATURE);
    let image = tiny_skia::Pixmap::decode_png(&png).expect("rule PNG should decode");
    // A 480x280 view plus its axes and legend.
    assert_eq!((image.width(), image.height()), (620, 339));
}

/// Tick marks use the same deterministic Scene renderer on native and WASM.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_tick_example_renders_deterministic_svg_and_png() {
    let spec = sample_tick_spec();
    let svg = render_chart(&spec);
    assert_eq!(svg, render_chart(&spec), "tick SVG should be deterministic");
    assert!(
        svg.contains("<rect"),
        "tick SVG should contain rectangle marks"
    );
    assert!(
        svg.contains(r##"fill="#4c78a8""##),
        "tick color missing: {svg}"
    );

    let png = render_chart_to_png_default(&spec, 1.0).expect("tick PNG should render");
    assert_eq!(png, render_chart_to_png_default(&spec, 1.0).unwrap());
    assert_eq!(&png[..8], PNG_SIGNATURE);
    let image = tiny_skia::Pixmap::decode_png(&png).expect("tick PNG should decode");
    // A 480x280 view plus its axes.
    assert_eq!((image.width(), image.height()), (520, 322));
}

/// Vega-Lite boxplot example uses the shared native/WASM statistics and Scene path.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_boxplot_example_renders_deterministic_svg_and_png() {
    let spec = sample_boxplot_spec();
    let svg = render_chart(&spec);
    let svg_again = render_chart(&spec);
    assert_eq!(svg, svg_again, "boxplot SVG should be deterministic");
    assert!(svg.starts_with("<svg"), "boxplot did not render SVG");
    assert!(svg.contains("<rect"), "boxplot has no box geometry");
    assert!(svg.contains("<line"), "boxplot has no whisker geometry");
    assert!(svg.contains("<circle"), "boxplot has no outlier geometry");
    let lower_svg = svg.to_ascii_lowercase().replace("dominant-baseline", "");
    assert!(
        !lower_svg.contains("nan") && !lower_svg.contains("inf"),
        "boxplot SVG contains a non-finite coordinate"
    );

    let png = render_chart_to_png_default(&spec, 1.0).expect("boxplot PNG 生成成功");
    let png_again = render_chart_to_png_default(&spec, 1.0).expect("boxplot PNG 生成成功(2回目)");
    assert_eq!(png, png_again, "boxplot PNG should be deterministic");
    assert_eq!(&png[..8], PNG_SIGNATURE, "boxplot PNG signature is invalid");
    let pixmap = tiny_skia::Pixmap::decode_png(&png).expect("boxplot PNG decodes");
    assert_eq!(
        (pixmap.width(), pixmap.height()),
        (612, 362),
        "boxplot example dimensions are invalid"
    );
}

/// Boxplot grid opacity and dashed outliers pass through the shared native/WASM render path.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_boxplot_applies_grid_opacity_and_outlier_dash() {
    let json = r##"{"width":320,"height":220,"config":{"axis":{"gridOpacity":0.25}},"mark":{"type":"boxplot","outliers":{"stroke":"red","strokeDash":[2,1]}},"data":{"values":[{"value":1},{"value":2},{"value":3},{"value":4},{"value":100}]},"encoding":{"y":{"field":"value","type":"quantitative"}}}"##;
    let spec = vegalite::parse(json, true).expect("styled boxplot spec parses");
    let svg = render_chart(&spec);
    assert!(
        svg.contains(r#"stroke-dasharray="2 1""#),
        "WASM/native SVG must retain outlier strokeDash: {svg}"
    );
    assert!(
        svg.contains(r#"stroke-opacity="0.25""#),
        "WASM/native SVG must apply config.axis.gridOpacity: {svg}"
    );

    let png = render_chart_to_png_default(&spec, 1.0).expect("styled boxplot PNG renders");
    assert_eq!(
        &png[..8],
        PNG_SIGNATURE,
        "styled boxplot PNG signature is invalid"
    );
    let alternate_json = json.replace("[2,1]", "[1,2]");
    let alternate_spec = vegalite::parse(&alternate_json, true).expect("alternate dash parses");
    let alternate_png =
        render_chart_to_png_default(&alternate_spec, 1.0).expect("alternate boxplot PNG renders");
    assert_ne!(
        png, alternate_png,
        "changing the outlier dash pattern must change native/WASM raster output"
    );
}

/// Text labels use the same layout and deterministic native/WASM SVG and PNG paths.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_text_example_renders_deterministic_svg_and_png() {
    let spec = sample_text_spec();
    let svg = render_chart(&spec);
    let svg_again = render_chart(&spec);
    assert_eq!(svg, svg_again, "text SVG should be deterministic");
    assert!(
        svg.contains(">North</text>"),
        "text label is missing: {svg}"
    );
    assert!(svg.contains("dominant-baseline=\"central\""));
    assert!(
        !svg.contains("NaN") && !svg.contains("inf"),
        "SVG contains a non-finite number: {svg}"
    );

    let png = render_chart_to_png_default(&spec, 1.0).expect("text PNG renders");
    let png_again = render_chart_to_png_default(&spec, 1.0).expect("text PNG rerenders");
    assert_eq!(png, png_again, "text PNG should be deterministic");
    assert_eq!(&png[..8], PNG_SIGNATURE, "text PNG signature is invalid");
    let pixmap = tiny_skia::Pixmap::decode_png(&png).expect("text PNG decodes");
    // A 480x280 view plus its axes.
    assert_eq!((pixmap.width(), pixmap.height()), (586, 344));
}

/// Unsupported text inputs and resource limits return the same parser/guard errors on native and WASM.
#[cfg(feature = "vegalite")]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn vegalite_text_rejections_match_on_native_and_wasm() {
    let unsupported = r#"{"mark":"text","data":{"values":[{"x":"A","y":1,"label":"North"}]},"encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"},"text":{"field":"label","value":"North"}}}"#;
    let non_strict_error = vegalite::parse(unsupported, false).unwrap_err();
    let strict_error = vegalite::parse(unsupported, true).unwrap_err();
    assert_eq!(non_strict_error, strict_error);
    assert!(non_strict_error.contains("text mark"), "{non_strict_error}");

    let spec = sample_text_spec();
    let limits = fulgur_chart::guard::InputLimits {
        max_total_data_points: 3,
        ..Default::default()
    };
    let error = fulgur_chart::render::render_chart_with_limits(&spec, &limits)
        .expect_err("text mark point limit should be enforced before layout");
    assert!(error.contains("text point count 4"), "{error}");
}

/// PNG: wasm32 と linux-x86_64 native で、linux-x86_64 の期待 byte と一致することを検証する。
/// CI の wasm ジョブは ubuntu で走るため、ubuntu native と同一ビットになる。
/// tiny-skia の浮動小数差は OS 跨ぎで出るため、この exact 比較は上記対象に限定する。
/// OS 跨ぎの視覚一致は `golden_png.rs` の許容差比較が担保する。
#[cfg(any(
    target_arch = "wasm32",
    all(target_os = "linux", target_arch = "x86_64")
))]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn png_is_byte_identical_to_linux_x86_native() {
    let png = render_chart_to_png_default(&sample_spec(), PNG_SCALE).expect("PNG 生成成功");
    assert_eq!(
        png.len(),
        PNG_LEN_LINUX_X86,
        "PNG 長が linux-x86 native と不一致"
    );
    assert_eq!(
        fnv1a(&png),
        PNG_HASH_LINUX_X86,
        "PNG byte が linux-x86 native と不一致"
    );
}

/// stamp cache 経路(>=128 均一マーカー)を通す非自明な scatter spec(200 点)。
/// per-point 色/半径を持たないため全マーカーが stamp 化される(run=200 >= 閾値 128)。
fn sample_stamp_spec() -> fulgur_chart::ir::ChartSpec {
    let pts: Vec<String> = (0..200)
        .map(|i| format!(r#"{{"x":{},"y":{}}}"#, i, (i * 37 + 13) % 100))
        .collect();
    let json = format!(
        r#"{{"type":"scatter","options":{{"maintainAspectRatio":false}},"data":{{"datasets":[{{"label":"d","data":[{}]}}]}}}}"#,
        pts.join(",")
    );
    chartjs::parse(&json, false).expect("stamp spec parses")
}

/// stamp 経路の PNG: 全プラットフォーム共通の不変条件。wasm でラスタライズが panic せず
/// 完走し、有効な PNG・期待寸法を返し、かつ同一入力で 2 回 byte 一致(決定的)であること。
/// stamp build は既存 fill_path と同エンジン、blit は整数演算なので決定論は保たれる。
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn stamp_png_renders_validly_and_deterministically() {
    let spec = sample_stamp_spec();
    let png = render_chart_to_png_default(&spec, PNG_SCALE).expect("stamp PNG 生成成功");
    let png2 = render_chart_to_png_default(&spec, PNG_SCALE).expect("stamp PNG 生成成功(2回目)");
    assert_eq!(
        png, png2,
        "stamp 経路 PNG が決定的でない(同一入力で byte 不一致)"
    );
    assert_eq!(&png[..8], PNG_SIGNATURE, "PNG シグネチャ不正");
    let pix = tiny_skia::Pixmap::decode_png(&png).expect("生成 PNG がデコード可能");
    assert_eq!(
        (pix.width(), pix.height()),
        (PNG_WIDTH, PNG_HEIGHT),
        "stamp PNG 寸法が期待値と不一致"
    );
}

// stamp 経路 PNG の linux-x86 native 期待値(既存 PNG_*_LINUX_X86 と同じ理由で wasm 限定)。
// linux-x86_64 native で生成。既定圧縮 Balanced。圧縮設定や stamp 既定(B/閾値)を変えたら再生成。
#[cfg(target_arch = "wasm32")]
const STAMP_PNG_LEN_LINUX_X86: usize = 134205;
#[cfg(target_arch = "wasm32")]
const STAMP_PNG_HASH_LINUX_X86: u64 = 0x144e_8a84_16c0_03ae;

/// stamp 経路の PNG が linux-x86 native と byte 一致(wasm=ubuntu と native の決定論)。
/// stamp build(fill_path) + 整数 blit が wasm でも native と同一ビットを生むことを担保する。
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen_test]
fn stamp_png_byte_identical_to_linux_x86_native() {
    let png =
        render_chart_to_png_default(&sample_stamp_spec(), PNG_SCALE).expect("stamp PNG 生成成功");
    assert_eq!(
        png.len(),
        STAMP_PNG_LEN_LINUX_X86,
        "stamp PNG 長が linux-x86 native と不一致"
    );
    assert_eq!(
        fnv1a(&png),
        STAMP_PNG_HASH_LINUX_X86,
        "stamp PNG byte が linux-x86 native と不一致"
    );
}

/// stamp 経路は WebP でも踏まれる(`render_chart_to_webp` も `scene_to_pixmap` を共有)。
/// WebP の stamp 出力が wasm で panic せず完走し、有効な WebP を返し、かつ同一入力で
/// 2 回 byte 一致(決定的)であることを検証する。WebP の cross-platform byte 一致は
/// PNG 同様 OS 跨ぎでは成立しない(別途 golden が担保)ため、ここでは同一プラットフォーム
/// 上の決定性に絞る。
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn stamp_webp_renders_validly_and_deterministically() {
    let spec = sample_stamp_spec();
    let a = render_chart_to_webp(&spec, PNG_SCALE, DEFAULT_FONT).expect("stamp WebP 生成成功");
    let b =
        render_chart_to_webp(&spec, PNG_SCALE, DEFAULT_FONT).expect("stamp WebP 生成成功(2回目)");
    assert_eq!(
        a, b,
        "stamp 経路 WebP が決定的でない(同一入力で byte 不一致)"
    );
    // RIFF コンテナ + WEBP fourcc は予備チェック。
    assert!(a.len() > 12, "WebP が短すぎる");
    assert_eq!(&a[0..4], b"RIFF", "WebP RIFF ヘッダ不正");
    assert_eq!(&a[8..12], b"WEBP", "WebP fourcc 不正");
    // 実デコードまで行い、ヘッダだけ正しい壊れた WebP を弾く
    // (png_renders_validly_on_every_platform と同様の round-trip 検証)。
    let img = image::load_from_memory_with_format(&a, image::ImageFormat::WebP)
        .expect("生成 WebP がデコード可能")
        .to_rgba8();
    assert_eq!(
        (img.width(), img.height()),
        (PNG_WIDTH, PNG_HEIGHT),
        "WebP 寸法が期待値と不一致"
    );
}

/// Chart.js title/subtitle shared layout survives the wasm32 SVG and direct-raster paths.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn chartjs_title_subtitle_render_through_wasm() {
    let json = r##"{
        "type":"bar",
        "data":{"labels":["A","B","C"],"datasets":[{"data":[3,2,1]}]},
        "options":{"plugins":{
            "title":{"display":true,"text":["WASM title line one","WASM title line two"],"color":"#123456","font":{"size":20,"weight":"700"},"padding":0},
            "subtitle":{"display":true,"text":"WASM subtitle","align":"end","position":"bottom","color":"#654321","font":{"size":12},"padding":0}
        }}
    }"##;
    let spec = chartjs::parse(json, false).expect("WASM title spec parses");

    let svg = render_chart(&spec);
    assert!(svg.contains("WASM title line one"));
    assert!(svg.contains("WASM title line two"));
    assert!(svg.contains("WASM subtitle"));
    assert!(svg.contains("fill=\"#123456\""));
    assert!(svg.contains("fill=\"#654321\""));

    let png = render_chart_to_png_default(&spec, 1.0).expect("WASM title PNG renders");
    assert_eq!(
        &png[..8],
        PNG_SIGNATURE,
        "WASM title PNG signature is invalid"
    );
    let pixmap = tiny_skia::Pixmap::decode_png(&png).expect("WASM title PNG decodes");
    assert_eq!(
        (pixmap.width(), pixmap.height()),
        (800, 400),
        "WASM title PNG is the 2:1 canvas in the default 800×450 container"
    );
}
