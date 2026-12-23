//! shodo(harfrust) による決定的なテキストのシェーピングと幅計測。
//!
//! 計測・SVG・PNG の三者一致を保つため、幅とラスタ描画のグリフ配置は同じ
//! シェーピング結果([`ShapedText`])から取る。フォントは [`FontContext`] に
//! 1 回だけ登録し、(文字列, サイズ) をキーにしたシェーピング結果をレンダー間で
//! 再利用する。

use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use peniko::FontData;
use shodo::font::{FontCollection, FontOptions, SharedFontBytes};
use shodo::limits::Limits;
use shodo::style::{FontFamily, InlineStyle, LineOptions, ParagraphStyle, TextWrapMode};
use shodo::{AtomicSizes, Fragment, LayoutContext, RichText};

/// 1 フォントぶんのシェーピング結果。
#[derive(Debug)]
pub struct ShapedRun {
    /// グリフが属するフォント(face の Blob と collection index)。
    pub font: FontData,
    /// ランのフォントサイズ(px)。
    pub font_size: f32,
    /// シェーピングに使った可変軸の正規化座標(face の軸順)。静的フォントでは空。
    /// 輪郭とメトリクスはこの位置で取ると advance と一致する。
    pub coords: Vec<skrifa::instance::NormalizedCoord>,
    /// (glyph id, 行頭からの x, ベースラインからの y(下向き正))。
    pub glyphs: Vec<(u32, f32, f32)>,
}

/// 1 行ぶんのシェーピング結果。
#[derive(Debug, Default)]
pub struct ShapedText {
    /// 行の advance 幅(px)。カーニング等のシェーピング結果を含む。
    pub width: f32,
    /// 論理順ではなく表示順のラン。
    pub runs: Vec<ShapedRun>,
}

/// シェーピング結果キャッシュが保持してよい概算バイト数。超えたら全消去する。
/// `FontContext::default_font()` はプロセス全体で生き続けるため、長寿命サーバーでも
/// 入力次第でメモリが積み上がらないよう、エントリ数ではなく保持バイトで上限を設ける。
const MAX_SHAPED_CACHE_BYTES: usize = 8 * 1024 * 1024;
/// これより大きい 1 件のシェーピング結果はキャッシュしない(長いラベルで予算を食い潰さない)。
const MAX_SHAPED_ENTRY_BYTES: usize = 64 * 1024;
/// これを超えるフォントサイズの幅は線形に外挿する(shodo が丸める範囲より十分小さい)。
pub const MAX_SHAPED_FONT_SIZE: f32 = 10_000.0;
/// 行ボックスの幅。`TextWrapMode::NoWrap` で折り返しは止めているので、
/// どんなに長いラベルでもこの幅を超えて 1 行のまま伸びる。
const SINGLE_LINE_WIDTH: f32 = 1.0e7;

/// 可変フォントの `wght` / `wdth` 軸の既定値を `font-weight` / `font-width` として返す。
/// 軸がなければ CSS の既定値(400 / 100%)。
fn default_axis_position(bytes: &[u8]) -> (f32, f32) {
    use skrifa::MetadataProvider;
    let mut weight = 400.0;
    let mut width = 100.0;
    if let Ok(font) = skrifa::FontRef::from_index(bytes, 0) {
        for axis in font.axes().iter() {
            match &axis.tag().to_be_bytes() {
                b"wght" => weight = axis.default_value(),
                b"wdth" => width = axis.default_value(),
                _ => {}
            }
        }
    }
    (weight, width)
}

thread_local! {
    /// LayoutContext は !Sync なのでスレッドごとに使い回す。
    static LAYOUT_CONTEXT: RefCell<Option<LayoutContext>> = const { RefCell::new(None) };
}

