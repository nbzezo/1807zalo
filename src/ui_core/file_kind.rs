//! The badge of a file in a grid of attachments.

/// Short kind badge for a file name: "DOC", "XLS", "PDF", "ẢNH" or the extension itself.
pub fn file_kind(name: &str, is_image: bool) -> String {
    if is_image {
        return "ẢNH".into();
    }
    let extension = name.rsplit_once('.').map(|(_, ext)| ext.to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "doc" | "docx" | "odt" | "rtf" => "DOC".into(),
        "xls" | "xlsx" | "ods" | "csv" => "XLS".into(),
        "ppt" | "pptx" | "odp" => "PPT".into(),
        "pdf" => "PDF".into(),
        "zip" | "rar" | "7z" => "ZIP".into(),
        "" => "TỆP".into(),
        other => other.chars().take(4).collect::<String>().to_uppercase(),
    }
}
