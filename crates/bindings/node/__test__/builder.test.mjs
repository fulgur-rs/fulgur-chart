import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createRequire } from 'node:module'

import {
  build,
  render,
  schema,
  version,
  FulgurParseError,
  FulgurStrictError,
  FulgurRenderError,
} from '../index.js'
import { BAR, LINE, VEGALITE_BAR, PNG_MAGIC } from './fixtures.mjs'

const startsWithPngMagic = (buf) => Buffer.isBuffer(buf) && buf.subarray(0, 4).equals(PNG_MAGIC)

// --- meta ---

test('version() returns a semver string', () => {
  assert.equal(typeof version(), 'string')
  assert.match(version(), /^\d+\.\d+\.\d+/)
})

// --- rendering ---

test("build(spec).render('svg') returns an SVG string", () => {
  const out = build(BAR).render('svg')
  assert.equal(typeof out, 'string')
  assert.ok(out.startsWith('<svg'), `expected <svg, got ${out.slice(0, 20)}`)
})

test("build(spec).render('png') returns a PNG Buffer", () => {
  const out = build(BAR).render('png')
  assert.ok(Buffer.isBuffer(out), 'expected a Buffer')
  assert.ok(startsWithPngMagic(out), 'expected PNG magic bytes')
})

test("webp format returns a RIFF/WEBP Buffer", () => {
  const outputs = [build(BAR).render('webp'), build(BAR).format('webp').render(), render(BAR, 'webp')]
  for (const out of outputs) {
    assert.ok(Buffer.isBuffer(out), 'expected a Buffer')
    assert.equal(out.toString('ascii', 0, 4), 'RIFF')
    assert.equal(out.toString('ascii', 8, 12), 'WEBP')
  }
})

// --- format precedence: argument > .format() setter > default 'svg' ---

test("default format is 'svg'", () => {
  assert.ok(build(BAR).render().startsWith('<svg'))
})

test('.format() setter is used when no argument', () => {
  assert.ok(startsWithPngMagic(build(BAR).format('png').render()))
})

test('render argument overrides .format() setter', () => {
  const out = build(BAR).format('png').render('svg')
  assert.ok(out.startsWith('<svg'), "render('svg') must win over .format('png')")
})

test('undefined argument falls back to setter or default', () => {
  assert.ok(build(BAR).render(undefined).startsWith('<svg'))
  assert.ok(startsWithPngMagic(build(BAR).format('png').render(undefined)))
})

test('explicit null/false format is invalid, not silently rendered', () => {
  // A non-undefined falsy format must NOT fall back; it is an invalid format.
  assert.throws(() => build(BAR).render(null), FulgurParseError)
  assert.throws(() => build(BAR).render(false), FulgurParseError)
  assert.throws(() => build(BAR).format('png').render(null), FulgurParseError)
})

test('an explicitly stored format(null) is forwarded, not defaulted to svg', () => {
  // Only an unset .format() falls back to svg; .format(null) is an explicit (invalid) value,
  // so render() forwards it (matching render(null)) instead of silently rendering svg.
  assert.throws(() => build(BAR).format(null).render(), FulgurParseError)
})

// --- chainable setters: width/height/scale/dsl/strict ---

test('a polluted Object.prototype.format does not change the default format', () => {
  Object.prototype.format = null
  try {
    assert.match(build(BAR).render(), /^<svg/)
  } finally {
    delete Object.prototype.format
  }
})

test('width/height override', () => {
  // A Chart.js chart that keeps its aspect ratio (bar: 2) fits inside the size, as in a
  // Chart.js container; without the ratio it fills the size.
  const big = build(BAR).width(1234).height(567).render('svg')
  assert.ok(big.includes('width="1134"'))
  assert.ok(big.includes('height="567"'))
  const fill = build(BAR.replace('{"type":"bar",', '{"type":"bar","options":{"maintainAspectRatio":false},'))
    .width(1234)
    .height(567)
    .render('svg')
  assert.ok(fill.includes('width="1234"'))
  assert.ok(fill.includes('height="567"'))
})

test('scale changes the png output', () => {
  const a = build(BAR).scale(1.0).render('png')
  const b = build(BAR).scale(2.0).render('png')
  assert.ok(!a.equals(b), 'scale should change the rasterized output')
})

test('dsl override switches the parser', () => {
  // VEGALITE_BAR auto-detects vegalite, which the default build refuses; forcing chartjs
  // must reach the chart.js parser, which fails for another reason.
  const disabled = /`vegalite` feature is disabled/
  const isParseError = (error) => error instanceof FulgurParseError
  assert.throws(
    () => build(VEGALITE_BAR).render('svg'),
    (error) => isParseError(error) && disabled.test(error.message),
  )
  assert.throws(
    () => build(VEGALITE_BAR).dsl('chartjs').render('svg'),
    (error) => isParseError(error) && !disabled.test(error.message),
  )
})

