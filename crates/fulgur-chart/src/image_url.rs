//! Image reference validation shared by the Vega-Lite frontend and the IR guard.

pub(crate) fn validate_image_url(url: &str, max_bytes: usize) -> Result<(), String> {
    let invalid = || "image URL is invalid or uses an unsupported scheme".to_string();
    if url.is_empty()
        || url.len() > max_bytes
        || url.chars().any(char::is_control)
        || url.chars().any(char::is_whitespace)
    {
        return Err(invalid());
    }
    let Some((scheme, remainder)) = url.split_once(':') else {
        return Err(invalid());
    };
    if scheme.eq_ignore_ascii_case("data") {
        let Some((metadata, payload)) = remainder.split_once(',') else {
            return Err(invalid());
        };
        let media_type = metadata.split(';').next().unwrap_or_default();
        let Some((media, subtype)) = media_type.split_once('/') else {
            return Err(invalid());
        };
        let valid_subtype = !subtype.is_empty()
            && subtype
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte));
        if !media.eq_ignore_ascii_case("image") || !valid_subtype || payload.is_empty() {
            return Err(invalid());
        }
        if !url
            .bytes()
            .enumerate()
            .all(|(index, byte)| valid_uri_byte(url.as_bytes(), index, byte))
        {
            return Err(invalid());
        }
        return Ok(());
    }
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return Err(invalid());
    }
    if !remainder.starts_with("//") {
        return Err(invalid());
    }
    // Keep URL validation self-contained so the WASM core does not pull in an IDNA database.
    let authority = remainder
        .strip_prefix("//")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .unwrap_or_default();
    if !valid_http_authority(authority)
        || !url
            .bytes()
            .enumerate()
            .all(|(index, byte)| valid_uri_byte(url.as_bytes(), index, byte))
    {
        return Err(invalid());
    }
    Ok(())
}

fn valid_http_authority(authority: &str) -> bool {
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = bracketed.split_once(']') else {
            return false;
        };
        if ipv6.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        let port = if tail.is_empty() {
            None
        } else if let Some(port) = tail.strip_prefix(':') {
            Some(port)
        } else {
            return false;
        };
        (ipv6, port)
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host, Some(port)),
            Some(_) => return false,
            None => (authority, None),
        };
        (host, port)
    };
    if host.is_empty() {
        return false;
    }
    if !host.contains(':') {
        let hostname = host.strip_suffix('.').unwrap_or(host);
        if hostname.is_empty()
            || hostname.split('.').any(|label| {
                label.is_empty()
                    || label.starts_with('-')
                    || label.ends_with('-')
                    || !label.chars().all(|character| {
                        character.is_alphanumeric() || matches!(character, '-' | '_')
                    })
            })
        {
            return false;
        }
    }
    port.is_none_or(|port| !port.is_empty() && port.parse::<u16>().is_ok())
}

fn valid_uri_byte(bytes: &[u8], index: usize, byte: u8) -> bool {
    if byte == b'%' {
        return bytes
            .get(index + 1..index + 3)
            .is_some_and(|digits| digits.len() == 2 && digits.iter().all(u8::is_ascii_hexdigit));
    }
    !byte.is_ascii()
        || byte.is_ascii_alphanumeric()
        || b"-._~:/?#[]@!$&'()*+,;=".contains(&byte)
        || byte == b','
}