/// 登録済みフォントとシェーピング結果キャッシュ。スレッド間で共有できる。
///
/// 同じフォントで多数のチャートを描くときは 1 つ作って使い回すと、フォント登録と
/// シェーピングが 1 回で済む。[`FontContext::from_shared`] は呼び出し元の
/// `Arc` をコピーせずに保持する。
pub struct FontContext {
    bytes: SharedFontBytes,
    fonts: FontCollection,
    family: String,
    /// 可変フォントの既定位置に当たる `font-weight` / `font-width`。描画側は輪郭と
    /// メトリクスを既定位置で取るので、シェーピングも同じ位置で行う。
    default_weight: f32,
    default_width: f32,
    shaped: Mutex<ShapedCache>,
}

#[derive(Default)]
struct ShapedCache {
    entries: HashMap<(String, u32), Arc<ShapedText>>,
    bytes: usize,
}

impl ShapedText {
    /// キャッシュが保持する概算バイト数(キー文字列を含む)。
    fn retained_bytes(&self, key_len: usize) -> usize {
        let glyphs: usize = self.runs.iter().map(|run| run.glyphs.len()).sum();
        key_len
            + std::mem::size_of::<ShapedText>()
            + self.runs.len() * std::mem::size_of::<ShapedRun>()
            + self
                .runs
                .iter()
                .map(|run| run.coords.len() * 2)
                .sum::<usize>()
            + glyphs * std::mem::size_of::<(u32, f32, f32)>()
    }
}

impl std::fmt::Debug for FontContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontContext")
            .field("family", &self.family)
            .field("byte_len", &self.bytes.as_ref().len())
            .finish()
    }
}

impl FontContext {
    /// フォントのバイト列をコピーして登録する。
    pub fn new(font_bytes: &[u8]) -> Result<Self, String> {
        Self::from_bytes(Arc::<[u8]>::from(font_bytes).into())
    }

    /// 呼び出し元の共有バイト列をコピーせずに登録する。
    pub fn from_shared(font_bytes: Arc<Vec<u8>>) -> Result<Self, String> {
        Self::from_bytes(font_bytes.into())
    }

    fn from_bytes(bytes: SharedFontBytes) -> Result<Self, String> {
        let family = crate::font::family_name(bytes.as_ref())
            .ok_or_else(|| "font has no family name".to_string())?;
        let fonts = FontCollection::with_options(
            &Limits::default(),
            FontOptions {
                system_fonts: false,
                ..FontOptions::default()
            },
        );
        let id = fonts
            .register_shared(bytes.clone())
            .map_err(|e| format!("{e:?}"))?;
        // shodo can accept a face that HarfRust then fails to open, and its
        // shaper panics on that (`expect("registered shaping data")`). Reject
        // such bytes here so untrusted fonts return an error, not a panic.
        if fonts.shaper_data(id).is_none() {
            return Err("font cannot be opened for shaping".to_string());
        }
        let (default_weight, default_width) = default_axis_position(bytes.as_ref());
        Ok(Self {
            bytes,
            fonts,
            family,
            default_weight,
            default_width,
            shaped: Mutex::new(ShapedCache::default()),
        })
    }

