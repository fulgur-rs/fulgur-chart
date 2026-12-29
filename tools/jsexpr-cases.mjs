// Generates the expected values for `src/jsexpr.rs` by running each formatter in Node.js.
//   node tools/jsexpr-cases.mjs > crates/fulgur-chart/tests/fixtures/jsexpr_cases.json
//   node tools/jsexpr-cases.mjs --random 20000 7 > cases.json   (JSEXPR_CASES=cases.json cargo test jsexpr)
// Each case is [source, input as JSON text, result]. The input stays text because serde_json
// reads some doubles one unit off in the last place.
const evaluate = (src, value) => {
  const result = (0, eval)(`(${src}\n)`)(value);
  return result === null ? null : String(result);
};

const FIXED = [
  ['(v) => v + "円"', [0, -0.5, 1500, 1e21, 1e-7, 'a', null]],
  ["v => '$' + v", [12.5]],
  ['(v) => v >= 1000 ? (v / 1000).toFixed(1) + "k" : `${v}円`', [999, 1000, 1250, 1350]],
  ['function (value) { return Math.round(value * 100) + "%"; }', [0.23, 0.285, -0.025]],
  ['function named(value) { return value }', [1]],
  ['v => { return v; }', [1]],
  ['() => "\\u25AE"', [1]],
  ['v => v.toFixed(0)', [0.5, 1.5, 2.5, -1.5, -0.4, 1e21]],
  ['v => v.toFixed(2)', [1.005, -0.0001, 1.45, 0, 123456.789]],
  ['v => v.toFixed()', [1.6]],
  ['v => v.toFixed(20)', [1e-300, 5e-324, 1e-20, 5e-21, 4.9e-21, 0.1, -1e-30]],
  ['v => "" + v', [1e-300, 5e-324, 2 ** -25, 2 ** -26, 2 ** -27, 2 ** -30, 3 * 2 ** -28, 2 ** 60, 2 ** 70, 2 ** 130, 1e40, 1.5e41, 1.7e308]],
  ['() => (-0).toFixed(1)', [0]],
  ['() => -1.5.toFixed(0)', [0]],
  ['v => Math.round(v)', [-2.5, 2.5, -0.5, 0.49999999999999994, 4503599627370497]],
  ['v => 1 / Math.round(v)', [-0.5, 0.2, -0.2]],
  ['v => 1 / Math.ceil(v)', [-0.5]],
  ['v => 1 / Math.trunc(v)', [-0.5]],
  ['v => Math.floor(v) + Math.ceil(v) + Math.trunc(v) + Math.abs(v)', [-1.5, 1.5]],
  ['v => Math.max(v, 3) + ":" + Math.min(v, 3) + ":" + Math.max() + ":" + Math.min()', [1, 5]],
  ['() => 1 / Math.max(-0, 0) + ":" + 1 / Math.min(0, -0)', [0]],
  ['v => Math.max(v, 1)', ['x', '7', null]],
  ['v => 1 + v', [1, '1', null]],
  ['v => v - 1', ['3', ' 0x10 ', '', 'x', null]],
  ['v => v || "none"', [0, '', null, 'a', 3]],
  ['v => v && "some"', [0, '', 3]],
  ['v => !v + "/" + !!v', [0, 1, '', 'a']],
  ['v => v === 1 ? "s" : v == 1 ? "l" : "n"', [1, '1', 2]],
  ['v => (v !== 1) + "," + (v != 1)', [1, '1', 2]],
  ['v => (v == null) + "," + (v == 0) + "," + (v == "")', [null, 0, '', '0']],
  ['v => v > 9 ? "big" : "small"', [10, '10', 'x']],
  ['v => (v < "9") + "," + (v >= "10")', ['10', 10, 'あ']],
  ['() => "\u{ff5e}" < "\u{1f600}"', [0]],
  ['v => v % 3', [7, -7, 5.5]],
  ['v => 2 + 3 * v - 4 / 2', [5]],
  ['v => 10 - 3 - v', [2]],
  ['v => v ? 1 : v === 0 ? 2 : 3', [0, 1, '']],
  ['v => v?.5:1', [0, 1]],
  ['v => - -v', [3]],
  ['v => +v + 1', ['2']],
  ['v => `a${v}b${`c${v + 1}`}d`', [1]],
  ['v => `$${v} \\` \\${v}`', [1]],
  ['() => "\\x41\\u0042\\u{1F600}\\uD83D\\uDE00\\n\\t\\\'"', [0]],
  ['v => v.toString()', [0.1, 'a']],
  ['v => String(v) + Number(v)', [1.5, '2', null]],
  ['v => v.toLocaleString()', [1234567.8915, 1.0005, 0.0005, -0.0001, 0, 999.9995, 1e21, 1.5e22, 1e-7, -1234.5, 100]],
  ['v => v.toLocaleString("en-US")', [1234.5]],
  ['() => (0 / 0).toLocaleString() + (-1 / 0).toLocaleString() + (-0).toLocaleString()', [0]],
  ['v => /* c */ v // tail', [1]],
  ['(v, ctx) => v', [1]],
  ['v => .5 + 5. + 1e3 + 1.5E-3 + v', [0]],
  ['() => 0.1 + 0.2', [0]],
  ['v => Number(v)', ['Infinity', ' -Infinity ', '+Infinity', 'infinity', 'inf', 'nan', '1e999', '-1e999', '1e5', '.', '0b11', '-0x1']],
];

function random(count, seed) {
  let state = seed >>> 0;
  const next = () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const pick = (items) => items[Math.floor(next() * items.length)];
  const number = () =>
    pick([
      () => String(Math.floor(next() * 20)),
      () => String(Math.round(next() * 1e5) / 1000),
      () => String(next() * 10 ** Math.floor(next() * 40 - 15)),
      () => pick(['0', '0.5', '1.005', '1e21', '1e-7', '1000', '0.285']),
    ])();
  const expr = (d) => {
    if (d <= 0) return pick(['v', 'v', number(), pick(['""', '"a"', '"12"', '" 7 "', '"円"', 'null', 'true', 'false'])]);
    const e = () => expr(d - 1);
    return pick([
      () => `${e()} ${pick(['+', '+', '-', '*', '/', '%'])} ${e()}`,
      () => `${e()} ${pick(['<', '>', '<=', '>=', '===', '!==', '==', '!='])} ${e()}`,
      () => `${e()} ${pick(['&&', '||'])} ${e()}`,
      () => `${e()} ? ${e()} : ${e()}`,
      () => `(${e()})`,
      () => `${pick(['!', '-', '+'])}(${e()})`,
      () => `Math.${pick(['round', 'floor', 'ceil', 'trunc', 'abs'])}(${e()})`,
      () => `Math.${pick(['min', 'max'])}(${e()}, ${e()})`,
      () => `Number(${e()}).toFixed(${Math.floor(next() * 6)})`,
      () => `Number(${e()}).toLocaleString()`,
      () => `String(${e()})`,
      () => '`x${' + e() + '}y`',
    ])();
  };
  const values = () => pick([() => Number(number()), () => -Number(number()) || 0, () => pick(['', 'a', '12', null])])();
  return Array.from({ length: count }, () => [`(v) => ${expr(1 + Math.floor(next() * 4))}`, [values()]]);
}

const [mode, count, seed] = process.argv.slice(2);
const cases = mode === '--random' ? random(Number(count), Number(seed)) : FIXED;
const rows = cases.flatMap(([src, values]) => values.map((v) => JSON.stringify([src, JSON.stringify(v), evaluate(src, v)])));
process.stdout.write(`[\n${rows.join(',\n')}\n]\n`);
