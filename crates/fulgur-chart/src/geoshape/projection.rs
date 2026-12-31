use crate::ir::{
    GeoFeature, GeoGeometry, GeoProjection, GeoProjectionType, GeoShape, GeoShapeStyle,
};
use crate::num::fmt_num;
use crate::scene::ClipRect;
use d3_geo_rs::Transform;
use d3_geo_rs::projection::{
    Build, BuilderTrait, CenterSet, ClipAngleAdjust, ClipAngleSet, PrecisionAdjust,
    PrecisionBypass, Projector, RawBase, RotateSet, ScaleGet, ScaleSet, TranslateGet, TranslateSet,
};
use d3_geo_rs::stream::{Stream, Streamable};
use geo_types::{
    Coord, Geometry, GeometryCollection, LineString, MultiLineString, MultiPoint, MultiPolygon,
    Point, Polygon,
};
use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;

const MAX_PROJECTED_GEO_VERTICES: usize = 1_000_000;
const MAX_PROJECTED_GEO_PRIMITIVES: usize = 1_000_000;
pub(crate) const MAX_GEOSHAPE_PATH_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_PROJECTION_PRECISION: f64 = std::f64::consts::FRAC_1_SQRT_2;
const MAX_PRECISION_FIT_ITERATIONS: usize = 8;
const PRECISION_FIT_SAFETY_FACTOR: f64 = 0.95;

#[derive(Clone, Debug, PartialEq)]
struct ProjectionBudget {
    vertices: Rc<Cell<usize>>,
    primitives: Rc<Cell<usize>>,
    max_primitives: usize,
    max_vertices: usize,
    /// The vertices computed only to see how a polygon meets the parts of `albersUsa`.
    examined: Rc<Cell<usize>>,
}

impl Default for ProjectionBudget {
    fn default() -> Self {
        Self::with_primitive_limit(MAX_PROJECTED_GEO_PRIMITIVES)
    }
}

impl ProjectionBudget {
    fn with_primitive_limit(max_primitives: usize) -> Self {
        Self {
            vertices: Rc::new(Cell::new(0)),
            primitives: Rc::new(Cell::new(0)),
            max_primitives: max_primitives.min(MAX_PROJECTED_GEO_PRIMITIVES),
            max_vertices: MAX_PROJECTED_GEO_VERTICES,
            examined: Rc::new(Cell::new(0)),
        }
    }

    /// A budget for shapes that are not drawn yet: each part of `albersUsa` looks at all of them.
    fn for_clipping(&self) -> Self {
        Self {
            vertices: Rc::clone(&self.examined),
            primitives: Rc::new(Cell::new(0)),
            max_primitives: usize::MAX,
            max_vertices: MAX_PROJECTED_GEO_VERTICES * ALBERS_USA.len(),
            examined: Rc::clone(&self.examined),
        }
    }

    fn add_vertex(&self) -> Result<(), String> {
        let count = self.vertices.get();
        if count >= self.max_vertices {
            return Err(format!(
                "projected coordinate vertex count exceeds limit {}",
                self.max_vertices
            ));
        }
        self.vertices.set(count + 1);
        Ok(())
    }

    fn add_primitive(&self) -> Result<(), String> {
        let count = self.primitives.get();
        if count >= self.max_primitives {
            return Err(format!(
                "projected primitive count exceeds limit {} (max_geo_primitives)",
                self.max_primitives
            ));
        }
        self.primitives.set(count + 1);
        Ok(())
    }
}

/// One projected feature. Its subpaths retain polygon fill eligibility for mixed collections.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectedFeature {
    pub geometries: Vec<ProjectedGeometry>,
    pub fill: Option<crate::ir::Color>,
    pub clip: Option<ClipRect>,
}

