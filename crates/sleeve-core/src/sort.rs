//! 歌曲的显示顺序：中文按拼音，和拉丁字母混排。
//!
//! The server lists tracks by its own ordering, which puts every Latin title
//! before every Chinese one — `Always Online` first and 周杰伦 on page three,
//! which reads as "the Chinese songs are missing". Sleeve does not change what
//! the server said: it keeps the library as it came and sorts only what the
//! 「歌曲」 list shows, so 爱 (`ai`), Adele, Always Online and 周杰伦 (`zhou`)
//! sit where their reading puts them.
//!
//! The sort is a pure function of the title: pinyin for hanzi, folded letters
//! for Latin, the character itself for anything else. Two rules keep it from
//! ever losing a row: it is a **stable** sort of the whole list (equal keys
//! keep the server's order), and a title that is empty or only spaces sorts
//! last rather than dropping out.

use pinyin::ToPinyin;

use crate::model::Track;

/// The key a title sorts by.
///
/// Hanzi become their pinyin without tones (`周` → `zhou`), Latin letters are
/// lowercased and their accents folded (`Björk` → `bjork`), spaces stay so
/// `a b` sorts before `ab`, and any other character — a digit, a punctuation
/// mark, a script with no pinyin — is kept as it is. The result is trimmed.
pub fn title_key(title: &str) -> String {
    let mut key = String::with_capacity(title.len() * 2);
    for ch in title.chars() {
        match ch.to_pinyin() {
            Some(pinyin) => key.push_str(pinyin.plain()),
            None => match folded(ch) {
                Some(letter) => key.push(letter),
                None => {
                    for lower in ch.to_lowercase() {
                        key.push(lower);
                    }
                }
            },
        }
    }
    key.trim().to_owned()
}

/// A Latin letter with its accent taken off, when it has one.
fn folded(ch: char) -> Option<char> {
    let folded = match ch {
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'Ā' | 'ā' => {
            'a'
        }
        'Ç' | 'ç' | 'Ć' | 'ć' | 'Č' | 'č' => 'c',
        'Ð' | 'ð' | 'Ď' | 'ď' => 'd',
        'È' | 'É' | 'Ê' | 'Ë' | 'è' | 'é' | 'ê' | 'ë' | 'Ē' | 'ē' | 'Ė' | 'ė' | 'Ę' | 'ę' => {
            'e'
        }
        'Ğ' | 'ğ' => 'g',
        'Ì' | 'Í' | 'Î' | 'Ï' | 'ì' | 'í' | 'î' | 'ï' | 'Ī' | 'ī' | 'İ' | 'ı' => 'i',
        'Ł' | 'ł' => 'l',
        'Ñ' | 'ñ' | 'Ń' | 'ń' | 'Ň' | 'ň' => 'n',
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'Ō' | 'ō' => {
            'o'
        }
        'Ŕ' | 'ŕ' | 'Ř' | 'ř' => 'r',
        'Ś' | 'ś' | 'Ş' | 'ş' | 'Š' | 'š' | 'ß' => 's',
        'Ť' | 'ť' | 'Ţ' | 'ţ' => 't',
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'ù' | 'ú' | 'û' | 'ü' | 'Ū' | 'ū' | 'Ů' | 'ů' => 'u',
        'Ý' | 'ý' | 'ÿ' | 'Ÿ' => 'y',
        'Ź' | 'ź' | 'Ż' | 'ż' | 'Ž' | 'ž' => 'z',
        'Æ' | 'æ' => return Some('a'),
        'Œ' | 'œ' => return Some('o'),
        // Not an accent but the same need: read as its Latin spelling.
        'Þ' | 'þ' => return Some('t'),
        _ => return None,
    };
    Some(folded)
}

