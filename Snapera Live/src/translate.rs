//! English for the Japanese names avatars bring with them (their parts,
//! their menu's switches): the words avatar makers use, from a list, and
//! other katakana words spelled out in Latin letters. Nothing is sent
//! anywhere: it's a word list, not a translator, so a word that isn't on
//! it stays as written.

/// The words, longest first where one starts another. (Hiragana and
/// katakana spellings of the same word are both here where both are
/// used.)
const WORDS: &[(&str, &str)] = &[
    // Switching.
    ("オフ", "off"), ("オン", "on"), ("トグル", "toggle"), ("切り替え", "switch"), ("切替", "switch"), ("変更", "change"), ("表示", "show"), ("非表示", "hide"),
    ("あり", "on"), ("なし", "off"), ("有り", "on"), ("無し", "off"), ("追加", "add"), ("削除", "remove"), ("固定", "fixed"), ("設定", "settings"),
    ("デフォルト", "default"), ("メニュー", "menu"), ("その他", "other"), ("機能", "function"), ("操作", "control"), ("モード", "mode"), ("のみ", "only"),
    ("ローカル", "local"), ("改変用", "for editing"), ("公式風", "official style"), ("公式", "official"),
    // The head.
    ("帽子", "hat"), ("ハット", "hat"), ("キャップ", "cap"), ("フード", "hood"), ("ヘルメット", "helmet"), ("頭", "head"), ("顔", "face"), ("フェイス", "face"),
    ("前髪", "bangs"), ("後ろ髪", "back hair"), ("横髪", "side hair"), ("アホ毛", "ahoge"), ("あほ毛", "ahoge"), ("髪", "hair"), ("ヘア", "hair"),
    ("ケモ耳", "animal ears"), ("けも耳", "animal ears"), ("猫耳", "cat ears"), ("耳", "ears"), ("イヤー", "ear"), ("角", "horns"), ("ツノ", "horns"),
    ("瞳", "pupils"), ("目閉じ", "eyes closed"), ("目", "eyes"), ("眉", "brows"), ("口", "mouth"), ("舌", "tongue"), ("歯", "teeth"), ("牙", "fang"), ("キバ", "fang"),
    ("眼鏡", "glasses"), ("メガネ", "glasses"), ("めがね", "glasses"), ("サングラス", "sunglasses"), ("マスク", "mask"), ("ピアス", "piercing"), ("イヤリング", "earrings"),
    ("表情", "expression"), ("にっこり", "smile"), ("笑顔", "smile"), ("まばたき", "blink"), ("ウィンク", "wink"), ("じと目", "flat stare"), ("ねむたい目", "sleepy eyes"),
    // The body.
    ("素体", "base body"), ("体", "body"), ("ボディ", "body"), ("肌", "skin"), ("胸", "chest"), ("バスト", "bust"), ("腕", "arms"), ("手", "hands"), ("指", "fingers"),
    ("爪", "claws"), ("足", "legs"), ("脚", "legs"), ("尻尾", "tail"), ("しっぽ", "tail"), ("シッポ", "tail"), ("テール", "tail"), ("羽", "wings"), ("翼", "wings"), ("ウィング", "wings"),
    ("もふもふ", "fluffy"), ("モフモフ", "fluffy"), ("ファー", "fur"),
    // What's worn.
    ("衣装", "outfit"), ("服", "clothes"), ("上着", "jacket"), ("ジャケット", "jacket"), ("コート", "coat"), ("パーカー", "hoodie"), ("シャツ", "shirt"), ("インナー", "inner"),
    ("下着", "underwear"), ("水着", "swimsuit"), ("制服", "uniform"), ("ドレス", "dress"), ("スカート", "skirt"), ("パンツ", "pants"), ("ズボン", "trousers"), ("ショーツ", "shorts"),
    ("靴下", "socks"), ("ソックス", "socks"), ("ニーソ", "knee socks"), ("タイツ", "tights"), ("靴", "shoes"), ("シューズ", "shoes"), ("ブーツ", "boots"), ("サンダル", "sandals"),
    ("手袋", "gloves"), ("グローブ", "gloves"), ("エプロン", "apron"), ("アーマー", "armor"), ("鎧", "armor"), ("ポーチ", "pouch"), ("バッグ", "bag"), ("ベルト", "belt"), ("バンド", "band"),
    ("首輪", "collar"), ("チョーカー", "choker"), ("ネックレス", "necklace"), ("マフラー", "scarf"), ("リボン", "ribbon"), ("ネクタイ", "tie"), ("アクセサリー", "accessories"), ("アクセ", "accessories"),
    ("武器", "weapon"), ("剣", "sword"), ("鎖", "chain"),
    // How it looks.
    ("発光", "glow"), ("光", "light"), ("ライト", "light"), ("影", "shadow"), ("色", "color"), ("カラー", "color"), ("明るさ", "brightness"), ("半透明化", "half-transparent"),
    ("半透明", "half-transparent"), ("透明", "transparent"), ("大きさ", "size"), ("サイズ", "size"), ("縮小", "shrink"), ("テクスチャ", "texture"), ("マテリアル", "material"),
    ("エフェクト", "effect"), ("パーティクル", "particles"),
    // Moving.
    ("ジェスチャー", "gesture"), ("トラッキング", "tracking"), ("アニメーション", "animation"), ("ポーズ", "pose"), ("ダンス", "dance"), ("元気", "cheerful"), ("強気", "bold"),
    ("クール", "cool"), ("ひかえめ", "modest"),
    // Sides.
    ("右手", "right hand"), ("左手", "left hand"), ("両手", "both hands"), ("右", "right"), ("左", "left"), ("両", "both"), ("上", "up"), ("下", "down"), ("前", "front"), ("後ろ", "back"),
    // (Joining words that say nothing alone.)
    ("の", ""), ("を", ""), ("で", ""), ("化", ""), ("用", ""),
];

