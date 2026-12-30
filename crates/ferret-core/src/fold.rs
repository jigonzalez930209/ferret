//! Names as people write them: without capitals, without accents, and with a small mistake.
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// `text` in lower case and without accents: `Canción` is `cancion`.
pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.to_lowercase().nfd().filter(|c| !is_combining_mark(*c)).collect()
}

/// How many mistakes are let pass in a word: none in the short ones, which would be like all.
fn allowed(letters: usize) -> usize {
    match letters {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

/// Whether `name` has something like `word`, both already folded. A mistake is a letter that
/// is missing, that is too many, that is another one, or two that have changed places.
pub fn similar(word: &str, name: &str) -> bool {
    let word: Vec<char> = word.chars().collect();
    let most = allowed(word.len());
    if most == 0 {
        return name.contains(&word.iter().collect::<String>());
    }
    // For each letter of the name, the mistakes of the best piece that ends there.
    let mut before: Vec<usize> = Vec::new();
    let mut row: Vec<usize> = (0..=word.len()).collect();
    let mut last = '\0';
    for c in name.chars() {
        let mut next = Vec::with_capacity(row.len());
        next.push(0);
        for (i, w) in word.iter().enumerate() {
            let at = |list: &[usize], i: usize| list.get(i).copied().unwrap_or(usize::MAX / 2);
            let mut best = (at(&row, i) + usize::from(*w != c))
                .min(at(&row, i + 1) + 1)
                .min(at(&next, i) + 1);
            let swapped = i > 0 && *w == last && word.get(i - 1) == Some(&c);
            if swapped {
                best = best.min(at(&before, i - 1) + 1);
            }
            next.push(best);
        }
        if next.last().is_some_and(|n| *n <= most) {
            return true;
        }
        before = std::mem::replace(&mut row, next);
        last = c;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_capitals_do_not_count() {
        assert_eq!(fold("CANCIÓN del Niño.MP3"), "cancion del nino.mp3");
        assert_eq!(fold("Cancio\u{301}n"), "cancion");
        assert_eq!(fold("日本語 Ελλάδα"), "日本語 ελλαδα");
        assert_eq!(fold("a\0É\0b").matches('\0').count(), 2);
    }

    #[test]
    fn small_mistakes_pass_and_large_ones_do_not() {
        for wrong in ["invoce", "invooice", "imvoice", "invocie", "invoice"] {
            assert!(similar(wrong, "my invoice 2024.pdf"), "{wrong}");
        }
        for other in ["income", "vices", "invent"] {
            assert!(!similar(other, "my invoice 2024.pdf"), "{other}");
        }
        assert!(!similar("abd", "abc.txt"));
        assert!(similar("presuposto", "presupuesto.ods"));
        assert!(!similar("word", ""));
    }
}
