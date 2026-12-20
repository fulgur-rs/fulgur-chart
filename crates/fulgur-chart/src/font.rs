//! 同梱フォントの提供。計測と描画で同一バイト列を使い、三者一致を保証する。

/// バイナリに埋め込んだ既定フォント（Noto Sans JP Regular, static OTF/CFF）。
#[cfg(feature = "default-font")]
pub static DEFAULT_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansJP-Regular.otf");

/// 既定フォントを無効にしたビルドでは、呼び出し元がフォントを渡す必要がある。
#[cfg(not(feature = "default-font"))]
pub static DEFAULT_FONT: &[u8] = &[];

/// 既定フォント機能を無効にしたユニットテスト用のフォント。
#[cfg(all(test, feature = "default-font"))]
pub(crate) static TEST_FONT: &[u8] = DEFAULT_FONT;

#[cfg(all(test, not(feature = "default-font")))]
pub(crate) static TEST_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSansJP-Regular.otf");

/// 既定フォントのファミリ名(font-family の主名)。
pub const DEFAULT_FAMILY: &str = "Noto Sans JP";

/// SVG `font-family` attribute used when a text mark does not choose a family.
pub(crate) const DEFAULT_SVG_FONT_FAMILY: &str = "Noto Sans JP, sans-serif";

/// フォントバイト列からファミリ名を取り出す。
///
/// typographic family(name ID 16)を優先し、無ければ family(name ID 1)を使う。
/// パース不能・ファミリ名が無い場合は `None`。英語のレコードを優先し、無ければ
/// 最初のレコードにフォールバックする。name table の順序で決まるため結果は決定的。
pub fn family_name(bytes: &[u8]) -> Option<String> {
    use skrifa::MetadataProvider;
    use skrifa::string::StringId;
    let font = skrifa::FontRef::from_index(bytes, 0).ok()?;
    // raikiri/shodo と同じく typographic family(name ID 16)を優先し、無ければ
    // family(name ID 1)を使う。静的ウェイト(Medium 等)でも CSS の family 名が揃う。
    [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME]
        .into_iter()
        .find_map(|id| {
            font.localized_strings(id)
                .english_or_first()
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "default-font")]
    #[test]
    fn default_font_parses() {
        assert!(skrifa::FontRef::new(DEFAULT_FONT).is_ok());
    }

    #[cfg(feature = "default-font")]
    #[test]
    fn family_name_of_default_font() {
        let fam = family_name(DEFAULT_FONT).expect("family name");
        assert_eq!(fam, DEFAULT_FAMILY);
    }

    #[test]
    fn family_name_of_garbage_is_none() {
        assert!(family_name(b"not a font").is_none());
    }

    #[cfg(feature = "default-font")]
    #[test]
    fn default_font_covers_ascii_kana_and_kanji() {
        use skrifa::MetadataProvider;
        let cmap = skrifa::FontRef::new(DEFAULT_FONT).unwrap().charmap();
        assert!(cmap.map('A').is_some());
        assert!(cmap.map('あ').is_some());
        assert!(cmap.map('売').is_some());
    }

    #[cfg(not(feature = "default-font"))]
    #[test]
    fn default_font_is_not_embedded_when_feature_is_disabled() {
        assert!(DEFAULT_FONT.is_empty());
    }
}
