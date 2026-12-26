//! US English word breaks for the layout engine.
#![forbid(unsafe_code)]

const PREFIXES: &[[u8; 2]] = include_bytes!(concat!(env!("OUT_DIR"), "/prefixes"))
    .as_chunks()
    .0;
const NODES: &[[u8; 8]] = include_bytes!(concat!(env!("OUT_DIR"), "/nodes"))
    .as_chunks()
    .0;
const OUTPUTS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/outputs"));

/// Replace `out` with increasing byte offsets of legal breaks for one ASCII
/// alphabetic word. Unsupported input yields no breaks. The caller handles
/// explicit soft hyphens separately.
pub fn breaks(word: &str, out: &mut Vec<usize>) {
    out.clear();
    // US English requires two letters on the left and three on the right.
    if word.len() < 5 {
        return;
    }
    let len = word.len() + 2;
    let mut local = [0u8; 128];
    let mut long;
    let scratch = if 2 * len <= local.len() {
        &mut local[..2 * len]
    } else {
        long = vec![0; 2 * len];
        long.as_mut_slice()
    };
    let (letters, scores) = scratch.split_at_mut(len);
    // Zero at both ends represents the boundary dot in a pattern.
    for (letter, b) in letters[1..].iter_mut().zip(word.bytes()) {
        if !b.is_ascii_alphabetic() {
            return;
        }
        *letter = b.to_ascii_lowercase() - b'a' + 1;
    }

    for start in 0..len - 1 {
        let prefix = letters[start] as usize * 27 + letters[start + 1] as usize;
        let index = u16::from_le_bytes(PREFIXES[prefix]) as usize;
        if index == 0 {
            continue;
        }
        let mut node = &NODES[index];
        let mut rest = letters[start + 2..].iter();
        loop {
            let mut pos = u16::from_le_bytes([node[6], node[7]]) as usize;
            if pos & 0x8000 != 0 {
                pos &= 0x7fff;
                // An exact match supersedes every ordinary rule.
                while OUTPUTS[pos] != u8::MAX {
                    let offset = OUTPUTS[pos] as usize;
                    if (2..=word.len() - 3).contains(&offset) {
                        out.push(offset);
                    }
                    pos += 1;
                }
                return;
            }
            if pos != 0 {
                while OUTPUTS[pos] != u8::MAX {
                    let score = &mut scores[start + OUTPUTS[pos] as usize];
                    *score = (*score).max(OUTPUTS[pos + 1]);
                    pos += 2;
                }
            }
            let Some(&letter) = rest.next() else {
                break;
            };
            // Each set bit labels one child. Counting earlier labels gives
            // the child's rank among the consecutive nodes at this level.
            let mask = u32::from_le_bytes(node[..4].try_into().unwrap());
            let bit = 1u32 << letter;
            if mask & bit == 0 {
                break;
            }
            let first = u16::from_le_bytes([node[4], node[5]]) as usize;
            node = &NODES[first + (mask & (bit - 1)).count_ones() as usize];
        }
    }
    // Overlapping patterns compete by weight. Odd winners permit a break.
    for i in 2..=word.len() - 3 {
        if scores[i + 1] & 1 == 1 {
            out.push(i);
        }
    }
}