/// Katakana as Latin letters, two-letter sounds first.
const KANA: &[(&str, &str)] = &[
    ("キャ", "kya"), ("キュ", "kyu"), ("キョ", "kyo"), ("シャ", "sha"), ("シュ", "shu"), ("ショ", "sho"), ("シェ", "she"), ("チャ", "cha"), ("チュ", "chu"), ("チョ", "cho"), ("チェ", "che"),
    ("ニャ", "nya"), ("ニュ", "nyu"), ("ニョ", "nyo"), ("ヒャ", "hya"), ("ヒュ", "hyu"), ("ヒョ", "hyo"), ("ミャ", "mya"), ("ミュ", "myu"), ("ミョ", "myo"), ("リャ", "rya"), ("リュ", "ryu"), ("リョ", "ryo"),
    ("ギャ", "gya"), ("ギュ", "gyu"), ("ギョ", "gyo"), ("ジャ", "ja"), ("ジュ", "ju"), ("ジョ", "jo"), ("ジェ", "je"), ("ビャ", "bya"), ("ビュ", "byu"), ("ビョ", "byo"), ("ピャ", "pya"), ("ピュ", "pyu"), ("ピョ", "pyo"),
    ("ファ", "fa"), ("フィ", "fi"), ("フェ", "fe"), ("フォ", "fo"), ("ティ", "ti"), ("ディ", "di"), ("デュ", "du"), ("ウィ", "wi"), ("ウェ", "we"), ("ウォ", "wo"), ("ヴァ", "va"), ("ヴィ", "vi"), ("ヴェ", "ve"), ("ヴォ", "vo"),
    ("ア", "a"), ("イ", "i"), ("ウ", "u"), ("エ", "e"), ("オ", "o"), ("カ", "ka"), ("キ", "ki"), ("ク", "ku"), ("ケ", "ke"), ("コ", "ko"), ("サ", "sa"), ("シ", "shi"), ("ス", "su"), ("セ", "se"), ("ソ", "so"),
    ("タ", "ta"), ("チ", "chi"), ("ツ", "tsu"), ("テ", "te"), ("ト", "to"), ("ナ", "na"), ("ニ", "ni"), ("ヌ", "nu"), ("ネ", "ne"), ("ノ", "no"), ("ハ", "ha"), ("ヒ", "hi"), ("フ", "fu"), ("ヘ", "he"), ("ホ", "ho"),
    ("マ", "ma"), ("ミ", "mi"), ("ム", "mu"), ("メ", "me"), ("モ", "mo"), ("ヤ", "ya"), ("ユ", "yu"), ("ヨ", "yo"), ("ラ", "ra"), ("リ", "ri"), ("ル", "ru"), ("レ", "re"), ("ロ", "ro"), ("ワ", "wa"), ("ヲ", "o"), ("ン", "n"),
    ("ガ", "ga"), ("ギ", "gi"), ("グ", "gu"), ("ゲ", "ge"), ("ゴ", "go"), ("ザ", "za"), ("ジ", "ji"), ("ズ", "zu"), ("ゼ", "ze"), ("ゾ", "zo"), ("ダ", "da"), ("ヂ", "ji"), ("ヅ", "zu"), ("デ", "de"), ("ド", "do"),
    ("バ", "ba"), ("ビ", "bi"), ("ブ", "bu"), ("ベ", "be"), ("ボ", "bo"), ("パ", "pa"), ("ピ", "pi"), ("プ", "pu"), ("ペ", "pe"), ("ポ", "po"), ("ヴ", "vu"),
    ("ァ", "a"), ("ィ", "i"), ("ゥ", "u"), ("ェ", "e"), ("ォ", "o"), ("ャ", "ya"), ("ュ", "yu"), ("ョ", "yo"),
];

