//! Compile the fixed US English dictionary into a breadth-first packed trie.
//! Pattern files and their redistribution terms are in patterns/.
#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, VecDeque},
    env, fs,
    path::PathBuf,
};

#[derive(Default)]
struct Node {
    children: BTreeMap<u8, Node>,
    output: u16,
}

fn symbol(b: u8) -> usize {
    if b == b'.' {
        0
    } else {
        usize::from(b - b'a' + 1)
    }
}

fn main() {
    println!("cargo:rerun-if-changed=patterns");
    let mut root = Node::default();
    let mut outputs = vec![0u8]; // Offset 0 means no rule ends here.
    for pattern in include_str!("patterns/hyph-en-us.pat.txt").lines() {
        let mut node = &mut root;
        let mut len = 0u8;
        let start = outputs.len();
        for b in pattern.bytes() {
            if b.is_ascii_digit() {
                // A weight at position n scores the gap before letter n.
                outputs.extend([len, b - b'0']);
            } else {
                assert!(b.is_ascii_lowercase() || b == b'.');
                node = node.children.entry(b).or_default();
                len += 1;
            }
        }
        // A score past the final boundary would need another scratch slot.
        assert!(len >= 2);
        assert!(
            !pattern
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .ends_with('.')
                || pattern.ends_with('.')
        );
        assert_eq!(node.output, 0);
        node.output = u16::try_from(start).unwrap();
        outputs.push(u8::MAX);
    }

    // The previous dictionary stored exception keys verbatim and queried
    // only lowercased words. Mixed-case entries must remain unreachable.
    // The high bit in a terminal offset identifies an exception.
    for entry in include_str!("patterns/hyph-en-us.hyp.txt").lines() {
        if !entry.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
            continue;
        }
        let mut node = root.children.entry(b'.').or_default();
        let mut len = 0u8;
        let start = outputs.len();
        for b in entry.bytes() {
            if b == b'-' {
                outputs.push(len);
            } else {
                node = node.children.entry(b).or_default();
                len += 1;
            }
        }
        // Both dots anchor an exception to the whole word.
        node = node.children.entry(b'.').or_default();
        assert_eq!(node.output, 0);
        node.output = 0x8000 | u16::try_from(start).unwrap();
        outputs.push(u8::MAX);
    }

    assert!(outputs.len() < 0x8000);
    // The common two-letter prefix takes one lookup instead of two
    // bitmap traversals. Index zero means this prefix cannot match.
    let mut prefixes = [[0u8; 2]; 27 * 27];
    let mut nodes = vec![0; 8];
    let mut queue = VecDeque::new();
    for (a, first) in root.children {
        for (b, node) in first.children {
            queue.push_back(node);
            prefixes[symbol(a) * 27 + symbol(b)] =
                u16::try_from(queue.len()).unwrap().to_le_bytes();
        }
    }
    while let Some(node) = queue.pop_front() {
        let first = u16::try_from(nodes.len() / 8 + queue.len() + 1).unwrap();
        let mut mask = 0u32;
        for (letter, child) in node.children {
            // BTreeMap visits the dot before a..z, matching the bit order.
            mask |= 1 << symbol(letter);
            queue.push_back(child);
        }
        nodes.extend(mask.to_le_bytes());
        nodes.extend(first.to_le_bytes());
        nodes.extend(node.output.to_le_bytes());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("prefixes"), prefixes.as_flattened()).unwrap();
    fs::write(out.join("nodes"), nodes).unwrap();
    fs::write(out.join("outputs"), outputs).unwrap();
}