    /// 同梱フォントのプロセス共有コンテキスト。
    #[cfg(feature = "default-font")]
    pub fn default_font() -> &'static Arc<FontContext> {
        static CTX: std::sync::OnceLock<Arc<FontContext>> = std::sync::OnceLock::new();
        CTX.get_or_init(|| {
            Arc::new(
                FontContext::from_bytes(Arc::<[u8]>::from(crate::font::DEFAULT_FONT).into())
                    .expect("bundled font registers"),
            )
        })
    }

    /// 登録したフォントのバイト列。
    pub fn font_bytes(&self) -> &[u8] {
        self.bytes.as_ref()
    }

    /// 登録したフォントのファミリ名。
    pub fn family(&self) -> &str {
        &self.family
    }

    fn shape_uncached(&self, text: &str, size_px: f32) -> ShapedText {
        let style = InlineStyle {
            font_size: size_px,
            font_families: vec![FontFamily::Named(self.family.clone())],
            // 可変フォントは既定位置でシェーピングする(描画の輪郭・メトリクスと一致させる)。
            font_weight: self.default_weight,
            font_width: self.default_width,
            font_optical_sizing: false,
            // ラベルは常に 1 行。幅が SINGLE_LINE_WIDTH を超えても折り返さない。
            text_wrap_mode: TextWrapMode::NoWrap,
            ..InlineStyle::default()
        };
        let paragraph_style = ParagraphStyle {
            root: style.clone(),
            ..ParagraphStyle::default()
        };
        LAYOUT_CONTEXT.with(|slot| {
            let mut slot = slot.borrow_mut();
            let cx = slot.get_or_insert_with(LayoutContext::new);
            let Ok(paragraph) = RichText::new(&paragraph_style)
                .push(text, &style)
                .build(cx, &self.fonts)
            else {
                return ShapedText::default();
            };
            let lines = paragraph.break_all(
                cx,
                &LineOptions::default(),
                SINGLE_LINE_WIDTH,
                &AtomicSizes::EMPTY,
            );
            let mut shaped = ShapedText::default();
            for line in &lines {
                shaped.width = shaped.width.max(line.inline_size());
                for fragment in line.fragments() {
                    let Fragment::GlyphRun(run) = fragment else {
                        continue;
                    };
                    let Some(font) = run.font_data() else {
                        continue;
                    };
                    shaped.runs.push(ShapedRun {
                        font,
                        font_size: run.font_size(),
                        coords: run.normalized_coords().to_vec(),
                        glyphs: run
                            .glyphs()
                            .map(|g| (g.id, g.inline_position, g.block_offset))
                            .collect(),
                    });
                }
            }
            shaped
        })
    }

    /// `text` を `size_px` で 1 行にシェーピングした結果(キャッシュ済みなら再利用)。
    pub fn shape(&self, text: &str, size_px: f32) -> Arc<ShapedText> {
        if text.is_empty() {
            return Arc::new(ShapedText::default());
        }
        let key = (text.to_owned(), size_px.to_bits());
        if let Some(hit) = self.cache().entries.get(&key) {
            return hit.clone();
        }
        let shaped = Arc::new(self.shape_uncached(text, size_px));
        let bytes = shaped.retained_bytes(key.0.len());
        if bytes > MAX_SHAPED_ENTRY_BYTES {
            return shaped;
        }
        let mut cache = self.cache();
        if cache.bytes + bytes > MAX_SHAPED_CACHE_BYTES {
            cache.entries.clear();
            cache.bytes = 0;
        }
        if cache.entries.insert(key, shaped.clone()).is_none() {
            cache.bytes += bytes;
        }
        shaped
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, ShapedCache> {
        // キャッシュは常に完全なエントリだけを持つので、poison されても使い続けられる。
        self.shaped.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// レイアウトが使う文字列幅の計測器。
pub struct TextMeasurer<'a> {
    context: Arc<FontContext>,
    _font: PhantomData<&'a [u8]>,
}

impl<'a> TextMeasurer<'a> {
    /// `font_bytes` で計測する。同梱フォントなら共有コンテキストを使い、
    /// それ以外はバイト列をコピーして登録する(使い回すなら [`Self::with_context`])。
    pub fn new(font_bytes: &'a [u8]) -> Result<Self, String> {
        #[cfg(feature = "default-font")]
        if std::ptr::eq(font_bytes, crate::font::DEFAULT_FONT) {
            return Ok(Self::with_context(FontContext::default_font().clone()));
        }
        Ok(Self::with_context(Arc::new(FontContext::new(font_bytes)?)))
    }

    /// 既存の [`FontContext`] で計測する。
    pub fn with_context(context: Arc<FontContext>) -> Self {
        Self {
            context,
            _font: PhantomData,
        }
    }

    /// 計測に使うフォントコンテキスト。
    pub fn context(&self) -> &Arc<FontContext> {
        &self.context
    }

    /// `text` を `size_px` で 1 行にシェーピングした結果。
    ///
    /// `0..=MAX_SHAPED_FONT_SIZE` の外は上限サイズの結果を線形に拡大縮小する
    /// ([`Self::width`] と同じ規則)。shodo はサイズを丸めるので、そのまま渡すと
    /// 巨大な文字が小さく描かれてしまう。
    pub fn shape(&self, text: &str, size_px: f32) -> Arc<ShapedText> {
        if (0.0..=MAX_SHAPED_FONT_SIZE).contains(&size_px) {
            return self.context.shape(text, size_px);
        }
        let base = self.context.shape(text, MAX_SHAPED_FONT_SIZE);
        let k = size_px / MAX_SHAPED_FONT_SIZE;
        Arc::new(ShapedText {
            width: base.width * k,
            runs: base
                .runs
                .iter()
                .map(|run| ShapedRun {
                    font: run.font.clone(),
                    font_size: run.font_size * k,
                    coords: run.coords.clone(),
                    glyphs: run
                        .glyphs
                        .iter()
                        .map(|&(id, x, y)| (id, x * k, y * k))
                        .collect(),
                })
                .collect(),
        })
    }

    /// `text` を `size_px` で描いたときの advance 幅合計(px)。
    /// シェーピング(カーニング・合字)込み。未収録文字は shodo の欠落グリフ扱い。
    ///
    /// shodo はフォントサイズを有限の範囲に丸めるため、`0..=MAX_SHAPED_FONT_SIZE` の外
    /// (負値・巨大値・非有限)は上限サイズの幅を線形に拡大縮小する。これにより NaN/∞ は
    /// 従来どおり非有限として伝播し、レイアウト側のガードがそれを検出できる。
    pub fn width(&self, text: &str, size_px: f32) -> f32 {
        if (0.0..=MAX_SHAPED_FONT_SIZE).contains(&size_px) {
            self.context.shape(text, size_px).width
        } else {
            self.context.shape(text, MAX_SHAPED_FONT_SIZE).width * (size_px / MAX_SHAPED_FONT_SIZE)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::TEST_FONT;

    #[test]
    fn empty_string_is_zero_width() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        assert_eq!(m.width("", 12.0), 0.0);
    }

    #[test]
    fn wider_text_is_wider() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let a = m.width("W", 12.0);
        let b = m.width("WWW", 12.0);
        assert!(b > a && b > 0.0);
    }

    #[test]
    fn scales_with_font_size() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let small = m.width("売上", 10.0);
        let large = m.width("売上", 20.0);
        assert!((large / small - 2.0).abs() < 1e-3);
    }

    #[test]
    fn kerning_is_applied() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let pair = m.width("AV", 40.0);
        let apart = m.width("A", 40.0) + m.width("V", 40.0);
        assert!(pair < apart, "AV={pair} A+V={apart}");
    }

    #[test]
    fn shaped_glyphs_match_width() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let shaped = m.shape("Total 売上", 12.0);
        assert!(!shaped.runs.is_empty());
        let first = shaped.runs[0].glyphs[0];
        assert_eq!(first.1, 0.0);
        assert!(shaped.width > 0.0);
    }

    #[test]
    fn very_wide_labels_stay_on_one_line() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let text = "W ".repeat(2048);
        let shaped = m.shape(&text, MAX_SHAPED_FONT_SIZE);
        assert!(shaped.width > SINGLE_LINE_WIDTH, "width={}", shaped.width);
        // 折り返していれば 2 行目以降のグリフ位置は 0 付近に戻る。
        let last_x = shaped
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter())
            .map(|g| g.1)
            .fold(0.0_f32, f32::max);
        assert!(last_x > SINGLE_LINE_WIDTH, "last glyph x={last_x}");
        assert!(
            shaped
                .runs
                .iter()
                .flat_map(|r| r.glyphs.iter())
                .all(|g| g.2 == 0.0),
            "glyphs must share one baseline"
        );
    }

    #[test]
    fn huge_sizes_shape_proportionally() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let base = m.shape("AV", MAX_SHAPED_FONT_SIZE);
        let huge = m.shape("AV", 1.0e8);
        assert_eq!(huge.width, m.width("AV", 1.0e8));
        assert!((huge.width / base.width - 1.0e4).abs() < 1.0);
        let (b, h) = (&base.runs[0], &huge.runs[0]);
        assert!((h.font_size / b.font_size - 1.0e4).abs() < 1.0);
        assert!((h.glyphs[1].1 / b.glyphs[1].1 - 1.0e4).abs() < 1.0);
    }

    /// `wght` 100..900、既定 100 の可変フォント(生成スクリプトは同じディレクトリ)。
    const WGHT_VARIABLE: &[u8] = include_bytes!("../tests/fixtures/fonts/wght-variable.ttf");

    #[test]
    fn variable_fonts_shape_at_their_default_location() {
        assert_eq!(default_axis_position(WGHT_VARIABLE), (100.0, 100.0));
        let m = TextMeasurer::new(WGHT_VARIABLE).unwrap();
        // 既定位置(wght=100)の advance は 300/1000 em。CSS 既定の 400 なら 525/1000 em。
        assert!(
            (m.width("A", 100.0) - 30.0).abs() < 0.01,
            "{}",
            m.width("A", 100.0)
        );
        let shaped = m.shape("A", 100.0);
        assert!(shaped.runs[0].coords.iter().all(|c| c.to_bits() == 0));
    }

    #[test]
    fn static_fonts_shape_at_css_defaults() {
        assert_eq!(default_axis_position(TEST_FONT), (400.0, 100.0));
    }

    #[test]
    fn shaping_is_cached_and_deterministic() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        let a = m.shape("Revenue", 12.0);
        let b = m.shape("Revenue", 12.0);
        assert!(Arc::ptr_eq(&a, &b));
        let fresh = FontContext::new(TEST_FONT).unwrap();
        assert_eq!(fresh.shape("Revenue", 12.0).width, a.width);
    }

    #[test]
    fn shared_context_keeps_the_callers_allocation() {
        let bytes = Arc::new(TEST_FONT.to_vec());
        let ctx = FontContext::from_shared(bytes.clone()).unwrap();
        assert!(std::ptr::eq(ctx.font_bytes(), bytes.as_slice()));
    }

    #[test]
    fn out_of_range_sizes_extrapolate_linearly() {
        let m = TextMeasurer::new(TEST_FONT).unwrap();
        assert!(!m.width(&"A".repeat(1024), f32::MAX).is_finite());
        assert!(m.width("A", f32::NAN).is_nan());
        assert!(m.width("A", -10.0) < 0.0);
        let at_max = m.width("A", MAX_SHAPED_FONT_SIZE);
        assert!((m.width("A", MAX_SHAPED_FONT_SIZE * 2.0) - 2.0 * at_max).abs() < 1e-2);
    }

    #[test]
    fn cache_is_bounded_by_retained_bytes() {
        let ctx = FontContext::new(TEST_FONT).unwrap();
        let long = "A".repeat(8_192);
        let _ = ctx.shape(&long, 12.0);
        assert_eq!(ctx.cache().bytes, 0, "oversized results are not cached");
        for i in 0..1_000 {
            let _ = ctx.shape(&format!("label {i} {}", "x".repeat(800)), 12.0);
            assert!(ctx.cache().bytes <= MAX_SHAPED_CACHE_BYTES);
        }
    }

    #[test]
    fn invalid_font_is_err() {
        assert!(TextMeasurer::new(b"not a font").is_err());
    }

    /// Found by the `font` fuzz target: shodo registers this face, but
    /// HarfRust can't open it, and shaping used to panic.
    #[test]
    fn unshapeable_font_is_err_not_panic() {
        let bytes = include_bytes!("../tests/fixtures/fonts/fuzz-unshapeable.bin");
        assert!(FontContext::new(bytes).is_err());
        assert!(TextMeasurer::new(bytes).is_err());
    }
}
