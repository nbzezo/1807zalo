//! Pictures of the reactions Zalo offers. Other reactions are drawn as text.

pub fn emoji_to_tex_key(emoji: &str) -> &'static str {
    match emoji.trim() {
        "👍" | "/-strong" => "like",
        "❤️" | "❤" | "/-heart" => "heart",
        "😆" | ":>" => "smile",
        "😮" | ":o" => "surprised",
        "😢" | ":-((" => "cry",
        "😠" | ":-h" => "rage",
        _ => "",
    }
}

/// The bundled pictures by the names of [`emoji_to_tex_key`].
pub const PICTURES: [(&str, &[u8]); 6] = [
    ("like", include_bytes!("../assets/emojis/like.png")),
    ("heart", include_bytes!("../assets/emojis/heart.png")),
    ("smile", include_bytes!("../assets/emojis/smile.png")),
    ("surprised", include_bytes!("../assets/emojis/surprised.png")),
    ("cry", include_bytes!("../assets/emojis/cry.png")),
    ("rage", include_bytes!("../assets/emojis/rage.png")),
];
