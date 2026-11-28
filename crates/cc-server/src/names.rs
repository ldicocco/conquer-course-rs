//! Player names without free text: `word-word-number`, made by the server from two
//! fixed lists. Nothing a player types is ever shown to another player, so there is
//! nothing to moderate (the article sent names through a language model instead).

// ANCHOR: words
/// 64 adjectives and 64 animals, all plain and friendly: 64 × 64 × 90 = 368,640
/// names. A list is the whole moderation policy, so it is short enough to read.
const ADJECTIVES: [&str; 64] = [
    "agile", "amber", "bold", "brave", "breezy", "bright", "brisk", "calm", "clever",
    "cosmic", "crisp", "daring", "deft", "eager", "early", "fair", "fancy", "fast",
    "fleet", "gentle", "glad", "golden", "grand", "happy", "hardy", "jolly", "keen",
    "kind", "lively", "lucky", "merry", "mighty", "misty", "nimble", "noble", "plucky",
    "polite", "proud", "quick", "quiet", "rapid", "ready", "rosy", "rustic", "sharp",
    "shiny", "silver", "sleek", "smart", "snappy", "snowy", "sonic", "speedy", "spry",
    "steady", "sturdy", "sunny", "swift", "tidy", "true", "vivid", "warm", "witty",
    "zesty",
];

const ANIMALS: [&str; 64] = [
    "badger", "bat", "bear", "beaver", "bison", "camel", "cat", "cheetah", "crane",
    "crow", "deer", "dingo", "dolphin", "duck", "eagle", "eel", "elk", "falcon",
    "ferret", "finch", "fox", "frog", "gecko", "gibbon", "goat", "goose", "hare",
    "hawk", "heron", "ibex", "jackal", "jay", "koala", "lemur", "lion", "llama",
    "lynx", "magpie", "marten", "mole", "moose", "newt", "otter", "owl", "panda",
    "panther", "parrot", "puffin", "quail", "rabbit", "raven", "robin", "seal",
    "shrew", "sloth", "stoat", "swan", "tiger", "toad", "trout", "turtle", "walrus",
    "wolf", "yak",
];

/// The number at the end: two digits, so every name has the same shape.
const NUMBERS: std::ops::RangeInclusive<u32> = 10..=99;
// ANCHOR_END: words

// ANCHOR: make
/// The name for 64 random bits. Callers draw new bits until the name is free.
pub fn make(bits: u64) -> String {
    let adjective = ADJECTIVES[(bits % 64) as usize];
    let animal = ANIMALS[(bits / 64 % 64) as usize];
    let span = u64::from(NUMBERS.end() - NUMBERS.start() + 1);
    let number = u64::from(*NUMBERS.start()) + bits / 4096 % span;
    format!("{adjective}-{animal}-{number}")
}

/// Whether `name` is one [`make`] can produce: the only names the server accepts or
/// stores.
pub fn is_valid(name: &str) -> bool {
    let mut parts = name.split('-');
    let (Some(adjective), Some(animal), Some(number), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    ADJECTIVES.contains(&adjective)
        && ANIMALS.contains(&animal)
        && number.len() == 2
        && number.parse().is_ok_and(|n: u32| NUMBERS.contains(&n))
}
// ANCHOR_END: make

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_made_name_is_valid_and_lists_have_no_repeats() {
        for bits in (0..400_000u64).step_by(7) {
            assert!(is_valid(&make(bits)), "{}", make(bits));
        }
        let mut words: Vec<&str> = ADJECTIVES.iter().chain(&ANIMALS).copied().collect();
        words.sort_unstable();
        words.dedup();
        assert_eq!(words.len(), 128, "a word is repeated");
        assert!(
            words
                .iter()
                .all(|w| w.bytes().all(|b| b.is_ascii_lowercase()))
        );
    }

    #[test]
    fn free_text_is_not_a_name() {
        for name in [
            "",
            "brave-otter",
            "brave-otter-7",
            "brave-otter-100",
            "brave-otter-07",
            "brave-otter-+1",
            "Brave-otter-12",
            "brave-otter-12-x",
            "evil-otter-12",
            "brave otter 12",
        ] {
            assert!(!is_valid(name), "{name}");
        }
        assert!(is_valid("brave-otter-12"));
    }
}
