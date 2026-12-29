//! Direct PEP 621 metadata only. Tool settings and build-system alone do not
//! identify a project. Never resolve dynamic fields or invoke a backend.
pub fn project_name(bytes: &[u8]) -> Option<String> {
    let doc = std::str::from_utf8(bytes)
        .ok()?
        .parse::<toml::Table>()
        .ok()?;
    let project = doc.get("project")?.as_table()?;
    let name = project.get("name")?.as_str()?;
    if name.len() > 128
        || !name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !name.ends_with(|c: char| c.is_ascii_alphanumeric())
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return None;
    }
    let dynamic = project
        .get("dynamic")
        .and_then(|d| d.as_array())
        .is_some_and(|fields| fields.iter().any(|v| v.as_str() == Some("version")));
    match project.get("version") {
        Some(v) if !dynamic && !v.as_str()?.trim().is_empty() => {}
        None if dynamic => {}
        _ => return None,
    }
    Some(name.to_owned())
}