// --- builder is reusable; setters chain; renders are deterministic ---

test('setters return this for chaining', () => {
  const b = build(BAR)
  assert.equal(b.width(800), b)
  assert.equal(b.strict(false), b)
})

test('builder reuse is deterministic', () => {
  const b = build(BAR)
  assert.equal(b.render('svg'), b.render('svg'))
  assert.ok(b.render('png').equals(b.render('png')))
})

test('builder is reconfigurable between renders', () => {
  const b = build(BAR)
  const small = b.width(400).render('svg')
  const big = b.width(1234).render('svg')
  assert.ok(small.includes('width="400"'))
  // The default 450px tall container holds a 900px wide 2:1 bar chart.
  assert.ok(big.includes('width="900"'))
})

// --- errors (call-site classification preserved) ---

test('unknown format raises ParseError', () => {
  assert.throws(() => build(BAR).render('zzz'), FulgurParseError)
})

test('invalid JSON raises ParseError', () => {
  assert.throws(() => build('not json').render('svg'), FulgurParseError)
})

test('undetectable DSL raises ParseError', () => {
  assert.throws(() => build('{"labels":[]}').render('svg'), FulgurParseError)
})

test('unknown dsl raises ParseError', () => {
  assert.throws(() => build(BAR).dsl('zzz').render('svg'), FulgurParseError)
})

test('strict mode unknown key raises StrictError', () => {
  const spec = '{"type":"bar","data":{"labels":[],"datasets":[]},"bogusKey":1}'
  assert.throws(() => build(spec).strict().render('svg'), FulgurStrictError)
})

test('StrictError is a ParseError subclass', () => {
  const spec = '{"type":"bar","data":{"labels":[],"datasets":[]},"bogusKey":1}'
  assert.throws(() => build(spec).strict().render('svg'), FulgurParseError)
  assert.ok(FulgurStrictError.prototype instanceof FulgurParseError)
})

test('dimension over the limit raises ParseError', () => {
  assert.throws(() => build(BAR).width(40000).render('svg'), FulgurParseError)
})

// font-error asymmetry: SVG path -> ParseError, image path -> RenderError
test('invalid font on the svg path raises ParseError', () => {
  assert.throws(() => build(BAR).font(Buffer.from('not a font')).render('svg'), FulgurParseError)
})

test('invalid font on the image path raises RenderError', () => {
  assert.throws(() => build(BAR).font(Buffer.from('not a font')).render('png'), FulgurRenderError)
})

// font accepts a plain Uint8Array (not only Buffer): the napi boundary converts it, so the
// bytes reach the Rust font parser and an invalid font surfaces as FulgurParseError (svg path)
// rather than a raw napi conversion error. Locks the `font: Buffer | Uint8Array` type claim.
test('font accepts a plain Uint8Array at the native boundary', () => {
  const bad = new Uint8Array([1, 2, 3, 4])
  assert.equal(Buffer.isBuffer(bad), false)
  assert.throws(() => build(BAR).font(bad).render('svg'), FulgurParseError)
})

// --- low-level render primitive (the builder calls it) ---

test('direct render primitive', () => {
  assert.ok(render(BAR, 'svg').startsWith('<svg'))
  assert.ok(startsWithPngMagic(render(BAR, 'png')))
  assert.ok(render(BAR, 'svg', { width: 800 }).includes('width="800"'))
})

test('direct render equals builder render', () => {
  assert.ok(render(BAR, 'png', { width: 640 }).equals(build(BAR).width(640).render('png')))
  assert.equal(render(LINE, 'svg'), build(LINE).render('svg'))
})

// --- schema / version meta functions ---

test('schema(dsl) returns JSON schema strings', () => {
  assert.ok(JSON.parse(schema('chartjs')))
})

test('schema unknown dsl raises ParseError', () => {
  assert.throws(() => schema('zzz'), FulgurParseError)
})

test('schema with a non-string dsl raises ParseError (never a raw napi error)', () => {
  // null/false are coerced to a string at the boundary and rejected as an unsupported DSL,
  // not surfaced as a raw napi conversion error.
  assert.throws(() => schema(null), FulgurParseError)
  assert.throws(() => schema(false), FulgurParseError)
})

// --- public surface lock ---

test('public surface is exactly the documented exports', () => {
  const require = createRequire(import.meta.url)
  const pkg = require('../index.js')
  assert.deepEqual(
    Object.keys(pkg).sort(),
    [
      'FulgurParseError',
      'FulgurRenderError',
      'FulgurStrictError',
      'build',
      'render',
      'schema',
      'version',
    ].sort(),
  )
})

test('strict invalid data remains ParseError even with an unknown key', () => {
  const spec = JSON.stringify({ type: 'bar', data: false, unknownKey: true })
  assert.throws(() => build(spec).strict().render('svg'),
    error => error.constructor === FulgurParseError)
})