fn is_katakana(c: char) -> bool {
    ('\u{30A1}'..='\u{30FC}').contains(&c)
}

fn is_japanese(c: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{FF66}'..='\u{FF9F}').contains(&c)
}

/// A run of katakana in Latin letters ("モクリ" is "mokuri").
fn spelled(run: &str) -> String {
    let mut out = String::new();
    let mut rest = run;
    let mut double = false;
    while let Some(c) = rest.chars().next() {
        if c == 'ッ' {
            double = true;
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if c == 'ー' {
            // (A long sound: its vowel again.)
            if let Some(last) = out.chars().last().filter(|l| "aiueo".contains(*l)) {
                out.push(last);
            }
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let Some((kana, latin)) = KANA.iter().find(|(kana, _)| rest.starts_with(kana)) else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        if std::mem::take(&mut double) {
            out.extend(latin.chars().next());
        }
        out.push_str(latin);
        rest = &rest[kana.len()..];
    }
    out
}

/// A name in English, if it has Japanese in it: its words from the list,
/// its other katakana spelled out, the rest as written. None for a name
/// with no Japanese.
pub fn english(name: &str) -> Option<String> {
    if !name.chars().any(is_japanese) {
        return None;
    }
    let mut words: Vec<String> = Vec::new();
    // (What's between words: kept as written, and joined to the last
    // word if that's Latin letters too.)
    let mut plain = String::new();
    let mut rest = name;
    let flush = |plain: &mut String, words: &mut Vec<String>| {
        let text = plain.trim();
        if !text.is_empty() {
            words.push(text.to_owned());
        }
        plain.clear();
    };
    while let Some(c) = rest.chars().next() {
        // The longest word on the list that starts here.
        if let Some((japanese, english)) = WORDS.iter().filter(|(japanese, _)| rest.starts_with(japanese)).max_by_key(|(japanese, _)| japanese.len()) {
            flush(&mut plain, &mut words);
            if !english.is_empty() {
                words.push((*english).to_owned());
            }
            rest = &rest[japanese.len()..];
        } else if is_katakana(c) && c != 'ー' {
            // A katakana word that isn't: up to the next listed word.
            flush(&mut plain, &mut words);
            let mut end = 0;
            for (at, k) in rest.char_indices() {
                if !is_katakana(k) || (at > 0 && WORDS.iter().any(|(japanese, _)| japanese.chars().all(is_katakana) && japanese.chars().count() > 1 && rest[at..].starts_with(japanese))) {
                    break;
                }
                end = at + k.len_utf8();
            }
            let mut word = spelled(&rest[..end]);
            if let Some(first) = word.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            words.push(word);
            rest = &rest[end..];
        } else {
            if matches!(c, '（' | '(' | '）' | ')' | '・' | '_' | '/' | '　') {
                flush(&mut plain, &mut words);
            } else {
                plain.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    flush(&mut plain, &mut words);
    let mut out = words.join(" ");
    if let Some(first) = out.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    (!out.is_empty() && out != name).then_some(out)
}

/// A name as it's shown: in English with the name as written after it in
/// brackets, or just the name if it has no Japanese.
pub fn shown(name: &str) -> String {
    match english(name) {
        Some(english) => format!("{english} ({name})"),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_avatars_bring_are_shown_in_english() {
        assert_eq!(english("帽子オフ").as_deref(), Some("Hat off"));
        assert_eq!(english("アーマーオフ").as_deref(), Some("Armor off"));
        assert_eq!(english("キバ右").as_deref(), Some("Fang right"));
        assert_eq!(english("アホ毛").as_deref(), Some("Ahoge"));
        assert_eq!(english("頭メニュー").as_deref(), Some("Head menu"));
        assert_eq!(english("素体メニュー").as_deref(), Some("Base body menu"));
        // A katakana name that's no word: spelled out.
        assert_eq!(english("モクリメニュー").as_deref(), Some("Mokuri menu"));
        assert_eq!(spelled("ジャケット"), "jaketto");
        assert_eq!(spelled("カラー"), "karaa");
        // A word that isn't on the list stays as written.
        assert_eq!(english("謎オフ").as_deref(), Some("謎 off"));
        assert_eq!(english("Hat off"), None);
        assert_eq!(shown("帽子オフ"), "Hat off (帽子オフ)");
        assert_eq!(shown("Body"), "Body");
    }
}
