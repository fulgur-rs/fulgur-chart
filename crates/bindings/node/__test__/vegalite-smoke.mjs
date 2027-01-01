// Run by `npm run test:vegalite`, which builds with the `vegalite` Cargo feature.
import { test } from 'node:test'
import assert from 'node:assert/strict'

import { build, schema, FulgurParseError } from '../index.js'
import { VEGALITE_BAR } from './fixtures.mjs'

test('vegalite is auto-detected', () => {
  assert.ok(build(VEGALITE_BAR).render('svg').startsWith('<svg'))
})

test('dsl override switches the parser', () => {
  assert.ok(build(VEGALITE_BAR).dsl('vegalite').render('svg').startsWith('<svg'))
  // The Vega-Lite spec is invalid chart.js.
  assert.throws(() => build(VEGALITE_BAR).dsl('chartjs').render('svg'), FulgurParseError)
})

test('schema(dsl) returns the Vega-Lite JSON schema', () => {
  assert.ok(JSON.parse(schema('vegalite')))
})