/// A projected path or point; path coordinates stay as f64 until Scene creation.
#[derive(Clone, Debug, PartialEq)]
pub enum ProjectedGeometry {
    Path {
        subpaths: Vec<Vec<[f64; 2]>>,
        fillable: bool,
    },
    Point {
        x: f64,
        y: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum RawProjectedGeometry {
    Path {
        subpaths: Vec<Vec<[f64; 2]>>,
        fillable: bool,
    },
    Point([f64; 2]),
}

/// Endpoint for d3-geo's clipping/resampling pipeline.
#[derive(Clone, Debug, Default, PartialEq)]
struct GeoPathEndpoint {
    output: Vec<RawProjectedGeometry>,
    current_line: Vec<[f64; 2]>,
    polygon_rings: Vec<Vec<[f64; 2]>>,
    in_polygon: bool,
    in_line: bool,
    error: Option<String>,
    budget: ProjectionBudget,
}

impl Stream for GeoPathEndpoint {
    type EP = Self;
    type T = f64;

    fn endpoint(&mut self) -> &mut Self::EP {
        self
    }

    fn line_start(&mut self) {
        self.current_line.clear();
        self.in_line = true;
    }

    fn point(&mut self, point: &Coord<f64>, _marker: Option<u8>) {
        if self.error.is_some() {
            return;
        }
        if !point.x.is_finite() || !point.y.is_finite() {
            self.error = Some(format!(
                "projection produced a non-finite coordinate ({}, {})",
                point.x, point.y
            ));
            return;
        }
        if let Err(error) = self.budget.add_vertex() {
            self.error = Some(error);
            return;
        }
        let point = [point.x, point.y];
        if self.in_line {
            self.current_line.push(point);
        } else {
            if let Err(error) = self.budget.add_primitive() {
                self.error = Some(error);
                return;
            }
            self.output.push(RawProjectedGeometry::Point(point));
        }
    }

    fn line_end(&mut self) {
        self.in_line = false;
        let line = std::mem::take(&mut self.current_line);
        if self.error.is_some() {
            return;
        }
        if self.in_polygon {
            if !line.is_empty() {
                self.polygon_rings.push(line);
            }
        } else if line.len() >= 2 {
            if let Err(error) = self.budget.add_primitive() {
                self.error = Some(error);
                return;
            }
            self.output.push(RawProjectedGeometry::Path {
                subpaths: vec![line],
                fillable: false,
            });
        }
    }

    fn polygon_start(&mut self) {
        self.in_polygon = true;
        self.polygon_rings.clear();
    }

    fn polygon_end(&mut self) {
        self.in_polygon = false;
        if self.error.is_some() {
            self.polygon_rings.clear();
            return;
        }
        if self.polygon_rings.is_empty() {
            return;
        }
        if let Err(error) = self.budget.add_primitive() {
            self.error = Some(error);
            return;
        }
        // The clipper can emit fully visible holes during ring_end, before it emits a
        // clipped shell at polygon_end. Source rings are normalized before projection,
        // so preserve the winding the clipping stream gives us rather than assigning
        // shell/hole roles from output order.
        self.output.push(RawProjectedGeometry::Path {
            subpaths: std::mem::take(&mut self.polygon_rings),
            fillable: true,
        });
    }
}

fn normalize_ring_winding(ring: &mut [[f64; 2]], positive: bool) {
    if ring.len() < 3 {
        return;
    }
    let area = ring
        .iter()
        .zip(ring.iter().cycle().skip(1))
        .take(ring.len())
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>();
    if (area > 0.0) != positive {
        ring.reverse();
    }
}

fn signed_spherical_ring_area(ring: &[[f64; 2]]) -> f64 {
    let Some(first) = ring.first() else {
        return 0.0;
    };
    if ring.len() < 3 {
        return 0.0;
    }

    let latitude_from_south_pole =
        |latitude: f64| latitude.to_radians() / 2.0 + std::f64::consts::FRAC_PI_4;
    let first_lambda = first[0].to_radians();
    let first_phi = latitude_from_south_pole(first[1]);
    let (mut sin_phi0, mut cos_phi0) = first_phi.sin_cos();
    let mut lambda0 = first_lambda;
    let mut area = 0.0;

    // Match d3-geo's spherical area accumulator. Unlike planar shoelace area,
    // this keeps the ring orientation stable when longitude wraps at ±180°.
    for point in ring.iter().skip(1).chain(std::iter::once(first)) {
        let lambda = point[0].to_radians();
        let phi = latitude_from_south_pole(point[1]);
        let d_lambda = lambda - lambda0;
        let sd_lambda = if d_lambda >= 0.0 { 1.0 } else { -1.0 };
        let ad_lambda = d_lambda.abs();
        let (ad_lambda_sin, ad_lambda_cos) = ad_lambda.sin_cos();
        let (sin_phi, cos_phi) = phi.sin_cos();
        let k = sin_phi0 * sin_phi;
        let u = cos_phi0 * cos_phi + k * ad_lambda_cos;
        let v = k * sd_lambda * ad_lambda_sin;
        area += v.atan2(u);
        lambda0 = lambda;
        sin_phi0 = sin_phi;
        cos_phi0 = cos_phi;
    }
    area
}

fn normalize_geojson_ring_roles(rings: &mut [Vec<[f64; 2]>]) {
    for (index, ring) in rings.iter_mut().enumerate() {
        // d3-geo's spherical polygon stream expects positive spherical winding
        // for exterior rings and negative winding for holes.
        let area = signed_spherical_ring_area(ring);
        let should_be_positive = index == 0;
        if area.is_finite() && area != 0.0 && (area > 0.0) != should_be_positive {
            ring.reverse();
        }
    }
}

/// Moves the ends of edges along a meridian apart by far less than a pixel. `d3_geo_rs` takes
/// such an edge for one that crosses a clip circle of more than 90 degrees if its other half,
/// on the far side of the globe, does.
fn bend_meridians(geometry: &GeoGeometry) -> GeoGeometry {
    const STEP: f64 = 1.0e-4;
    let line = |points: &Vec<[f64; 2]>| {
        let mut points = points.clone();
        let last = points.len().saturating_sub(1);
        for index in 1..last {
            let (before, after) = (points[index - 1][0], points[last][0]);
            let is_close = |longitude: f64| {
                (longitude - before).abs() < STEP
                    || index + 1 == last && (longitude - after).abs() < STEP
            };
            // Two steps get clear of both ends.
            for _ in 0..3 {
                if is_close(points[index][0]) {
                    points[index][0] += STEP * 1.01;
                }
            }
        }
        points
    };
    let lines = |lines: &Vec<Vec<[f64; 2]>>| lines.iter().map(line).collect();
    match geometry {
        GeoGeometry::LineString(points) => GeoGeometry::LineString(line(points)),
        GeoGeometry::MultiLineString(parts) => GeoGeometry::MultiLineString(lines(parts)),
        GeoGeometry::Polygon(rings) => GeoGeometry::Polygon(lines(rings)),
        GeoGeometry::MultiPolygon(polygons) => {
            GeoGeometry::MultiPolygon(polygons.iter().map(lines).collect())
        }
        GeoGeometry::GeometryCollection(parts) => {
            GeoGeometry::GeometryCollection(parts.iter().map(bend_meridians).collect())
        }
        points => points.clone(),
    }
}

/// Project all features using one fit computed from the complete input collection.
pub fn project_features(
    shape: &GeoShape,
    viewport: ClipRect,
) -> Result<Vec<ProjectedFeature>, String> {
    project_features_with_primitive_limit(shape, viewport, MAX_PROJECTED_GEO_PRIMITIVES)
}

pub(crate) fn project_features_with_primitive_limit(
    shape: &GeoShape,
    viewport: ClipRect,
    max_geo_primitives: usize,
) -> Result<Vec<ProjectedFeature>, String> {
    project_and_fit(shape, viewport, max_geo_primitives).map(|(projected, _)| projected)
}

/// The place of a map in a view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GeoFit {
    pub scale: f64,
    pub translate: [f64; 2],
    /// The width and the height of what the map is fitted to, where nothing sets its size.
    pub content: Option<[f64; 2]>,
}

fn project_and_fit(
    shape: &GeoShape,
    viewport: ClipRect,
    max_geo_primitives: usize,
) -> Result<(Vec<ProjectedFeature>, GeoFit), String> {
    let requested_precision = shape
        .projection
        .precision
        .unwrap_or(DEFAULT_PROJECTION_PRECISION);
    if !requested_precision.is_finite() || requested_precision < 0.0 {
        return Err("projection precision must be finite and non-negative".to_string());
    }

    let mut backend_precision = requested_precision;
    for _ in 0..MAX_PRECISION_FIT_ITERATIONS {
        let (projected, fit_factor, fit) = project_features_with_precision(
            shape,
            viewport,
            backend_precision,
            max_geo_primitives,
        )?;
        if shape.projection.projection_type == GeoProjectionType::Identity
            || fit_factor == 0.0
            || backend_precision * fit_factor <= requested_precision
        {
            return Ok((projected, fit));
        }
        backend_precision = requested_precision / fit_factor * PRECISION_FIT_SAFETY_FACTOR;
        if !backend_precision.is_finite() || backend_precision <= 0.0 {
            return Err("effective projection precision is too small to represent".to_string());
        }
    }
    Err("projection precision did not converge after fitting".to_string())
}

fn project_features_with_precision(
    shape: &GeoShape,
    viewport: ClipRect,
    backend_precision: f64,
    max_geo_primitives: usize,
) -> Result<(Vec<ProjectedFeature>, f64, GeoFit), String> {
    if !viewport.x.is_finite()
        || !viewport.y.is_finite()
        || !viewport.w.is_finite()
        || !viewport.h.is_finite()
        || viewport.w < 0.0
        || viewport.h < 0.0
    {
        return Err("geoshape viewport must have finite non-negative dimensions".to_string());
    }

    let mut projection = shape.projection.clone();
    projection.precision = Some(backend_precision);
    let budget = ProjectionBudget::with_primitive_limit(max_geo_primitives);
    let mut projected = Vec::with_capacity(shape.features.len());
    let mut default_scale = None;
    let mut default_translate = None;
    for feature in &shape.features {
        let mut geometries = Vec::new();
        if let Some(geometry) = &feature.geometry {
            let output =
                project_geometry(&projection, ProjectionInput::Geometry(geometry), &budget)?;
            if default_scale.is_none() {
                default_scale = Some(output.default_scale);
                default_translate = Some(output.default_translate);
            }
            geometries = output.geometries;
        }
        projected.push(ProjectedFeature {
            geometries: geometries
                .into_iter()
                .map(ProjectedGeometry::from_raw)
                .collect(),
            fill: feature.fill,
            clip: None,
        });
    }

    let Some(default_scale) = default_scale else {
        return Ok((projected, 1.0, unfitted(&projection, viewport, 1.0)));
    };
    let default_translate = default_translate.unwrap_or([0.0, 0.0]);
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for feature in &projected {
        for geometry in &feature.geometries {
            match geometry {
                ProjectedGeometry::Path { subpaths, .. } => {
                    for [x, y] in subpaths.iter().flatten() {
                        extend_bounds(&mut bounds, *x, *y);
                    }
                }
                ProjectedGeometry::Point { x, y } => extend_bounds(&mut bounds, *x, *y),
            }
        }
    }
    if !bounds[0].is_finite() {
        // Vega computes no numbers for a map without anything to fit.
        let is_fitted = projection.scale.is_none() && projection.translate.is_none();
        let scale = if is_fitted { f64::NAN } else { default_scale };
        return Ok((projected, 1.0, unfitted(&projection, viewport, scale)));
    }

    // Vega-Lite fits a projection only if the spec says nothing about its place.
    let auto_scale = projection.scale.is_none() && projection.translate.is_none();
    let factor = if auto_scale {
        // d3's `fitExtent` over the whole view, as Vega-Lite asks: neither the outline nor
        // a point's radius leaves room.
        let available_width = viewport.w;
        let available_height = viewport.h;
        let width = bounds[2] - bounds[0];
        let height = bounds[3] - bounds[1];
        let x_factor = if width > 0.0 {
            available_width / width
        } else {
            f64::INFINITY
        };
        let y_factor = if height > 0.0 {
            available_height / height
        } else {
            f64::INFINITY
        };
        x_factor.min(y_factor).min(1.0e9)
    } else {
        projection.scale.unwrap_or(default_scale) / default_scale
    };
    if !factor.is_finite() || factor < 0.0 {
        return Err("projection scale must be finite and non-negative".to_string());
    }
    let mut fit = unfitted(&projection, viewport, default_scale * factor);
    if auto_scale {
        fit.translate = [0, 1].map(|side| {
            let origin = [viewport.x, viewport.y][side];
            let middle = (bounds[side] + bounds[side + 2]) / 2.0;
            origin + [viewport.w, viewport.h][side] / 2.0
                - (middle - default_translate[side]) * factor
        });
        fit.content = Some([0, 1].map(|side| (bounds[side + 2] - bounds[side]) * factor));
    }
    let fitted_translate = fit.translate;
    let clip = projection_clip(projection.clip_extent, viewport);
    for feature in &mut projected {
        for geometry in &mut feature.geometries {
            match geometry {
                ProjectedGeometry::Path { subpaths, .. } => {
                    for point in subpaths.iter_mut().flatten() {
                        point[0] = (point[0] - default_translate[0]) * factor + fitted_translate[0];
                        point[1] = (point[1] - default_translate[1]) * factor + fitted_translate[1];
                        if !point[0].is_finite() || !point[1].is_finite() {
                            return Err("projection produced a non-finite coordinate".to_string());
                        }
                    }
                }
                ProjectedGeometry::Point { x, y } => {
                    *x = (*x - default_translate[0]) * factor + fitted_translate[0];
                    *y = (*y - default_translate[1]) * factor + fitted_translate[1];
                    if !x.is_finite() || !y.is_finite() {
                        return Err("projection produced a non-finite coordinate".to_string());
                    }
                }
            }
        }
        feature.clip = clip;
    }
    Ok((projected, factor, fit))
}

/// The place that the spec gives a map, or d3's `scale` in the middle of the view.
fn unfitted(projection: &GeoProjection, viewport: ClipRect, scale: f64) -> GeoFit {
    let [x, y] = projection
        .translate
        .unwrap_or([viewport.w / 2.0, viewport.h / 2.0]);
    GeoFit {
        scale,
        translate: [viewport.x + x, viewport.y + y],
        content: None,
    }
}

/// The place of a map of all `features` in a view of this `size`.
pub(crate) fn fit_projection(
    features: Vec<GeoFeature>,
    projection: &GeoProjection,
    [width, height]: [f64; 2],
    max_geo_primitives: usize,
) -> Result<GeoFit, String> {
    let viewport = ClipRect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: height,
    };
    if projection.scale.is_some() || projection.translate.is_some() {
        let scale = match projection.scale {
            Some(scale) => scale,
            None => project_places(projection, &[])?.default_scale,
        };
        return Ok(unfitted(projection, viewport, scale));
    }
    let shape = GeoShape {
        features,
        projection: projection.clone(),
        style: GeoShapeStyle::default(),
    };
    let (_, mut fit) = project_and_fit(&shape, viewport, max_geo_primitives)?;
    if fit.content == Some([0.0, 0.0]) {
        // A single place has no scale, and Vega computes no numbers then.
        fit.scale = f64::NAN;
    }
    Ok(fit)
}

