//! The words being said, a short line at a time, as the voice goes.
//!
//! No voice tells where it is in its text. It is worked out from how much
//! of the sound was heard: exact at the end of a piece, close in between.

/// The most characters of a line.
const LONGEST: usize = 46;
/// The fewest after which the end of a sentence ends a line.
const SHORTEST: usize = 14;
/// How many characters a voice says in a second, until its sound is there.
const PACE: f32 = 15.;

/// `text` in lines that are read at a glance.
fn lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let long = word.chars().count();
        if count > 0 && count + 1 + long > LONGEST {
            lines.push(std::mem::take(&mut line));
            count = 0;
        }
        if count > 0 {
            line.push(' ');
            count += 1;
        }
        line.push_str(word);
        count += long;
        if count >= SHORTEST && word.ends_with(['.', '!', '?', '…']) {
            lines.push(std::mem::take(&mut line));
            count = 0;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Which piece of `said` is heard, as in [`at`].
pub fn piece(said: &[String], given: f32, left: f32, whole: bool) -> usize {
    let long = |piece: &String| piece.chars().count() as f32;
    let all: f32 = said.iter().map(long).sum();
    let lasts = if whole { given } else { given.max(all / PACE) };
    let mut heard = all * ((given - left) / lasts.max(0.1)).clamp(0., 1.);
    said.iter()
        .position(|piece| {
            heard -= long(piece);
            heard < 0.
        })
        .unwrap_or(said.len())
}

/// The line of `said` that is heard when `left` seconds are still to be of
/// the `given` ones. `whole` once there is no other sound to come.
pub fn at(said: &[String], given: f32, left: f32, whole: bool) -> Option<String> {
    let lines: Vec<String> = said.iter().flat_map(|piece| lines(piece)).collect();
    let long = |line: &String| line.chars().count() as f32;
    let all: f32 = lines.iter().map(long).sum();
    let lasts = if whole { given } else { given.max(all / PACE) };
    let mut heard = all * ((given - left) / lasts.max(0.1)).clamp(0., 1.);
    let last = lines.last().cloned();
    lines
        .into_iter()
        .find(|line| {
            heard -= long(line);
            heard < 0.
        })
        .or(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_at_a_glance() {
        let text = "Yes. It is on Thursday at 3:30 pm, in the small room on the second floor of the old building. Come.";
        let lines = lines(text);
        assert!(lines.iter().all(|line| line.chars().count() <= LONGEST), "{lines:?}");
        assert_eq!(lines.join(" "), text);
        assert_eq!(lines[0], "Yes. It is on Thursday at 3:30 pm, in the");
    }

    #[test]
    fn the_line_follows_the_voice() {
        let said = ["The first one is here.".to_string(), "The second one is there.".to_string()];
        assert_eq!(at(&said, 3., 3., true).as_deref(), Some("The first one is here."));
        assert_eq!(at(&said, 3., 1., true).as_deref(), Some("The second one is there."));
        assert_eq!(at(&said, 3., 0., true).as_deref(), Some("The second one is there."));
        // Only the first has its sound yet.
        assert_eq!(at(&said, 1.5, 0.3, false).as_deref(), Some("The first one is here."));
        assert_eq!(at(&[], 1., 0., true), None);
        assert_eq!(piece(&said, 3., 3., true), 0);
        assert_eq!(piece(&said, 3., 1., true), 1);
        assert_eq!(piece(&said, 3., 0., true), 2);
    }
}
