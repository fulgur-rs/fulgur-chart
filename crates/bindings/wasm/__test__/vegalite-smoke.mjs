// Run by `npm run test:vegalite`, which builds with the `vegalite` Cargo feature.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'

import init, { build, render, schema, FulgurParseError } from '../index.js'
import { PNG_MAGIC, VEGALITE_BAR, VEGALITE_RULE_RANGE, VEGALITE_TICK } from './fixtures.mjs'

const wasmUrl = new URL('../pkg/fulgur_chart_wasm_bg.wasm', import.meta.url)
await init({ module_or_path: await readFile(fileURLToPath(wasmUrl)) })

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

test('rule and tick marks render', () => {
  assert.match(build(VEGALITE_RULE_RANGE).render('svg'), /<line[^>]*stroke="#ff0000"/)
  assert.match(build(VEGALITE_TICK).render('svg'), /<rect[^>]*fill="#ff0000"/)
  assert.deepEqual(render(VEGALITE_TICK, 'png').subarray(0, 4), PNG_MAGIC)
})
