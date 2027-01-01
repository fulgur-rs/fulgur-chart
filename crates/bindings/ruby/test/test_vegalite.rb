# frozen_string_literal: true

require_relative "test_helper"
require "json"

class TestVegalite < Minitest::Test
  DISABLED = /`vegalite` feature is disabled/

  def test_vegalite_autodetected
    skip "built without the vegalite feature" unless VEGALITE
    assert FulgurChart.build(Fixtures::VEGALITE_BAR).render(:svg).start_with?("<svg")
  end

  def test_vegalite_schema_is_json
    skip "built without the vegalite feature" unless VEGALITE
    assert_kind_of Hash, JSON.parse(FulgurChart.schema("vegalite"))
  end

  def test_vegalite_is_refused_without_the_feature
    skip "built with the vegalite feature" if VEGALITE
    [
      -> { FulgurChart.build(Fixtures::VEGALITE_BAR).render(:svg) },
      -> { FulgurChart.build(Fixtures::VEGALITE_BAR).dsl(:vegalite).render(:png) },
      -> { FulgurChart.schema("vegalite") },
    ].each do |call|
      assert_match DISABLED, assert_raises(FulgurChart::ParseError, &call).message
    end
  end

  def test_dsl_override_switches_parser
    # VEGALITE_BAR auto-detects vegalite; forcing chartjs must actually switch the parser
    # (the vegalite spec is invalid chartjs) → a chart.js ParseError in every build.
    error = assert_raises(FulgurChart::ParseError) do
      FulgurChart.build(Fixtures::VEGALITE_BAR).dsl(:chartjs).render(:svg)
    end
    refute_match DISABLED, error.message
  end
end
