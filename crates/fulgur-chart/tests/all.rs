//! The integration tests, linked as one binary.
//!
//! Cargo would otherwise link every file in this directory into a binary of its own, which
//! took most of the CI time. `autotests` is off in `Cargo.toml`, so a new test file runs only
//! once it has a `mod` line here; `every_test_file_is_registered` fails when one is missing.
//!
//! Run one file with `cargo test -p fulgur-chart --test all <file>::`.

mod support;

mod chart_size;
mod chartjs_annotation;
mod chartjs_arc_borders;
mod chartjs_aspect_ratio;
mod chartjs_auto_padding;
mod chartjs_bar_base_skipped;
mod chartjs_boxplot_log;
mod chartjs_category_autoskip;
mod chartjs_category_offset;
mod chartjs_colors_plugin;
mod chartjs_dataset_clip;
mod chartjs_dataset_hidden;
mod chartjs_elements;
mod chartjs_floating_bars;
mod chartjs_layout_padding;
mod chartjs_legend_layout;
mod chartjs_line_cap_join;
mod chartjs_log_x_rotation;
mod chartjs_log_zero;
mod chartjs_miter_limit;
mod chartjs_mixed_log_scale;
mod chartjs_monotone;
mod chartjs_null_options;
mod chartjs_object_data;
mod chartjs_point_arrays;
mod chartjs_point_geometry;
mod chartjs_point_markers;
mod chartjs_radar_points;
mod chartjs_radial_scale;
mod chartjs_root_text;
mod chartjs_scatter_stepped;
mod chartjs_stacked_scale_range;
mod chartjs_tension_curves;
mod chartjs_tick_fraction_digits;
mod frontend_chartjs;
mod frontend_chartjs_category_window;
mod frontend_value;
mod frontend_vegalite;
mod frontend_vegalite_aggregate_ops;
mod frontend_vegalite_arc;
mod frontend_vegalite_axis;
mod frontend_vegalite_axis_conditions;
mod frontend_vegalite_axis_config;
mod frontend_vegalite_axis_labels;
mod frontend_vegalite_composition;
mod frontend_vegalite_data;
mod frontend_vegalite_dates;
mod frontend_vegalite_detail;
mod frontend_vegalite_field_titles;
mod frontend_vegalite_formats;
mod frontend_vegalite_ignored;
mod frontend_vegalite_interpolate;
mod frontend_vegalite_legend;
mod frontend_vegalite_mark;
mod frontend_vegalite_missing;
mod frontend_vegalite_point_channels;
mod frontend_vegalite_point_scale;
mod frontend_vegalite_scale;
mod frontend_vegalite_scale_config;
mod frontend_vegalite_shape;
mod frontend_vegalite_sort;
mod frontend_vegalite_stack_order;
mod frontend_vegalite_stroke_dash;
mod frontend_vegalite_text_format;
mod frontend_vegalite_timeunit;
mod frontend_vegalite_transform;
mod frontend_vegalite_view;
mod golden_png;
mod guard_style_bounds;
mod inspect_model;
mod line_robustness;
mod opaque_bg_no_partial_alpha;
mod render_api_guards;
mod render_axis_display;
mod render_axis_grace;
mod render_axis_include_bounds;
mod render_axis_label_align;
mod render_axis_label_mirror;
mod render_axis_label_rotation;
mod render_axis_reverse;
mod render_axis_styling;
mod render_axis_tick_font;
mod render_axis_tick_padding;
mod render_axis_ticks_major;
mod render_axis_title_metrics;
mod render_bar;
mod render_bubble;
mod render_chartjs_financial;
mod render_chartjs_hbar_x_top;
mod render_chartjs_time_axis;
mod render_chartjs_titles;
mod render_datalabels;
mod render_gauge;
mod render_gradient;
mod render_legend;
mod render_line;
mod render_line_chartjs_parity;
mod render_matrix;
mod render_mixed;
mod render_pie;
mod render_polar_area;
mod render_progress;
mod render_radar;
mod render_sankey;
mod render_scatter;
mod render_sparkline;
mod render_stacked_bar;
mod render_theme;
mod render_treemap;
mod render_vega_area;
mod render_vega_rect;
mod render_vegalite_axis_look;
mod render_vegalite_axis_options;
mod render_vegalite_axis_ticks;
mod render_vegalite_axis_titles;
mod render_vegalite_bar_measures;
mod render_vegalite_bar_rows;
mod render_vegalite_bin;
mod render_vegalite_boxplot;
mod render_vegalite_color_bins;
mod render_vegalite_color_dates;
mod render_vegalite_color_paths;
mod render_vegalite_color_scale;
mod render_vegalite_composed_legend;
mod render_vegalite_composition;
mod render_vegalite_error_mark;
mod render_vegalite_free_path;
mod render_vegalite_geoshape;
mod render_vegalite_gradient_legend;
mod render_vegalite_hollow_bars;
mod render_vegalite_image;
mod render_vegalite_legend;
mod render_vegalite_linear_paths;
mod render_vegalite_maps;
mod render_vegalite_mark_defaults;
mod render_vegalite_mark_looks;
mod render_vegalite_number_bins;
mod render_vegalite_official_examples;
mod render_vegalite_path_rows;
mod render_vegalite_places;
mod render_vegalite_range_config;
mod render_vegalite_ranged;
mod render_vegalite_rule;
mod render_vegalite_sort_sources;
mod render_vegalite_stack_modes;
mod render_vegalite_temporal_line;
mod render_vegalite_text;
mod render_vegalite_tick;
mod render_vegalite_tick_labels;
mod render_vegalite_trail;
mod render_vegalite_view_box;
mod render_wordcloud;
mod vegalite_autosize;
mod vegalite_category_positions;
mod vegalite_class_scales;
mod vegalite_composition_frame;
mod vegalite_composition_guards;
mod vegalite_disabled;
mod vegalite_error_mark_looks;
mod vegalite_facet;
mod vegalite_frame;
mod vegalite_legend_config;
mod vegalite_mark_guards;
mod vegalite_path_overlays_and_gradients;
mod vegalite_repeat;
mod vegalite_scale_range;
mod vegalite_shape_scale;
mod vegalite_shared_size;
mod vegalite_sources;
mod vegalite_time_bars;
mod vegalite_view_config;

/// A test with neither a `mod` line here nor a `[[test]]` entry would silently never run.
/// Covers both layouts Cargo discovers by itself: `tests/<name>.rs` and `tests/<name>/main.rs`.
#[test]
fn every_test_file_is_registered() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    let modules: Vec<&str> = include_str!("all.rs").lines().collect();
    let is_target = |file: &str| manifest.contains(&format!("path = \"tests/{file}\""));
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(root.join("tests")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap();
        let (file, is_module) = if path.join("main.rs").is_file() {
            (format!("{name}/main.rs"), false)
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let line = format!("mod {name};");
            (format!("{name}.rs"), modules.contains(&line.as_str()))
        } else {
            continue;
        };
        if !is_module && !is_target(&file) {
            missing.push(file);
        }
    }
    missing.sort();
    assert!(
        missing.is_empty(),
        "never run; add `mod <name>;` to tests/all.rs or a `[[test]]` entry to Cargo.toml: {missing:?}"
    );
}
