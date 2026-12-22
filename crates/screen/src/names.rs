//! Which application is meant by a name.

pub fn plain(name: &str) -> String {
    name.to_lowercase()
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// How well `name` answers to `wanted`: the least is the best, and `None`
/// is not at all.
pub fn far(name: &str, wanted: &str) -> Option<usize> {
    let (name, wanted) = (plain(name), plain(wanted));
    if wanted.is_empty() {
        return None;
    }
    let extra = name.len().saturating_sub(wanted.len());
    if name == wanted {
        Some(0)
    } else if name.replace(' ', "") == wanted.replace(' ', "") {
        Some(1)
    } else if name.starts_with(&format!("{wanted} ")) || name.ends_with(&format!(" {wanted}")) {
        Some(10 + extra)
    } else if wanted.split(' ').all(|word| name.split(' ').any(|had| had == word)) {
        Some(100 + extra)
    } else if wanted.len() >= 3 && name.starts_with(&wanted) {
        Some(200 + extra)
    } else {
        None
    }
}

/// Says that nothing is called `wanted`, with those of `names` it may be.
pub fn unknown<'a>(wanted: &str, names: impl Iterator<Item = &'a str>) -> String {
    let word = plain(wanted);
    let word = word.split(' ').next().unwrap_or_default();
    let like: Vec<&str> = names
        .filter(|name| !word.is_empty() && plain(name).contains(word))
        .take(8)
        .collect();
    if like.is_empty() {
        format!("No application here is called “{wanted}”.")
    } else {
        format!(
            "No application here is called “{wanted}”. There is: {}.",
            like.join(", ")
        )
    }
}
