//! Vertices of Vega-Lite `line`, `area` and `trail` paths.
//!
//! Vega-Lite draws one vertex per record. Records are ordered by their position on x and,
//! where they share it, stay in data order; only an explicit `aggregate` merges them.

/// One record of a path. A missing value or trail size is NaN.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PathRow {
    pub category: usize,
    pub value: f64,
    pub size: f64,
}

/// The vertices of one series, in drawing order.
#[derive(Debug, Default)]
pub(super) struct PathVertices {
    pub values: Vec<f64>,
    pub sizes: Vec<f64>,
    /// Categories without a record, which the path passes over (one entry per category).
    pub absent: Vec<bool>,
    /// Category of each vertex, or empty when `values` holds one entry per category.
    pub row_categories: Vec<usize>,
}

/// Order the records of a path. The categories without a record become zeros if
/// `fill_absent`; else the path passes over them.
pub(super) fn path_vertices(
    mut rows: Vec<PathRow>,
    category_count: usize,
    fill_absent: bool,
) -> PathVertices {
    // Stable: records of one category keep the data order.
    rows.sort_by_key(|row| row.category);
    if rows
        .windows(2)
        .all(|pair| pair[0].category != pair[1].category)
    {
        let mut vertices = PathVertices {
            values: vec![if fill_absent { 0.0 } else { f64::NAN }; category_count],
            sizes: vec![f64::NAN; category_count],
            absent: vec![!fill_absent; category_count],
            row_categories: Vec::new(),
        };
        for row in rows {
            vertices.values[row.category] = row.value;
            vertices.sizes[row.category] = row.size;
            vertices.absent[row.category] = false;
        }
        return vertices;
    }
    if fill_absent {
        let mut present = vec![false; category_count];
        for row in &rows {
            present[row.category] = true;
        }
        rows.extend(
            present
                .iter()
                .enumerate()
                .filter(|(_, present)| !**present)
                .map(|(category, _)| PathRow {
                    category,
                    value: 0.0,
                    size: f64::NAN,
                }),
        );
        rows.sort_by_key(|row| row.category);
    }
    PathVertices {
        values: rows.iter().map(|row| row.value).collect(),
        sizes: rows.iter().map(|row| row.size).collect(),
        absent: Vec::new(),
        row_categories: rows.iter().map(|row| row.category).collect(),
    }
}

/// Record that `series` has several vertices in some category.
pub(super) fn set_row_categories(series: &mut crate::ir::Series, rows: Vec<usize>) {
    if !rows.is_empty() {
        super::missing::line_style(series).row_categories = rows;
    }
}
