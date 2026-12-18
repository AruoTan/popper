use cpui::IconName;
pub fn action(name: &str) -> IconName {
    use IconName::*;
    match name {
        "languages" | "globe" => Globe,
        "book-open" => Bookmark,
        "scan-text" | "file-text" => FileText,
        "sparkles" => Star,
        "wand-sparkles" | "wand-2" => PenTool,
        "message-circle-question" | "message-circle" => MessageCircle,
        "search" => Search,
        "copy" => Copy,
        "code" => Code,
        "terminal" => Terminal,
        "file-question" | "lightbulb" => Lightbulb,
        "check-circle" => Check,
        "pen-line" => Edit,
        _ => Star,
    }
}
