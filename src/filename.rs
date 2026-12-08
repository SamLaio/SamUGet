use std::time::Duration;

use anyhow::{Context, Result, ensure};
use percent_encoding::percent_decode_str;
use reqwest::{Url, blocking::Client, header::CONTENT_DISPOSITION};

pub(super) fn resolve(url: &Url) -> Result<String> {
    ensure!(
        matches!(url.scheme(), "http" | "https"),
        "請使用 HTTP 或 HTTPS 網址"
    );
    // A signed link can authorize only one request. Use its supplied name without probing it.
    let mut signed = false;
    let mut name = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "sign" | "signature" if !value.is_empty() => signed = true,
            "name" if name.is_none() => name = safe_name(&value),
            _ => {}
        }
    }
    if signed && let Some(name) = name {
        return Ok(name);
    }
    let response = Client::builder()
        .timeout(Duration::from_secs(15))
        .build()?
        .get(url.clone())
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(reqwest::Error::without_url)
        .context("無法讀取來源檔名")?;
    let header = response
        .headers()
        .get(CONTENT_DISPOSITION)
        .and_then(|value| std::str::from_utf8(value.as_bytes()).ok());
    Ok(suggested_name(header, response.url()))
}

pub(super) fn suggested_name(header: Option<&str>, url: &Url) -> String {
    let header_name = header.and_then(disposition_name);
    let url_name = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .and_then(|segment| percent_decode_str(segment).decode_utf8().ok())
        .and_then(|name| safe_name(&name));
    header_name
        .or(url_name)
        .unwrap_or_else(|| "download".into())
}

fn disposition_name(header: &str) -> Option<String> {
    let mut quoted = false;
    let mut escaped = false;
    let parameters = header.split(|character| {
        if escaped {
            escaped = false;
            return false;
        }
        match character {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ';' if !quoted => return true,
            _ => {}
        }
        false
    });
    let mut fallback = None;
    for parameter in parameters.skip(1) {
        let Some((key, value)) = parameter.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if key.eq_ignore_ascii_case("filename*")
            && let Some((encoding, remainder)) = value.split_once('\'')
            && encoding.eq_ignore_ascii_case("utf-8")
            && let Some((_, encoded)) = remainder.split_once('\'')
            && let Ok(decoded) = percent_decode_str(encoded).decode_utf8()
            && let Some(name) = safe_name(&decoded)
        {
            return Some(name);
        }
        if key.eq_ignore_ascii_case("filename") {
            fallback = safe_name(value.trim_matches('"'));
        }
    }
    fallback
}

pub(super) fn safe_name(value: &str) -> Option<String> {
    let basename = value
        .rsplit(['/', '\\'])
        .next()?
        .trim()
        .trim_end_matches([' ', '.']);
    if basename.is_empty() {
        return None;
    }
    let mut name = basename.replace(
        |character: char| character.is_control() || "<>:\"|?*".contains(character),
        "_",
    );
    let stem = name.split('.').next()?.trim_end().to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "NUL" | "AUX" | "PRN" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    {
        name.insert(0, '_');
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_extended_filename_and_preserves_quoted_semicolons() {
        let url = Url::parse("https://example.com/download.php").unwrap();
        assert_eq!(
            suggested_name(
                Some("attachment; filename=test.zip; filename*=UTF-8''%E6%B8%AC%E8%A9%A6.zip"),
                &url
            ),
            "測試.zip"
        );
        assert_eq!(
            suggested_name(Some("attachment; filename=\"a;b.zip\""), &url),
            "a;b.zip"
        );
    }

    #[test]
    fn isolates_server_paths_and_falls_back_to_url() {
        let url = Url::parse("https://example.com/a%20b.zip?file=123").unwrap();
        assert_eq!(
            suggested_name(Some("attachment; filename=../../CON.zip"), &url),
            "_CON.zip"
        );
        assert_eq!(suggested_name(None, &url), "a b.zip");
    }
}
