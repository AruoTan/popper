use base64::{Engine, engine::general_purpose::STANDARD};
use cpui::Bitmap;
use popper_core::quick_ask::{
    Attachment, MAX_ATTACHMENT_BYTES, MAX_TOTAL_BYTES, validate_attachments,
};
use std::{fs, io::Read, path::PathBuf};

#[derive(Clone)]
pub struct SelectedAttachment {
    pub id: String,
    pub size: usize,
    pub payload: Attachment,
    pub preview: Option<Bitmap>,
}

pub fn read_attachments_from_paths(
    existing: &[SelectedAttachment],
    paths: &[PathBuf],
) -> Result<Vec<SelectedAttachment>, String> {
    let mut total = existing.iter().map(|a| a.size).sum::<usize>();
    let mut files = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("附件名称无效")?;
        if name.trim().is_empty()
            || name.chars().count() > 255
            || name.chars().any(char::is_control)
        {
            return Err("附件名称无效".into());
        }
        let meta = fs::metadata(path).map_err(|e| format!("无法读取 {name}：{e}"))?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ATTACHMENT_BYTES as u64 {
            return Err(format!("{name} 不是普通文件、为空或超过 8 MB"));
        }
        let size = meta.len() as usize;
        total += size;
        if total > MAX_TOTAL_BYTES {
            return Err("附件总大小不能超过 20 MB".into());
        }
        files.push((path, name, size));
    }
    let mut next = existing.to_vec();
    for (path, name, size) in files {
        let mut bytes = Vec::with_capacity(size);
        fs::File::open(path)
            .and_then(|f| f.take(size as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| format!("无法读取 {name}：{e}"))?;
        if bytes.len() != size {
            return Err(format!("{name} 大小已变化，请重新选择"));
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let (kind, mime, preview) = match ext.as_str() {
            "png" => ("image", "image/png", Bitmap::from_png(&bytes).ok()),
            "jpg" | "jpeg" => ("image", "image/jpeg", Bitmap::from_jpeg(&bytes).ok()),
            "webp" => ("image", "image/webp", Bitmap::from_webp(&bytes).ok()),
            "gif" => ("image", "image/gif", None),
            "txt" | "md" | "csv" | "json" | "log" | "xml" | "yaml" | "yml" | "html" | "css"
            | "js" | "ts" | "tsx" | "jsx" | "py" | "rs" | "toml" => ("text", "text/plain", None),
            "pdf" => ("file", "application/pdf", None),
            _ => ("file", "application/octet-stream", None),
        };
        let data = if kind == "text" {
            String::from_utf8(bytes)
                .ok()
                .filter(|s| !s.contains('\0'))
                .ok_or_else(|| format!("{name} 不是有效的 UTF-8 文本文件"))?
        } else {
            STANDARD.encode(bytes)
        };
        next.push(SelectedAttachment {
            id: uuid::Uuid::new_v4().to_string(),
            size,
            payload: Attachment {
                name: name.into(),
                kind: kind.into(),
                mime: mime.into(),
                data,
            },
            preview,
        });
    }
    validate_attachments(next.iter().map(|a| &a.payload))?;
    Ok(next)
}

pub fn format_size(bytes: usize) -> String {
    if bytes < 1024 * 1024 {
        format!("{} KB", ((bytes + 512) / 1024).max(1))
    } else {
        format!("{:.1} MB", bytes as f64 / 1048576.)
    }
}
