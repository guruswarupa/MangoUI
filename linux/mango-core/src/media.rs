//! What Preview and Player open, and the other files of the same kind beside one of them.

use std::{
    cmp::Ordering,
    path::{Path, PathBuf},
};

pub const PICTURES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "svg", "ico", "avif", "heic", "heif"];
pub const VIDEOS: &[&str] = &["mp4", "m4v", "mkv", "webm", "mov", "avi", "mpg", "mpeg", "wmv", "flv", "3gp", "ogv", "ts"];
pub const SOUNDS: &[&str] = &["mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "wma"];

pub fn is_one_of(path: &Path, kinds: &[&str]) -> bool {
    path.extension().is_some_and(|e| kinds.iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Names in the order people count: `photo2` before `photo10`, capitals and small letters together.
pub fn natural_order(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let (x, y) = match (a.peek(), b.peek()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) => (*x, *y),
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            // The whole numbers: the longer one (leading zeros aside) is the larger.
            let number = |it: &mut std::iter::Peekable<std::str::Chars>| {
                let mut digits = String::new();
                while let Some(d) = it.next_if(char::is_ascii_digit) {
                    digits.push(d);
                }
                digits.trim_start_matches('0').to_string()
            };
            let (m, n) = (number(&mut a), number(&mut b));
            match m.len().cmp(&n.len()).then_with(|| m.cmp(&n)) {
                Ordering::Equal => continue,
                other => return other,
            }
        }
        match x.to_lowercase().cmp(y.to_lowercase()) {
            Ordering::Equal => {
                a.next();
                b.next();
            }
            other => return other,
        }
    }
}

/// The files to step through when `opened` are asked for: several stay as they are; one brings its folder's others of
/// the same kinds with it. Returns them and the place of the first one asked for.
pub fn playlist(opened: &[PathBuf], kinds: &[&str]) -> (Vec<PathBuf>, usize) {
    let [one] = opened else { return (opened.to_vec(), 0) };
    let folder = one.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name() != one.file_name() && is_one_of(p, kinds) && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) && p.is_file())
        .collect();
    files.push(one.clone());
    let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    files.sort_by(|a, b| natural_order(&name(a), &name(b)));
    let at = files.iter().position(|p| p == one).unwrap_or(0);
    (files, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_count_and_case_does_not() {
        let mut names = vec!["photo10.jpg", "Photo2.jpg", "photo1.jpg", "apple.png", "photo02b.jpg"];
        names.sort_by(|a, b| natural_order(a, b));
        assert_eq!(names, ["apple.png", "photo1.jpg", "Photo2.jpg", "photo02b.jpg", "photo10.jpg"]);
        assert!(is_one_of(Path::new("/x/A.JPG"), PICTURES) && !is_one_of(Path::new("/x/a.txt"), PICTURES));
    }
}
