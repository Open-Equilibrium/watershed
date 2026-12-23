use crate::asset;

pub fn is_asset(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".svg") || asset::is_asset(name)
}

pub fn locate(url: &str, folder: &str) -> Result<String, String> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.contains("://")
        || lower.starts_with("//")
        || lower.starts_with("data:")
        || lower.starts_with('/')
    {
        return Err(format!(
            "url({url}): Apps have no internet access; use one of the App's own files, for example url(\"./photo.png\")"
        ));
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in url.trim().split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts
                    .pop()
                    .ok_or_else(|| format!("url({url}) leaves the App's files"))?;
            }
            part => parts.push(part),
        }
    }
    Ok(parts.join("/"))
}