/// Where a fitted map has these longitudes and latitudes. Places that it does not have are not
/// numbers.
pub(crate) fn project_points(
    projection: &GeoProjection,
    fit: &GeoFit,
    points: &[[f64; 2]],
) -> Result<Vec<[f64; 2]>, String> {
    let output = project_places(projection, points)?;
    let factor = fit.scale / output.default_scale;
    Ok(output
        .geometries
        .into_iter()
        .map(|geometry| match geometry {
            RawProjectedGeometry::Point(place) => [0, 1].map(|side| {
                (place[side] - output.default_translate[side]) * factor + fit.translate[side]
            }),
            RawProjectedGeometry::Path { .. } => [f64::NAN; 2],
        })
        .collect())
}

fn project_places(
    projection: &GeoProjection,
    points: &[[f64; 2]],
) -> Result<GeometryProjection, String> {
    project_geometry(
        projection,
        ProjectionInput::Points(points),
        &ProjectionBudget::default(),
    )
}

impl ProjectedGeometry {
    fn from_raw(raw: RawProjectedGeometry) -> Self {
        match raw {
            RawProjectedGeometry::Point([x, y]) => Self::Point { x, y },
            RawProjectedGeometry::Path { subpaths, fillable } => Self::Path { subpaths, fillable },
        }
    }
}

