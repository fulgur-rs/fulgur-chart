import json
import os

import fulgur_chart
import pytest

# Set to 1 when the extension was built with `maturin develop --features vegalite`.
VEGALITE = os.environ.get("FULGUR_CHART_TEST_VEGALITE") == "1"
needs_vegalite = pytest.mark.skipif(not VEGALITE, reason="built without the vegalite feature")


# ── version ──────────────────────────────────────────────────────────

def test_version_returns_string():
    v = fulgur_chart.version()
    assert isinstance(v, str)
    assert len(v) > 0


def test_version_is_semver():
    v = fulgur_chart.version()
    parts = v.split(".")
    assert len(parts) == 3, f"期待: X.Y.Z 形式, 実際: {v}"


# ── schema ───────────────────────────────────────────────────────────

def test_schema_chartjs_is_valid_json():
    s = fulgur_chart.schema("chartjs")
    parsed = json.loads(s)
    assert isinstance(parsed, dict)


@needs_vegalite
def test_schema_vegalite_is_valid_json():
    s = fulgur_chart.schema("vegalite")
    parsed = json.loads(s)
    assert isinstance(parsed, dict)


def test_schema_unknown_dsl_raises_parse_error():
    try:
        fulgur_chart.schema("unknown")
        assert False, "例外が送出されなかった"
    except fulgur_chart.FulgurParseError:
        pass


# ── テスト用フィクスチャ ───────────────────────────────────────────

CHARTJS_BAR = json.dumps({
    "type": "bar",
    "data": {
        "labels": ["A", "B"],
        "datasets": [{"data": [1, 2]}],
    },
})

VEGALITE_POINT = json.dumps({
    "mark": "point",
    "data": {"values": [{"x": 1, "y": 2}]},
    "encoding": {
        "x": {"field": "x", "type": "quantitative"},
        "y": {"field": "y", "type": "quantitative"},
    },
})


# ── render_svg ───────────────────────────────────────────────────────

def test_render_svg_chartjs_starts_with_svg_tag():
    svg = fulgur_chart.render_svg(CHARTJS_BAR)
    assert svg.startswith("<svg"), svg[:80]


@needs_vegalite
def test_render_svg_vegalite_starts_with_svg_tag():
    svg = fulgur_chart.render_svg(VEGALITE_POINT)
    assert svg.startswith("<svg"), svg[:80]


@pytest.mark.skipif(VEGALITE, reason="built with the vegalite feature")
@pytest.mark.parametrize("call", [
    lambda: fulgur_chart.render_svg(VEGALITE_POINT),
    lambda: fulgur_chart.render_image(VEGALITE_POINT, "png", dsl="vegalite"),
    lambda: fulgur_chart.schema("vegalite"),
])
def test_vegalite_is_refused_without_the_feature(call):
    with pytest.raises(fulgur_chart.FulgurParseError, match="`vegalite` feature is disabled"):
        call()


def test_render_svg_is_deterministic():
    a = fulgur_chart.render_svg(CHARTJS_BAR)
    b = fulgur_chart.render_svg(CHARTJS_BAR)
    assert a == b


def test_render_svg_with_width_height_overrides():
    # width/height を指定してもクラッシュしない
    svg = fulgur_chart.render_svg(CHARTJS_BAR, width=400.0, height=300.0)
    assert svg.startswith("<svg")


def test_render_svg_invalid_json_raises_parse_error():
    try:
        fulgur_chart.render_svg("not json")
        assert False, "例外が送出されなかった"
    except fulgur_chart.FulgurParseError:
        pass


def test_render_svg_strict_unknown_key_raises_strict_error():
    spec = json.dumps({
        "type": "bar",
        "data": {"labels": ["A"], "datasets": [{"data": [1]}]},
        "unknownKey": "value",
    })
    try:
        fulgur_chart.render_svg(spec, strict=True)
        assert False, "strict モードで例外が送出されなかった"
    except fulgur_chart.FulgurStrictError:
        pass


def test_strict_error_is_subclass_of_parse_error():
    assert issubclass(fulgur_chart.FulgurStrictError, fulgur_chart.FulgurParseError)


def test_parse_error_is_subclass_of_value_error():
    assert issubclass(fulgur_chart.FulgurParseError, ValueError)


# ── render_image / render_png ─────────────────────────────────────

PNG_MAGIC = b"\x89PNG"


def test_render_image_png_returns_bytes_starting_with_magic():
    data = fulgur_chart.render_image(CHARTJS_BAR, "png")
    assert isinstance(data, bytes)
    assert data[:4] == PNG_MAGIC, f"PNGマジックが期待値と異なる: {data[:4]!r}"


def test_render_png_returns_bytes_starting_with_magic():
    data = fulgur_chart.render_png(CHARTJS_BAR)
    assert isinstance(data, bytes)
    assert data[:4] == PNG_MAGIC


def test_render_image_is_deterministic():
    a = fulgur_chart.render_image(CHARTJS_BAR, "png")
    b = fulgur_chart.render_image(CHARTJS_BAR, "png")
    assert a == b


def test_render_png_equals_render_image_png():
    """render_png は render_image(spec, 'png') の薄いラッパーであること。"""
    a = fulgur_chart.render_image(CHARTJS_BAR, "png")
    b = fulgur_chart.render_png(CHARTJS_BAR)
    assert a == b


def test_render_image_unknown_format_raises_parse_error():
    try:
        fulgur_chart.render_image(CHARTJS_BAR, "jpeg")
        assert False, "例外が送出されなかった"
    except fulgur_chart.FulgurParseError:
        pass


def test_render_error_is_subclass_of_runtime_error():
    assert issubclass(fulgur_chart.FulgurRenderError, RuntimeError)


def test_strict_invalid_data_keeps_parse_error_priority():
    spec = '{"type":"bar","data":false,"unknownKey":true}'
    try:
        fulgur_chart.render_svg(spec, strict=True)
        assert False, "expected ParseError"
    except fulgur_chart.FulgurParseError as error:
        assert type(error) is fulgur_chart.FulgurParseError
