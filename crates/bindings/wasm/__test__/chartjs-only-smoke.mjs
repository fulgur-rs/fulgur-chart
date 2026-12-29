import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { fileURLToPath } from 'node:url'

import init, { render, schema, FulgurParseError } from '../index.js'

const wasmUrl = new URL('../pkg/fulgur_chart_wasm_bg.wasm', import.meta.url)
await init({ module_or_path: await readFile(fileURLToPath(wasmUrl)) })

const BAR = JSON.stringify({ type: 'bar', data: { labels: ['A'], datasets: [{ data: [1] }] } })
const VEGA = JSON.stringify({
  mark: 'bar',
  data: { values: [{ x: 'A', y: 1 }] },
  encoding: { x: { field: 'x' }, y: { field: 'y', type: 'quantitative' } },
})
const refused = (error) =>
  error instanceof FulgurParseError && /`vegalite` feature is disabled/.test(error.message)

test('chartjs-only build renders chart.js specs', () => {
  assert.ok(render(BAR, 'svg').startsWith('<svg'))
  assert.ok(JSON.parse(schema('chartjs')))
})

test('chartjs-only build refuses Vega-Lite with the reason', () => {
  assert.throws(() => render(VEGA, 'svg'), refused)
  assert.throws(() => render(VEGA, 'svg', { dsl: 'vegalite' }), refused)
  assert.throws(() => schema('vegalite'), refused)
})
