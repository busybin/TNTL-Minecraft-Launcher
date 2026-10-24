//! Skin lookup through ely.by's public skins system.
//!
//! ely.by proxies both its own accounts and Mojang premium names, so a
//! nickname is enough to get a texture. See
//! <https://docs.ely.by/en/skins-system.html>.

use serde::Deserialize;
use tntl_source::{Http, SourceError};

use crate::{AuthError, valid_username, validate_skin};

const TEXTURES: &str = "https://skinsystem.ely.by/textures";

#[derive(Debug, Clone)]
pub struct OnlineSkin {
    pub nickname: String,
    pub skin: Vec<u8>,
    /// `slim` when the source publishes `metadata.model = slim`.
    pub slim: bool,
}

#[derive(Deserialize)]
struct Textures {
    #[serde(rename = "SKIN")]
    skin: Option<TextureRef>,
}

#[derive(Deserialize)]
struct TextureRef {
    url: String,
    #[serde(default)]
    metadata: Option<TextureModel>,
}

#[derive(Deserialize)]
struct TextureModel {
    model: Option<String>,
}

pub fn ely_skin(http: &Http, nickname: &str) -> Result<OnlineSkin, AuthError> {
    let nickname = nickname.trim();
    if !valid_username(nickname) {
        return Err(AuthError::InvalidName(nickname.to_string()));
    }
    let url = format!("{TEXTURES}/{nickname}?version=2");
    let body = match http.get_bytes(&url, 64 * 1024) {
        Ok(body) => body,
        // 204 means "nothing published", which the docs use instead of 404.
        Err(SourceError::Status { status: 204 | 404, .. }) => {
            return Err(AuthError::NoOnlineSkin(nickname.to_string()));
        }
        Err(error) => return Err(error.into()),
    };
    if body.is_empty() {
        return Err(AuthError::NoOnlineSkin(nickname.to_string()));
    }
    let textures: Textures =
        serde_json::from_slice(&body).map_err(|error| AuthError::Api(format!("invalid ely.by response: {error}")))?;
    let texture = textures
        .skin
        .ok_or_else(|| AuthError::NoOnlineSkin(nickname.to_string()))?;
    let png = http.get_bytes(&https(&texture.url), 2 * 1024 * 1024)?;
    validate_skin(&png)?;
    let slim = texture
        .metadata
        .and_then(|metadata| metadata.model)
        .is_some_and(|model| model.eq_ignore_ascii_case("slim"));
    Ok(OnlineSkin {
        nickname: nickname.to_string(),
        skin: png,
        slim,
    })
}

/// Texture URLs come back as plain `http://`, which some networks block.
fn https(url: &str) -> String {
    match url.strip_prefix("http://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_plain_http_texture_urls() {
        assert_eq!(https("http://example.com/a.png"), "https://example.com/a.png");
        assert_eq!(https("https://example.com/a.png"), "https://example.com/a.png");
    }

    #[test]
    fn reads_slim_from_texture_metadata() {
        let body = br#"{"SKIN":{"url":"http://x/a.png","metadata":{"model":"slim"}}}"#;
        let textures: Textures = serde_json::from_slice(body).unwrap();
        assert_eq!(textures.skin.unwrap().metadata.unwrap().model.as_deref(), Some("slim"));
    }
}