/// What to project.
#[derive(Clone, Copy)]
enum ProjectionInput<'a> {
    Geometry(&'a GeoGeometry),
    /// Longitudes and latitudes that all get a place, in this order: one that the projection
    /// clips has it where it would lie, and one without any is not a number.
    Points(&'a [[f64; 2]]),
}

/// Where a projection puts a longitude and a latitude in degrees.
trait PlacePoint {
    fn place(&self, point: [f64; 2]) -> [f64; 2];
}

impl<CLIPU, DRAIN, PCNU, PR, RU, SOURCE> PlacePoint
    for d3_geo_rs::projection::projector_common::Projector<CLIPU, DRAIN, PCNU, PR, RU, SOURCE, f64>
where
    PR: Transform<T = f64>,
{
    fn place(&self, [longitude, latitude]: [f64; 2]) -> [f64; 2] {
        let placed = self.project_rotate_transform.transform(&Coord {
            x: longitude.to_radians(),
            y: latitude.to_radians(),
        });
        [placed.x, placed.y]
    }
}

fn reflect(projection: &GeoProjection, [x, y]: [f64; 2]) -> [f64; 2] {
    [
        if projection.reflect_x { -x } else { x },
        if projection.reflect_y { -y } else { y },
    ]
}

struct GeometryProjection {
    geometries: Vec<RawProjectedGeometry>,
    default_scale: f64,
    default_translate: [f64; 2],
}

fn project_geometry(
    projection: &GeoProjection,
    input: ProjectionInput<'_>,
    budget: &ProjectionBudget,
) -> Result<GeometryProjection, String> {
    if projection.projection_type == GeoProjectionType::Identity {
        let geometries = match input {
            ProjectionInput::Geometry(geometry) => project_identity(geometry, projection, budget)?,
            ProjectionInput::Points(points) => points
                .iter()
                .map(|point| RawProjectedGeometry::Point(reflect(projection, *point)))
                .collect(),
        };
        return Ok(GeometryProjection {
            geometries,
            default_scale: 1.0,
            default_translate: [0.0, 0.0],
        });
    }
    if projection.projection_type == GeoProjectionType::AlbersUsa {
        return project_albers_usa(projection, input, budget);
    }

    use GeoProjectionType as P;
    let clip_angle = projection.clip_angle.or(match projection.projection_type {
        P::Stereographic => Some(142.0),
        P::AzimuthalEqualArea | P::AzimuthalEquidistant => Some(180.0),
        _ => None,
    });
    let bent;
    let input = match input {
        ProjectionInput::Geometry(geometry) if clip_angle.is_some_and(|angle| angle > 90.0) => {
            bent = bend_meridians(geometry);
            ProjectionInput::Geometry(&bent)
        }
        input => input,
    };

    macro_rules! run_projection {
        ($builder:expr) => {{
            let mut builder = $builder;
            configure_builder(&mut builder, projection)?;
            configure_precision(&mut builder, projection)?;
            if let Some(angle) = projection.clip_angle {
                let clipped = ClipAngleSet::clip_angle_set(&builder, angle);
                project_with_precision_bypass(
                    &clipped,
                    input,
                    budget,
                    projection.precision == Some(0.0),
                )
            } else {
                project_with_precision_bypass(
                    &builder,
                    input,
                    budget,
                    projection.precision == Some(0.0),
                )
            }
        }};
    }
    macro_rules! run_circle_projection {
        ($builder:expr) => {{
            let mut builder = $builder;
            configure_builder(&mut builder, projection)?;
            configure_precision(&mut builder, projection)?;
            if let Some(angle) = projection.clip_angle {
                ClipAngleAdjust::clip_angle(&mut builder, angle);
            }
            project_with_precision_bypass(
                &builder,
                input,
                budget,
                projection.precision == Some(0.0),
            )
        }};
    }
    match projection.projection_type {
        P::Albers => project_conic_raw::<d3_geo_rs::projection::equal_area::EqualArea<f64>>(
            input,
            projection,
            budget,
            [29.5, 45.5],
            1070.0,
            [-0.6, 38.7],
            [96.0, 0.0],
        ),
        P::AzimuthalEqualArea => run_circle_projection!(
            d3_geo_rs::projection::azimuthal_equal_area::AzimuthalEqualArea::<f64>::builder::<
                GeoPathEndpoint,
            >()
        ),
        P::AzimuthalEquidistant => run_circle_projection!(
            d3_geo_rs::projection::azimuthal_equidistant::AzimuthalEquiDistant::<f64>::builder::<
                GeoPathEndpoint,
            >()
        ),
        P::ConicConformal => project_conic_raw::<d3_geo_rs::projection::conformal::Conformal>(
            input,
            projection,
            budget,
            [30.0, 30.0],
            109.5,
            [0.0, 0.0],
            [0.0, 0.0],
        ),
        P::ConicEqualArea => {
            project_conic_raw::<d3_geo_rs::projection::equal_area::EqualArea<f64>>(
                input,
                projection,
                budget,
                [0.0, 60.0],
                155.424,
                [0.0, 33.6442],
                [0.0, 0.0],
            )
        }
        P::ConicEquidistant => {
            project_conic_raw::<d3_geo_rs::projection::equidistant::Equidistant>(
                input,
                projection,
                budget,
                [0.0, 60.0],
                131.154,
                [0.0, 13.9389],
                [0.0, 0.0],
            )
        }
        P::EqualEarth => run_projection!(EqualEarth::builder::<GeoPathEndpoint>()),
        P::Equirectangular => run_projection!(
            d3_geo_rs::projection::equirectangular::Equirectangular::<f64>::builder::<
                GeoPathEndpoint,
            >()
        ),
        P::Gnomonic => {
            run_circle_projection!(d3_geo_rs::projection::gnomic::Gnomic::<f64>::builder::<
                GeoPathEndpoint,
            >())
        }
        P::Mercator => run_projection!(d3_geo_rs::projection::mercator::Mercator::builder::<
            GeoPathEndpoint,
        >()),
        P::NaturalEarth1 => run_projection!(NaturalEarth1::builder::<GeoPathEndpoint>()),
        P::Orthographic => run_circle_projection!(
            d3_geo_rs::projection::orthographic::Orthographic::<f64>::builder::<GeoPathEndpoint>()
        ),
        P::Stereographic => run_circle_projection!(
            d3_geo_rs::projection::stereographic::Stereographic::<f64>::builder::<GeoPathEndpoint>(
            )
        ),
        P::TransverseMercator => project_transverse_mercator(input, projection, budget),
        P::AlbersUsa | P::Identity => unreachable!("handled above"),
    }
}

fn project_transverse_mercator(
    input: ProjectionInput<'_>,
    projection: &GeoProjection,
    budget: &ProjectionBudget,
) -> Result<GeometryProjection, String> {
    let mut builder = d3_geo_rs::projection::mercator_transverse::MercatorTransverse::builder::<
        GeoPathEndpoint,
    >();
    if let Some(angle) = projection.clip_angle {
        let base = builder.base.clip_angle_set(angle);
        let mut clipped_builder =
            d3_geo_rs::projection::builder_mercator_transverse::Builder { base };
        configure_builder(&mut clipped_builder, projection)?;
        configure_precision(&mut clipped_builder.base, projection)?;
        project_with_precision_bypass(
            &clipped_builder,
            input,
            budget,
            projection.precision == Some(0.0),
        )
    } else {
        configure_builder(&mut builder, projection)?;
        configure_precision(&mut builder.base, projection)?;
        project_with_precision_bypass(&builder, input, budget, projection.precision == Some(0.0))
    }
}

fn configure_builder<B>(builder: &mut B, projection: &GeoProjection) -> Result<(), String>
where
    B: CenterSet<T = f64> + RotateSet<T = f64> + ScaleGet<T = f64> + TranslateGet<T = f64>,
{
    if let Some(center) = projection.center {
        builder.center_set(&Coord {
            x: center[0],
            y: center[1],
        });
    }
    if let Some(rotate) = projection.rotate {
        builder.rotate3_set(&rotate);
    }
    Ok(())
}

fn project_conic_raw<PR>(
    input: ProjectionInput<'_>,
    projection: &GeoProjection,
    budget: &ProjectionBudget,
    default_parallels: [f64; 2],
    default_scale: f64,
    default_center: [f64; 2],
    default_rotate: [f64; 2],
) -> Result<GeometryProjection, String>
where
    PR: d3_geo_rs::projection::builder_conic::PRConic<T = f64> + Default + Clone,
    d3_geo_rs::projection::builder::types::BuilderAntimeridianResampleNoClip<
        GeoPathEndpoint,
        PR,
        f64,
    >: CenterSet<T = f64>
        + RotateSet<T = f64>
        + ScaleSet<T = f64>
        + ScaleGet<T = f64>
        + TranslateGet<T = f64>
        + PrecisionAdjust<T = f64>
        + Build,
    <d3_geo_rs::projection::builder::types::BuilderAntimeridianResampleNoClip<
        GeoPathEndpoint,
        PR,
        f64,
    > as Build>::Projector: Projector<EP = GeoPathEndpoint> + PlacePoint,
    <<d3_geo_rs::projection::builder::types::BuilderAntimeridianResampleNoClip<
        GeoPathEndpoint,
        PR,
        f64,
    > as Build>::Projector as Projector>::Transformer: Stream<EP = GeoPathEndpoint, T = f64>,
{
    let parallels = projection.parallels.unwrap_or(default_parallels);
    let raw = PR::default().generate(parallels[0].to_radians(), parallels[1].to_radians());
    let mut builder = <d3_geo_rs::projection::builder::types::BuilderAntimeridianResampleNoClip<
        GeoPathEndpoint,
        PR,
        f64,
    > as BuilderTrait>::new(raw);
    builder.scale_set(default_scale);
    builder.center_set(&Coord {
        x: default_center[0],
        y: default_center[1],
    });
    builder.rotate2_set(&default_rotate);
    configure_builder(&mut builder, projection)?;
    configure_precision(&mut builder, projection)?;
    if let Some(angle) = projection.clip_angle {
        let clipped = ClipAngleSet::clip_angle_set(&builder, angle);
        project_with_precision_bypass(&clipped, input, budget, projection.precision == Some(0.0))
    } else {
        project_with_precision_bypass(&builder, input, budget, projection.precision == Some(0.0))
    }
}

fn configure_precision<B>(builder: &mut B, projection: &GeoProjection) -> Result<(), String>
where
    B: PrecisionAdjust<T = f64>,
{
    if let Some(precision) = projection.precision {
        if !precision.is_finite() || precision < 0.0 {
            return Err("projection precision must be finite and non-negative".to_string());
        }
        builder.precision_set(&precision);
    }
    Ok(())
}

fn project_with_precision_bypass<B>(
    builder: &B,
    input: ProjectionInput<'_>,
    budget: &ProjectionBudget,
    bypass_resampling: bool,
) -> Result<GeometryProjection, String>
where
    B: Build + ScaleGet<T = f64> + TranslateGet<T = f64> + PrecisionBypass<T = f64>,
    B::Projector: Projector<EP = GeoPathEndpoint> + PlacePoint,
    <B::Projector as Projector>::Transformer: Stream<EP = GeoPathEndpoint, T = f64>,
    <B as PrecisionBypass>::Output: Build + ScaleGet<T = f64> + TranslateGet<T = f64>,
    <<B as PrecisionBypass>::Output as Build>::Projector:
        Projector<EP = GeoPathEndpoint> + PlacePoint,
    <<<B as PrecisionBypass>::Output as Build>::Projector as Projector>::Transformer:
        Stream<EP = GeoPathEndpoint, T = f64>,
{
    if bypass_resampling {
        let builder = builder.precision_bypass();
        project_with_builder(&builder, input, budget)
    } else {
        project_with_builder(builder, input, budget)
    }
}

fn project_with_builder<B>(
    builder: &B,
    input: ProjectionInput<'_>,
    budget: &ProjectionBudget,
) -> Result<GeometryProjection, String>
where
    B: Build + ScaleGet<T = f64> + TranslateGet<T = f64>,
    B::Projector: Projector<EP = GeoPathEndpoint> + PlacePoint,
    <B::Projector as Projector>::Transformer: Stream<EP = GeoPathEndpoint, T = f64>,
{
    let scale = builder.scale();
    let translate = builder.translate();
    if !scale.is_finite() || scale <= 0.0 {
        return Err("projection default scale must be finite and positive".to_string());
    }
    let geometry = match input {
        ProjectionInput::Geometry(geometry) => geometry,
        ProjectionInput::Points(points) => {
            let projector = builder.build();
            return Ok(GeometryProjection {
                geometries: points
                    .iter()
                    .map(|point| RawProjectedGeometry::Point(projector.place(*point)))
                    .collect(),
                default_scale: scale,
                default_translate: [translate.x, translate.y],
            });
        }
    };
    let geos = to_geo_geometries(geometry);
    let mut geometries = Vec::new();
    for geo in &geos {
        // The projection stream keeps clipping state between streamed objects. Give each
        // GeoJSON geometry its own stream so a preceding polygon cannot affect a later
        // point or line in the same GeometryCollection.
        let mut projector = builder.build();
        let endpoint = GeoPathEndpoint {
            budget: budget.clone(),
            ..GeoPathEndpoint::default()
        };
        let mut stream = projector.stream(&endpoint);
        geo.to_stream(&mut stream);
        let endpoint = stream.endpoint();
        if let Some(error) = endpoint.error.take() {
            return Err(error);
        }
        geometries.extend(std::mem::take(&mut endpoint.output));
    }
    Ok(GeometryProjection {
        geometries,
        default_scale: scale,
        default_translate: [translate.x, translate.y],
    })
}

fn to_geo_geometry(geometry: &GeoGeometry) -> Geometry<f64> {
    let line = |coords: &[[f64; 2]]| {
        LineString(
            coords
                .iter()
                .map(|xy| Coord { x: xy[0], y: xy[1] })
                .collect(),
        )
    };
    match geometry {
        GeoGeometry::Point(xy) => Geometry::Point(Point::new(xy[0], xy[1])),
        GeoGeometry::MultiPoint(points) => Geometry::MultiPoint(MultiPoint(
            points.iter().map(|xy| Point::new(xy[0], xy[1])).collect(),
        )),
        GeoGeometry::LineString(points) => Geometry::LineString(line(points)),
        GeoGeometry::MultiLineString(lines) => Geometry::MultiLineString(MultiLineString(
            lines.iter().map(|coords| line(coords)).collect(),
        )),
        GeoGeometry::Polygon(rings) if rings.is_empty() => {
            Geometry::GeometryCollection(GeometryCollection(Vec::new()))
        }
        GeoGeometry::Polygon(rings) => {
            let mut rings = rings.clone();
            normalize_geojson_ring_roles(&mut rings);
            Geometry::Polygon(Polygon::new(
                line(&rings[0]),
                rings[1..].iter().map(|ring| line(ring)).collect(),
            ))
        }
        GeoGeometry::MultiPolygon(polygons) => Geometry::MultiPolygon(MultiPolygon(
            polygons
                .iter()
                .filter(|rings| !rings.is_empty())
                .map(|rings| {
                    let mut rings = rings.clone();
                    normalize_geojson_ring_roles(&mut rings);
                    Polygon::new(
                        line(&rings[0]),
                        rings[1..].iter().map(|ring| line(ring)).collect(),
                    )
                })
                .collect(),
        )),
        GeoGeometry::GeometryCollection(geometries) => Geometry::GeometryCollection(
            GeometryCollection(geometries.iter().map(to_geo_geometry).collect()),
        ),
    }
}

fn to_geo_geometries(geometry: &GeoGeometry) -> Vec<Geometry<f64>> {
    match geometry {
        GeoGeometry::GeometryCollection(geometries) => {
            geometries.iter().flat_map(to_geo_geometries).collect()
        }
        _ => vec![to_geo_geometry(geometry)],
    }
}

fn geometry_leaves<'a>(geometry: &'a GeoGeometry, output: &mut Vec<&'a GeoGeometry>) {
    if let GeoGeometry::GeometryCollection(geometries) = geometry {
        for geometry in geometries {
            geometry_leaves(geometry, output);
        }
    } else {
        output.push(geometry);
    }
}

