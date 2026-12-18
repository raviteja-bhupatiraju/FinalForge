//! Run-length encoding, tested with properties: proptest tries each
//! property on hundreds of random inputs and, when one fails, shrinks the
//! input to the smallest that still fails.

/// `text` as runs of a character: "aaab" is [('a', 3), ('b', 1)].
pub fn encode(text: &str) -> Vec<(char, usize)> {
    let mut runs: Vec<(char, usize)> = Vec::new();
    for c in text.chars() {
        match runs.last_mut() {
            Some((last, n)) if *last == c => *n += 1,
            _ => runs.push((c, 1)),
        }
    }
    runs
}

/// The text the runs stand for.
pub fn decode(runs: &[(char, usize)]) -> String {
    runs.iter().flat_map(|&(c, n)| std::iter::repeat_n(c, n)).collect()
}

/// Two sorted lists as one sorted list.
pub fn merge_sorted(a: &[i32], b: &[i32]) -> Vec<i32> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(a.len() + b.len());
    while i < a.len() && j < b.len() {
        if a[i] <= b[j] {
            out.push(a[i]);
            i += 1;
        } else {
            out.push(b[j]);
            j += 1;
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn examples() {
        assert_eq!(encode("aaab"), vec![('a', 3), ('b', 1)]);
        assert_eq!(decode(&[('x', 2), ('y', 1)]), "xxy");
        assert_eq!(merge_sorted(&[1, 4], &[2, 3, 5]), vec![1, 2, 3, 4, 5]);
    }

    proptest! {
        #[test]
        fn decoding_undoes_encoding(text in ".*") {
            prop_assert_eq!(decode(&encode(&text)), text);
        }

        #[test]
        fn runs_are_as_long_as_they_can_be(text in "[ab]{0,40}") {
            let runs = encode(&text);
            prop_assert!(runs.windows(2).all(|w| w[0].0 != w[1].0), "two runs of the same character: {:?}", runs);
            prop_assert!(runs.iter().all(|&(_, n)| n > 0));
        }

        #[test]
        fn merging_is_sorting_both(mut a in prop::collection::vec(any::<i32>(), 0..50), mut b in prop::collection::vec(any::<i32>(), 0..50)) {
            a.sort();
            b.sort();
            let mut both = [a.clone(), b.clone()].concat();
            both.sort();
            prop_assert_eq!(merge_sorted(&a, &b), both);
        }
    }
}
