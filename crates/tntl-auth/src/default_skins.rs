//! Skins the launcher ships with, so an offline account has something to wear
//! without an online skin service. All of them are original artwork.

pub const DEFAULT_SKINS: [&str; 6] = ["classic", "ember", "ocean", "moss", "sun", "violet"];

/// PNG bytes of one built-in skin.
pub fn default_skin_image(key: &str) -> Option<&'static [u8]> {
    let bytes: &'static [u8] = match key {
        "classic" => include_bytes!("../assets/skins/classic.png"),
        "ember" => include_bytes!("../assets/skins/ember.png"),
        "ocean" => include_bytes!("../assets/skins/ocean.png"),
        "moss" => include_bytes!("../assets/skins/moss.png"),
        "sun" => include_bytes!("../assets/skins/sun.png"),
        "violet" => include_bytes!("../assets/skins/violet.png"),
        _ => return None,
    };
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_skins_are_valid_pngs() {
        for key in DEFAULT_SKINS {
            let bytes = default_skin_image(key).expect("listed skin has bytes");
            let (width, height) = crate::png_dimensions(bytes).expect("valid png");
            assert_eq!((width, height), (64, 64), "{key}");
        }
        assert!(default_skin_image("nope").is_none());
    }
}