fn project_identity(
    geometry: &GeoGeometry,
    projection: &GeoProjection,
    budget: &ProjectionBudget,
) -> Result<Vec<RawProjectedGeometry>, String> {
    fn count_geometry(geometry: &GeoGeometry, budget: &ProjectionBudget) -> Result<(), String> {
        let add_path = |points: usize| -> Result<(), String> {
            for _ in 0..points {
                budget.add_vertex()?;
            }
            budget.add_primitive()
        };
        match geometry {
            GeoGeometry::Point(_) => {
                budget.add_vertex()?;
                budget.add_primitive()
            }
            GeoGeometry::MultiPoint(points) => {
                for _ in points {
                    budget.add_vertex()?;
                    budget.add_primitive()?;
                }
                Ok(())
            }
            GeoGeometry::LineString(points) if points.len() >= 2 => add_path(points.len()),
            GeoGeometry::MultiLineString(lines) => {
                for line in lines.iter().filter(|line| line.len() >= 2) {
                    add_path(line.len())?;
                }
                Ok(())
            }
            GeoGeometry::Polygon(rings) if !rings.is_empty() => {
                add_path(rings.iter().map(Vec::len).sum())
            }
            GeoGeometry::MultiPolygon(polygons) => {
                for polygon in polygons.iter().filter(|polygon| !polygon.is_empty()) {
                    add_path(polygon.iter().map(Vec::len).sum())?;
                }
                Ok(())
            }
            GeoGeometry::GeometryCollection(geometries) => {
                for geometry in geometries {
                    count_geometry(geometry, budget)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn visit(
        geometry: &GeoGeometry,
        projection: &GeoProjection,
        output: &mut Vec<RawProjectedGeometry>,
    ) {
        let point = |xy: [f64; 2]| reflect(projection, xy);
        let path = |paths: Vec<Vec<[f64; 2]>>, fillable| {
            let mut subpaths = paths
                .into_iter()
                .map(|p| p.into_iter().map(point).collect())
                .collect::<Vec<Vec<[f64; 2]>>>();
            if fillable {
                for (index, ring) in subpaths.iter_mut().enumerate() {
                    normalize_ring_winding(ring, index == 0);
                }
            }
            RawProjectedGeometry::Path { subpaths, fillable }
        };
        match geometry {
            GeoGeometry::Point(xy) => output.push(RawProjectedGeometry::Point(point(*xy))),
            GeoGeometry::MultiPoint(points) => output.extend(
                points
                    .iter()
                    .map(|xy| RawProjectedGeometry::Point(point(*xy))),
            ),
            GeoGeometry::LineString(points) if points.len() >= 2 => {
                output.push(path(vec![points.clone()], false));
            }
            GeoGeometry::MultiLineString(lines) => {
                for line in lines.iter().filter(|line| line.len() >= 2) {
                    output.push(path(vec![line.clone()], false));
                }
            }
            GeoGeometry::Polygon(rings) if !rings.is_empty() => {
                output.push(path(rings.clone(), true));
            }
            GeoGeometry::MultiPolygon(polygons) => {
                for polygon in polygons.iter().filter(|polygon| !polygon.is_empty()) {
                    output.push(path(polygon.clone(), true));
                }
            }
            GeoGeometry::GeometryCollection(geometries) => {
                for geometry in geometries {
                    visit(geometry, projection, output);
                }
            }
            _ => {}
        }
    }
    let mut output = Vec::new();
    count_geometry(geometry, budget)?;
    visit(geometry, projection, &mut output);
    if output.iter().any(|geometry| match geometry {
        RawProjectedGeometry::Point([x, y]) => !x.is_finite() || !y.is_finite(),
        RawProjectedGeometry::Path { subpaths, .. } => subpaths
            .iter()
            .flatten()
            .any(|point| !point[0].is_finite() || !point[1].is_finite()),
    }) {
        return Err("identity projection produced a non-finite coordinate".to_string());
    }
    Ok(output)
}

/// The builder of one of the maps that make up `albersUsa`.
type AlbersComponent = d3_geo_rs::projection::builder::types::BuilderAntimeridianResampleNoClip<
    GeoPathEndpoint,
    d3_geo_rs::projection::equal_area::EqualArea<f64>,
    f64,
>;

/// The scale and the center of d3's `geoAlbersUsa`.
const ALBERS_USA_SCALE: f64 = 1070.0;
const ALBERS_USA_CENTER: [f64; 2] = [480.0, 250.0];

/// One of the maps that make up `albersUsa`. Lengths on the page are shares of the scale.
struct AlbersInset {
    parallels: [f64; 2],
    scale: f64,
    center: [f64; 2],
    rotate: f64,
    translate: [f64; 2],
    /// The part of the page that it draws on.
    extent: [[f64; 2]; 2],
}

/// The lower 48 states, Alaska and Hawaii, with the numbers of d3. A place belongs to the first
/// one that draws it.
const ALBERS_USA: [AlbersInset; 3] = [
    AlbersInset {
        parallels: [29.5, 45.5],
        scale: 1.0,
        center: [-0.6, 38.7],
        rotate: 96.0,
        translate: [0.0, 0.0],
        extent: [[-0.455, -0.238], [0.455, 0.238]],
    },
    AlbersInset {
        parallels: [55.0, 65.0],
        scale: 0.35,
        center: [-2.0, 58.5],
        rotate: 154.0,
        translate: [-0.307, 0.201],
        extent: [[-0.425, 0.120], [-0.214, 0.234]],
    },
    AlbersInset {
        parallels: [8.0, 18.0],
        scale: 1.0,
        center: [-3.0, 19.9],
        rotate: 157.0,
        translate: [-0.205, 0.212],
        extent: [[-0.214, 0.166], [-0.115, 0.234]],
    },
];

fn project_albers_usa(
    projection: &GeoProjection,
    input: ProjectionInput<'_>,
    budget: &ProjectionBudget,
) -> Result<GeometryProjection, String> {
    use d3_geo_rs::projection::ClipExtentSet;
    use d3_geo_rs::projection::builder_conic::PRConic;

    let on_page = |[x, y]: [f64; 2]| Coord {
        x: ALBERS_USA_CENTER[0] + x * ALBERS_USA_SCALE,
        y: ALBERS_USA_CENTER[1] + y * ALBERS_USA_SCALE,
    };
    let mut geometries = Vec::new();
    let mut places = match input {
        ProjectionInput::Geometry(_) => Vec::new(),
        ProjectionInput::Points(points) => vec![[f64::NAN; 2]; points.len()],
    };
    for inset in &ALBERS_USA {
        let raw = d3_geo_rs::projection::equal_area::EqualArea::<f64>::default().generate(
            inset.parallels[0].to_radians(),
            inset.parallels[1].to_radians(),
        );
        let mut builder = <AlbersComponent as BuilderTrait>::new(raw);
        builder.scale_set(inset.scale * ALBERS_USA_SCALE);
        builder.center_set(&Coord {
            x: inset.center[0],
            y: inset.center[1],
        });
        builder.rotate2_set(&[inset.rotate, 0.0]);
        builder.translate_set(&on_page(inset.translate));
        configure_builder(&mut builder, projection)?;
        configure_precision(&mut builder, projection)?;
        let [first, last] = inset.extent.map(on_page);
        match input {
            ProjectionInput::Points(points) => {
                let projector = builder.build();
                for (place, point) in places.iter_mut().zip(points) {
                    if place[0].is_nan() {
                        let [x, y] = projector.place(*point);
                        if (first.x..=last.x).contains(&x) && (first.y..=last.y).contains(&y) {
                            *place = [x, y];
                        }
                    }
                }
            }
            ProjectionInput::Geometry(geometry) => {
                let clipped = ClipExtentSet::clip_extent_set(&builder, &[first, last]);
                let mut leaves = Vec::new();
                geometry_leaves(geometry, &mut leaves);
                let is_exact = projection.precision == Some(0.0);
                for leaf in leaves.into_iter().flat_map(single_polygons) {
                    let input = ProjectionInput::Geometry(&leaf);
                    if matches!(*leaf, GeoGeometry::Polygon(_)) {
                        // `d3_geo_rs` panics for a polygon around the extent whose edges do not
                        // cross its border.
                        let whole = project_with_precision_bypass(
                            &builder,
                            input,
                            &budget.for_clipping(),
                            is_exact,
                        )?;
                        if let Some(subpaths) = uncrossed(&whole.geometries, first, last) {
                            if !subpaths.is_empty() {
                                for _ in subpaths.iter().flatten() {
                                    budget.add_vertex()?;
                                }
                                budget.add_primitive()?;
                                geometries.push(RawProjectedGeometry::Path {
                                    subpaths,
                                    fillable: true,
                                });
                            }
                            continue;
                        }
                    }
                    let output = project_with_precision_bypass(&clipped, input, budget, is_exact)?;
                    geometries.extend(output.geometries);
                }
            }
        }
    }
    geometries.extend(places.into_iter().map(RawProjectedGeometry::Point));
    Ok(GeometryProjection {
        geometries,
        default_scale: ALBERS_USA_SCALE,
        default_translate: ALBERS_USA_CENTER,
    })
}

/// The polygons of a geometry one by one, and anything else as it is.
fn single_polygons(geometry: &GeoGeometry) -> Vec<Cow<'_, GeoGeometry>> {
    match geometry {
        GeoGeometry::MultiPolygon(polygons) => polygons
            .iter()
            .map(|rings| Cow::Owned(GeoGeometry::Polygon(rings.clone())))
            .collect(),
        other => vec![Cow::Borrowed(other)],
    }
}

/// The edges of rings, with the ones that close them.
fn edges<'a>(rings: &'a [&Vec<[f64; 2]>]) -> impl Iterator<Item = [[f64; 2]; 2]> + 'a {
    rings.iter().flat_map(|ring| {
        let next = ring.iter().cycle().skip(1);
        ring.iter().zip(next).map(|(from, to)| [*from, *to])
    })
}

/// The part of a projected polygon in the rectangle between two corners, if no edge crosses the
/// border: the rectangle itself, if the polygon is around it, and the rings inside.
fn uncrossed(
    geometries: &[RawProjectedGeometry],
    first: Coord<f64>,
    last: Coord<f64>,
) -> Option<Vec<Vec<[f64; 2]>>> {
    let rings = geometries.iter().flat_map(|geometry| match geometry {
        RawProjectedGeometry::Path { subpaths, .. } => subpaths.as_slice(),
        RawProjectedGeometry::Point(_) => &[],
    });
    let rings: Vec<_> = rings.collect();
    let is_inside =
        |[x, y]: &[f64; 2]| (first.x..=last.x).contains(x) && (first.y..=last.y).contains(y);
    if edges(&rings)
        .any(|[from, to]| !(is_inside(&from) && is_inside(&to)) && enters([from, to], first, last))
    {
        return None;
    }
    let mut parts = Vec::new();
    if surrounds(&rings, first) {
        parts.push(vec![
            [first.x, first.y],
            [last.x, first.y],
            [last.x, last.y],
            [first.x, last.y],
        ]);
    }
    let inner = rings.iter().filter(|ring| ring.iter().all(is_inside));
    parts.extend(inner.map(|ring| (*ring).clone()));
    Some(parts)
}

/// Whether an edge passes through the inside of the rectangle between two corners.
fn enters([from, to]: [[f64; 2]; 2], first: Coord<f64>, last: Coord<f64>) -> bool {
    let sides = [
        (from[0], to[0], first.x, last.x),
        (from[1], to[1], first.y, last.y),
    ];
    let mut inside = [0.0_f64, 1.0];
    for (from, to, low, high) in sides {
        let length = to - from;
        if length == 0.0 {
            if from <= low || from >= high {
                return false;
            }
            continue;
        }
        let (one, other) = ((low - from) / length, (high - from) / length);
        inside[0] = inside[0].max(one.min(other));
        inside[1] = inside[1].min(one.max(other));
    }
    inside[0] < inside[1]
}

/// Whether rings wind around a point.
fn surrounds(rings: &[&Vec<[f64; 2]>], point: Coord<f64>) -> bool {
    let winding: i32 = edges(rings)
        .map(|[from, to]| {
            let side =
                (to[0] - from[0]) * (point.y - from[1]) - (point.x - from[0]) * (to[1] - from[1]);
            if from[1] <= point.y && to[1] > point.y && side > 0.0 {
                1
            } else if from[1] > point.y && to[1] <= point.y && side < 0.0 {
                -1
            } else {
                0
            }
        })
        .sum();
    winding != 0
}

pub(crate) fn write_path(
    paths: &[Vec<[f64; 2]>],
    closed: bool,
    remaining_bytes: &mut usize,
) -> Result<String, String> {
    let mut output = String::new();
    for points in paths.iter().filter(|points| !points.is_empty()) {
        validate_raster_coordinate(points[0])?;
        push_path_token(&mut output, "M", remaining_bytes)?;
        push_path_token(&mut output, &fmt_num(points[0][0]), remaining_bytes)?;
        push_path_token(&mut output, &fmt_num(points[0][1]), remaining_bytes)?;
        for point in &points[1..] {
            validate_raster_coordinate(*point)?;
            push_path_token(&mut output, "L", remaining_bytes)?;
            push_path_token(&mut output, &fmt_num(point[0]), remaining_bytes)?;
            push_path_token(&mut output, &fmt_num(point[1]), remaining_bytes)?;
        }
        if closed && points.len() >= 3 {
            push_path_token(&mut output, "Z", remaining_bytes)?;
        }
    }
    Ok(output)
}

pub(crate) fn validate_raster_coordinate(point: [f64; 2]) -> Result<(), String> {
    if point
        .iter()
        .any(|coordinate| !coordinate.is_finite() || !(*coordinate as f32).is_finite())
    {
        return Err("geoshape coordinate exceeds the finite raster range".to_string());
    }
    Ok(())
}

fn push_path_token(
    output: &mut String,
    token: &str,
    remaining_bytes: &mut usize,
) -> Result<(), String> {
    let delimiter_bytes = usize::from(!output.is_empty());
    let token_bytes = delimiter_bytes.saturating_add(token.len());
    if token_bytes > *remaining_bytes {
        return Err(format!(
            "geoshape path data exceeds the {MAX_GEOSHAPE_PATH_BYTES}-byte output limit"
        ));
    }
    if delimiter_bytes > 0 {
        output.push(' ');
    }
    output.push_str(token);
    *remaining_bytes -= token_bytes;
    Ok(())
}

fn extend_bounds(bounds: &mut [f64; 4], x: f64, y: f64) {
    bounds[0] = bounds[0].min(x);
    bounds[1] = bounds[1].min(y);
    bounds[2] = bounds[2].max(x);
    bounds[3] = bounds[3].max(y);
}

fn projection_clip(extent: Option<[[f64; 2]; 2]>, viewport: ClipRect) -> Option<ClipRect> {
    let [[x0, y0], [x1, y1]] = extent?;
    let left = viewport.x + x0.max(0.0);
    let top = viewport.y + y0.max(0.0);
    let right = viewport.x + x1.min(viewport.w);
    let bottom = viewport.y + y1.min(viewport.h);
    Some(ClipRect {
        x: left,
        y: top,
        w: (right - left).max(0.0),
        h: (bottom - top).max(0.0),
    })
}

/// Inverse shared by the pseudocylindrical projections below: `y` depends on the latitude
/// alone and `x` is the longitude times a factor of it, so Newton's method finds the
/// latitude first. The renderer only projects forwards; this completes the trait.
fn invert_pseudocylindrical(
    projection: &impl d3_geo_rs::Transform<T = f64>,
    point: &Coord<f64>,
) -> Coord<f64> {
    let project = |x: f64, y: f64| projection.transform(&Coord { x, y });
    let mut y = point.y;
    for _ in 0..12 {
        let step = 1.0e-6 * y.abs().max(1.0);
        let derivative = (project(0.0, y + step).y - project(0.0, y - step).y) / (2.0 * step);
        let delta = (project(0.0, y).y - point.y) / derivative;
        y -= delta;
        if delta.abs() < 1.0e-12 {
            break;
        }
    }
    Coord {
        x: point.x / project(1.0, y).x,
        y,
    }
}

/// d3-geo's `geoEqualEarthRaw`. The crate's own version carries a coefficient ten times too
/// large (`A3` is 0.000893), which bends the map visibly away from the equator.
#[derive(Clone, Copy, Debug, Default)]
struct EqualEarth;

impl d3_geo_rs::Transform for EqualEarth {
    type T = f64;

    fn transform(&self, point: &Coord<f64>) -> Coord<f64> {
        const A1: f64 = 1.340_264;
        const A2: f64 = -0.081_106;
        const A3: f64 = 0.000_893;
        const A4: f64 = 0.003_796;
        let m = 3.0_f64.sqrt() / 2.0;
        let l = (m * point.y.sin()).asin();
        let l2 = l * l;
        let l6 = l2 * l2 * l2;
        Coord {
            x: point.x * l.cos() / (m * (A1 + 3.0 * A2 * l2 + l6 * (7.0 * A3 + 9.0 * A4 * l2))),
            y: l * (A1 + A2 * l2 + l6 * (A3 + A4 * l2)),
        }
    }

    fn invert(&self, point: &Coord<f64>) -> Coord<f64> {
        invert_pseudocylindrical(self, point)
    }
}

impl RawBase for EqualEarth {
    type Builder<DRAIN: Clone> =
        d3_geo_rs::projection::builder::types::BuilderAntimeridianResampleNoClip<DRAIN, Self, f64>;

    fn builder<DRAIN: Clone>() -> Self::Builder<DRAIN> {
        let mut builder = <Self::Builder<DRAIN> as BuilderTrait>::new(Self);
        builder.scale_set(177.158);
        builder
    }
}

/// d3-geo's `geoNaturalEarth1Raw`, which the crate omits.
#[derive(Clone, Copy, Debug, Default)]
struct NaturalEarth1;

impl d3_geo_rs::Transform for NaturalEarth1 {
    type T = f64;

    fn transform(&self, point: &Coord<f64>) -> Coord<f64> {
        let y2 = point.y * point.y;
        let y4 = y2 * y2;
        Coord {
            x: point.x
                * (0.8707 - 0.131_979 * y2
                    + y4 * (-0.013_791 + y4 * (0.003_971 * y2 - 0.001_529 * y4))),
            y: point.y
                * (1.007_226
                    + y2 * (0.015_085 + y4 * (-0.044_475 + 0.028_874 * y2 - 0.005_916 * y4))),
        }
    }

    fn invert(&self, point: &Coord<f64>) -> Coord<f64> {
        invert_pseudocylindrical(self, point)
    }
}

impl RawBase for NaturalEarth1 {
    type Builder<DRAIN: Clone> =
        d3_geo_rs::projection::builder::types::BuilderAntimeridianResampleNoClip<DRAIN, Self, f64>;

    fn builder<DRAIN: Clone>() -> Self::Builder<DRAIN> {
        let mut builder = <Self::Builder<DRAIN> as BuilderTrait>::new(Self);
        builder.scale_set(175.295);
        builder
    }
}

#[cfg(test)]
mod tests {
    use crate::ir::{
        GeoFeature, GeoGeometry, GeoProjection, GeoProjectionType, GeoShape, GeoShapeStyle,
    };

    #[test]
    fn all_vl_projection_types_return_finite_coordinates() {
        use GeoProjectionType as P;

        let projections = [
            P::Albers,
            P::AlbersUsa,
            P::AzimuthalEqualArea,
            P::AzimuthalEquidistant,
            P::ConicConformal,
            P::ConicEqualArea,
            P::ConicEquidistant,
            P::EqualEarth,
            P::Equirectangular,
            P::Gnomonic,
            P::Identity,
            P::Mercator,
            P::NaturalEarth1,
            P::Orthographic,
            P::Stereographic,
            P::TransverseMercator,
        ];
        assert_eq!(projections.len(), 16);

        for projection_type in projections {
            let coordinates = if projection_type == P::AlbersUsa {
                vec![
                    [-122.0, 30.0],
                    [-110.0, 30.0],
                    [-110.0, 42.0],
                    [-122.0, 42.0],
                    [-122.0, 30.0],
                ]
            } else {
                vec![
                    [-5.0, -5.0],
                    [5.0, -5.0],
                    [5.0, 5.0],
                    [-5.0, 5.0],
                    [-5.0, -5.0],
                ]
            };
            let shape = GeoShape {
                features: vec![GeoFeature {
                    geometry: Some(GeoGeometry::Polygon(vec![coordinates])),
                    fill: None,
                }],
                projection: GeoProjection {
                    projection_type,
                    ..GeoProjection::default()
                },
                style: GeoShapeStyle::default(),
            };
            let projected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                super::project_features(
                    &shape,
                    crate::scene::ClipRect {
                        x: 0.0,
                        y: 0.0,
                        w: 320.0,
                        h: 200.0,
                    },
                )
            }))
            .unwrap_or_else(|_| panic!("{projection_type:?} projection panicked"))
            .unwrap_or_else(|error| panic!("{projection_type:?}: {error}"));
            assert!(
                !projected.is_empty(),
                "{projection_type:?} emitted no feature"
            );
            for feature in projected {
                for geometry in feature.geometries {
                    match geometry {
                        super::ProjectedGeometry::Path { subpaths, .. } => {
                            assert!(
                                subpaths
                                    .iter()
                                    .flatten()
                                    .flatten()
                                    .all(|value| value.is_finite()),
                                "{projection_type:?} emitted non-finite path coordinates"
                            );
                        }
                        super::ProjectedGeometry::Point { x, y } => {
                            assert!(x.is_finite() && y.is_finite(), "{projection_type:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn path_writer_enforces_the_shared_output_byte_budget() {
        let paths = vec![vec![[1.0e20, 0.0], [1.0e20, 1.0]]];
        let mut remaining_bytes = 16;
        let error = super::write_path(&paths, false, &mut remaining_bytes).unwrap_err();
        assert!(
            error.contains("path data exceeds"),
            "unexpected error: {error}"
        );
        assert!(remaining_bytes < 16);
    }

    #[test]
    fn path_writer_rejects_coordinates_that_raster_cannot_represent() {
        let paths = vec![vec![[1.0e39, 0.0], [1.0e39, 1.0]]];
        let mut remaining_bytes = super::MAX_GEOSHAPE_PATH_BYTES;
        let error = super::write_path(&paths, false, &mut remaining_bytes).unwrap_err();
        assert!(
            error.contains("finite raster range"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn transverse_mercator_applies_clip_angle_and_precision() {
        let shape = GeoShape {
            features: vec![GeoFeature {
                geometry: Some(GeoGeometry::Polygon(vec![vec![
                    [-5.0, -5.0],
                    [5.0, -5.0],
                    [5.0, 5.0],
                    [-5.0, 5.0],
                    [-5.0, -5.0],
                ]])),
                fill: None,
            }],
            projection: GeoProjection {
                projection_type: GeoProjectionType::TransverseMercator,
                clip_angle: Some(60.0),
                precision: Some(0.25),
                ..GeoProjection::default()
            },
            style: GeoShapeStyle::default(),
        };
        let projected = super::project_features(
            &shape,
            crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: 320.0,
                h: 200.0,
            },
        )
        .expect("transverse Mercator clip and precision settings should be applied");
        assert!(projected.iter().flat_map(|feature| &feature.geometries).any(
            |geometry| matches!(geometry, super::ProjectedGeometry::Path { subpaths, .. } if !subpaths.is_empty())
        ));
    }

    fn final_precision_deviation(shape: &GeoShape, viewport: crate::scene::ClipRect) -> f64 {
        let projected = super::project_features(shape, viewport).unwrap();
        let mut reference_shape = shape.clone();
        // Precision zero bypasses spherical resampling; use a dense curved-path reference.
        reference_shape.projection.precision = Some(0.000_1);
        let reference = super::project_features(&reference_shape, viewport).unwrap();
        let paths = |features: &[super::ProjectedFeature]| {
            features
                .iter()
                .flat_map(|feature| &feature.geometries)
                .filter_map(|geometry| match geometry {
                    super::ProjectedGeometry::Path { subpaths, .. } => Some(subpaths.clone()),
                    super::ProjectedGeometry::Point { .. } => None,
                })
                .collect::<Vec<_>>()
        };
        let projected_paths = paths(&projected);
        let reference_paths = paths(&reference);
        assert_eq!(projected_paths.len(), 1);
        assert_eq!(reference_paths.len(), 1);
        let projected_points = &projected_paths[0][0];
        let distance_to_segment = |point: [f64; 2], a: [f64; 2], b: [f64; 2]| {
            let delta = [b[0] - a[0], b[1] - a[1]];
            let length_squared = delta[0] * delta[0] + delta[1] * delta[1];
            if length_squared == 0.0 {
                return (point[0] - a[0]).hypot(point[1] - a[1]);
            }
            let t = (((point[0] - a[0]) * delta[0] + (point[1] - a[1]) * delta[1])
                / length_squared)
                .clamp(0.0, 1.0);
            (point[0] - (a[0] + t * delta[0])).hypot(point[1] - (a[1] + t * delta[1]))
        };
        reference_paths[0][0]
            .iter()
            .map(|point| {
                projected_points
                    .windows(2)
                    .map(|segment| distance_to_segment(*point, segment[0], segment[1]))
                    .fold(f64::INFINITY, f64::min)
            })
            .fold(0.0, f64::max)
    }

    #[test]
    fn explicit_projection_scale_keeps_precision_in_final_pixels() {
        let viewport = crate::scene::ClipRect {
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 300.0,
        };
        let shape = GeoShape {
            features: vec![GeoFeature {
                geometry: Some(GeoGeometry::LineString(vec![[-60.0, 70.0], [60.0, 70.0]])),
                fill: None,
            }],
            projection: GeoProjection {
                projection_type: GeoProjectionType::Equirectangular,
                scale: Some(15_000.0),
                translate: Some([200.0, 150.0]),
                precision: Some(0.25),
                ..GeoProjection::default()
            },
            style: GeoShapeStyle::default(),
        };
        let max_deviation = final_precision_deviation(&shape, viewport);
        assert!(
            max_deviation <= 0.25 + 1e-6,
            "final projected path deviates by {max_deviation}px"
        );
    }

    #[test]
    fn auto_fit_scale_keeps_precision_in_final_pixels() {
        let shape = GeoShape {
            features: vec![GeoFeature {
                geometry: Some(GeoGeometry::LineString(vec![[-5.0, 70.0], [5.0, 70.0]])),
                fill: None,
            }],
            projection: GeoProjection {
                projection_type: GeoProjectionType::Equirectangular,
                precision: Some(0.25),
                ..GeoProjection::default()
            },
            style: GeoShapeStyle::default(),
        };
        let deviation = final_precision_deviation(
            &shape,
            crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: 400.0,
                h: 300.0,
            },
        );
        assert!(
            deviation <= 0.25 + 1e-6,
            "auto-fit path deviates by {deviation}px"
        );
    }

    #[test]
    fn clips_projection_horizon_without_non_finite_path() {
        let shape = GeoShape {
            features: vec![GeoFeature {
                geometry: Some(GeoGeometry::Polygon(vec![vec![
                    [30.0, -20.0],
                    [60.0, -20.0],
                    [60.0, 20.0],
                    [30.0, 20.0],
                    [30.0, -20.0],
                ]])),
                fill: None,
            }],
            projection: GeoProjection {
                projection_type: GeoProjectionType::Orthographic,
                clip_angle: Some(45.0),
                ..GeoProjection::default()
            },
            style: GeoShapeStyle::default(),
        };
        let projected = super::project_features(
            &shape,
            crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: 320.0,
                h: 200.0,
            },
        )
        .expect("horizon clipping must return a finite path");
        let paths = projected
            .iter()
            .flat_map(|feature| &feature.geometries)
            .filter_map(|geometry| match geometry {
                super::ProjectedGeometry::Path { subpaths, .. } => Some(subpaths),
                super::ProjectedGeometry::Point { .. } => None,
            })
            .collect::<Vec<_>>();
        assert!(!paths.is_empty(), "visible polygon portion should remain");
        for path in paths {
            assert!(
                path.iter()
                    .flatten()
                    .flatten()
                    .all(|coordinate| coordinate.is_finite()),
                "non-finite projected path: {path:?}"
            );
        }
    }

    #[test]
    fn clipped_polygon_holes_keep_their_ring_roles_when_emitted_before_the_shell() {
        let shape = GeoShape {
            features: vec![GeoFeature {
                geometry: Some(GeoGeometry::Polygon(vec![
                    vec![
                        [-50.0, -20.0],
                        [50.0, -20.0],
                        [50.0, 20.0],
                        [-50.0, 20.0],
                        [-50.0, -20.0],
                    ],
                    vec![
                        [-10.0, -3.0],
                        [-10.0, 3.0],
                        [-4.0, 3.0],
                        [-4.0, -3.0],
                        [-10.0, -3.0],
                    ],
                    vec![
                        [4.0, -3.0],
                        [4.0, 3.0],
                        [10.0, 3.0],
                        [10.0, -3.0],
                        [4.0, -3.0],
                    ],
                ])),
                fill: None,
            }],
            projection: GeoProjection {
                projection_type: GeoProjectionType::Orthographic,
                clip_angle: Some(30.0),
                scale: Some(150.0),
                translate: Some([160.0, 100.0]),
                ..GeoProjection::default()
            },
            style: GeoShapeStyle::default(),
        };
        let projected = super::project_features(
            &shape,
            crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: 320.0,
                h: 200.0,
            },
        )
        .unwrap();
        let paths = projected
            .iter()
            .flat_map(|feature| &feature.geometries)
            .filter_map(|geometry| match geometry {
                super::ProjectedGeometry::Path {
                    subpaths,
                    fillable: true,
                } => Some(subpaths),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(paths.len(), 1);
        assert_eq!(
            paths[0].len(),
            3,
            "two holes and one clipped shell: {paths:?}"
        );
        let signed_area = |ring: &[[f64; 2]]| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .take(ring.len())
                .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                .sum::<f64>()
        };
        let ring_is_positive = paths[0]
            .iter()
            .map(|ring| signed_area(ring) > 0.0)
            .collect::<Vec<_>>();
        assert_eq!(
            ring_is_positive[0], ring_is_positive[1],
            "both holes must retain the same winding"
        );
        assert_ne!(
            ring_is_positive[1], ring_is_positive[2],
            "shell winding must oppose the holes"
        );
    }

    #[test]
    fn albers_usa_does_not_join_separate_inset_segments() {
        let shape = GeoShape {
            features: vec![GeoFeature {
                geometry: Some(GeoGeometry::LineString(vec![
                    [-149.0, 61.0],
                    [-157.0, 21.0],
                ])),
                fill: None,
            }],
            projection: GeoProjection {
                projection_type: GeoProjectionType::AlbersUsa,
                precision: Some(0.0),
                ..GeoProjection::default()
            },
            style: GeoShapeStyle::default(),
        };
        let projected = super::project_features(
            &shape,
            crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: 320.0,
                h: 200.0,
            },
        )
        .expect("albersUsa should clip and project each inset independently");
        let path_count = projected
            .iter()
            .flat_map(|feature| &feature.geometries)
            .filter(|geometry| {
                matches!(
                    geometry,
                    super::ProjectedGeometry::Path { subpaths, .. } if !subpaths.is_empty()
                )
            })
            .count();
        assert!(
            path_count >= 2,
            "the Alaska and Hawaii portions must stay as separate paths, got {path_count}"
        );
    }

    #[test]
    fn precision_zero_bypasses_resampling_for_dense_source_lines() {
        let line = vec![[-20.0, -80.0], [20.0, 80.0]];
        let shape = GeoShape {
            features: vec![GeoFeature {
                geometry: Some(GeoGeometry::MultiLineString(vec![line; 40])),
                fill: None,
            }],
            projection: GeoProjection {
                projection_type: GeoProjectionType::Equirectangular,
                precision: Some(0.0),
                ..GeoProjection::default()
            },
            style: GeoShapeStyle::default(),
        };
        let projected = super::project_features(
            &shape,
            crate::scene::ClipRect {
                x: 0.0,
                y: 0.0,
                w: 320.0,
                h: 200.0,
            },
        )
        .expect("zero precision must project source vertices without resampling");
        let projected_vertices = projected
            .iter()
            .flat_map(|feature| &feature.geometries)
            .map(|geometry| match geometry {
                super::ProjectedGeometry::Path { subpaths, .. } => {
                    subpaths.iter().map(Vec::len).sum::<usize>()
                }
                super::ProjectedGeometry::Point { .. } => 1,
            })
            .sum::<usize>();
        assert_eq!(projected_vertices, 80);
    }

    /// Reference values from d3-geo's `geoEqualEarthRaw` / `geoNaturalEarth1Raw`.
    #[test]
    fn pseudocylindrical_projections_match_d3() {
        use d3_geo_rs::Transform;
        use geo_types::Coord;

        let point = Coord {
            x: 1.0,
            y: 47.0_f64.to_radians(),
        };
        let check = |projected: Coord<f64>, inverted: Coord<f64>, x: f64, y: f64| {
            assert!((projected.x - x).abs() < 1.0e-9, "{projected:?}");
            assert!((projected.y - y).abs() < 1.0e-9, "{projected:?}");
            assert!((inverted.x - point.x).abs() < 1.0e-9, "{inverted:?}");
            assert!((inverted.y - point.y).abs() < 1.0e-9, "{inverted:?}");
        };
        let projected = super::EqualEarth.transform(&point);
        let inverted = super::EqualEarth.invert(&projected);
        check(projected, inverted, 0.727587988340, 0.893308324948);
        let projected = super::NaturalEarth1.transform(&point);
        let inverted = super::NaturalEarth1.invert(&projected);
        check(projected, inverted, 0.776052757434, 0.827629638744);
    }
}