/// `songs` in pinyin order, the way the 「歌曲」 list shows them.
///
/// Every track comes back: the same length as `songs`, with no title changed.
/// Ties — two tracks with the same reading — keep the server's order, and
/// titles with nothing to read sort last.
pub fn songs_by_pinyin(songs: &[Track]) -> Vec<Track> {
    // (has nothing to read, key, position in the library, the track)
    let mut keyed: Vec<(bool, String, usize, &Track)> = songs
        .iter()
        .enumerate()
        .map(|(at, track)| {
            let key = title_key(&track.title);
            (key.is_empty(), key, at, track)
        })
        .collect();
    keyed.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    keyed
        .into_iter()
        .map(|(_, _, _, track)| track.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AlbumId, TrackId};

    fn song(id: &str, title: &str) -> Track {
        Track {
            id: TrackId::new(id),
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            album_id: AlbumId::new("al-1"),
            cover_id: None,
            duration_secs: 200,
            playable: true,
        }
    }

    fn titles(songs: &[Track]) -> Vec<&str> {
        songs.iter().map(|track| track.title.as_str()).collect()
    }

    #[test]
    fn chinese_is_read_as_pinyin() {
        assert_eq!(title_key("周杰伦"), "zhoujielun");
        assert_eq!(title_key("青花瓷"), "qinghuaci");
        assert_eq!(title_key("爱"), "ai");
        // Mixed in one title: the Chinese part is read, the Latin kept.
        assert_eq!(title_key("周杰伦 Jay"), "zhoujielun jay");
    }

    #[test]
    fn chinese_and_latin_titles_interleave_alphabetically() {
        let songs = vec![
            song("tr-1", "Always Online"),
            song("tr-2", "周杰伦"),
            song("tr-3", "爱"),
            song("tr-4", "Adele Hello"),
            song("tr-5", "青花瓷"),
        ];
        let sorted = songs_by_pinyin(&songs);
        assert_eq!(
            titles(&sorted),
            vec![
                "Adele Hello",   // adele
                "爱",            // ai
                "Always Online", // always
                "青花瓷",        // qinghuaci
                "周杰伦",        // zhoujielun
            ]
        );
    }

    #[test]
    fn a_chinese_title_sorts_by_its_reading_not_its_code_point() {
        // 青 (U+9752) sorts before 周 (U+5468) by code point? No: 周 is the
        // smaller code point, yet `qing` comes before `zhou` — the split that
        // the code-point order gets backwards.
        assert!(u32::from('周') < u32::from('青'));
        let songs = vec![song("tr-1", "周杰伦"), song("tr-2", "青花瓷")];
        assert_eq!(titles(&songs_by_pinyin(&songs)), vec!["青花瓷", "周杰伦"]);
    }

    #[test]
    fn numbers_and_symbols_keep_their_place_and_nothing_is_lost() {
        let songs = vec![
            song("tr-1", "Adele Hello"),
            song("tr-2", "2002 年的第一场雪"),
            song("tr-3", "♫ 间奏"),
            song("tr-4", ""),
            song("tr-5", "   "),
        ];
        let sorted = songs_by_pinyin(&songs);
        // Every track is still here.
        assert_eq!(sorted.len(), songs.len());
        // The digit-led title reads `2002 niandeyichangxue`, before `adele`.
        assert_eq!(sorted[0].title, "2002 年的第一场雪");
        assert_eq!(sorted[1].title, "Adele Hello");
        // Titles with nothing to read sort last, in their library order.
        assert_eq!(&titles(&sorted)[3..], &["", "   "]);
    }

    #[test]
    fn equal_readings_keep_the_servers_order() {
        let songs = vec![
            song("tr-1", "Hello"),
            song("tr-2", "hello"),
            song("tr-3", "HELLO"),
        ];
        let sorted = songs_by_pinyin(&songs);
        assert_eq!(titles(&sorted), vec!["Hello", "hello", "HELLO"]);
    }

    #[test]
    fn latin_accents_are_folded_into_their_letters() {
        assert_eq!(title_key("Björk"), "bjork");
        assert_eq!(title_key("Café"), "cafe");
        let songs = vec![
            song("tr-1", "Blade"),
            song("tr-2", "Björk"),
            song("tr-3", "Bit"),
        ];
        assert_eq!(
            titles(&songs_by_pinyin(&songs)),
            vec!["Bit", "Björk", "Blade"]
        );
    }

    #[test]
    fn spaces_around_a_title_do_not_move_it() {
        assert_eq!(title_key("  Always Online  "), "always online");
        let songs = vec![song("tr-1", "  Zzz"), song("tr-2", "Adele")];
        assert_eq!(titles(&songs_by_pinyin(&songs)), vec!["Adele", "  Zzz"]);
    }
}
