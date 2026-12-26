use notum_base64::{DecodeError::*, decode, encode, encode_into};

#[test]
fn standard_alphabet_and_canonical_padding() {
    for (bytes, text) in [
        (&b""[..], ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foob", "Zm9vYg=="),
        (b"fooba", "Zm9vYmE="),
        (b"foobar", "Zm9vYmFy"),
        (&[0xfb, 0xff, 0xff, 0], "+///AA=="),
    ] {
        assert_eq!(text, encode(bytes));
        assert_eq!(bytes, decode(text).unwrap());
    }
}

#[test]
fn streaming_into_html_preserves_prefix_and_crosses_block_boundaries() {
    let bytes: Vec<u8> = (0..=255).cycle().take(6200).collect();
    for n in (0..100).chain(3064..3080).chain(6136..6152) {
        let prefix = "Épreuve 日本 — data:image/png;base64,";
        let mut text = prefix.to_owned();
        encode_into(&bytes[..n], &mut text);
        let encoded = text.strip_prefix(prefix).unwrap();
        assert_eq!(encoded, encode(&bytes[..n]));
        assert_eq!(decode(encoded).unwrap(), bytes[..n]);
    }
}

#[test]
fn reject_incomplete_quads_and_unused_bits() {
    assert_eq!(decode("AAAAA"), Err(InvalidLength(5)));
    for text in ["Zg", "Zg=", "Zm8"] {
        assert_eq!(decode(text), Err(InvalidPadding));
    }
    assert_eq!(
        decode("Zh=="),
        Err(InvalidLastSymbol {
            offset: 1,
            symbol: b'h',
            symbol_value: 33
        })
    );
    assert_eq!(
        decode("AAAAZm9=").unwrap_err().to_string(),
        "Invalid last symbol 0x39 ('9') at offset 6, decoded as 0b00111101."
    );
}

#[test]
fn invalid_bytes_use_offsets_in_the_original_input() {
    for (text, offset, byte) in [
        ("Zg=A", 2, b'='),
        ("A===", 1, b'='),
        ("=Zg=", 0, b'='),
        ("AAAA\n", 4, b'\n'),
        ("AAAAé==", 4, 0xc3),
        ("Zg==Zm9v", 2, b'='),
        ("_///", 0, b'_'),
        ("AA--", 2, b'-'),
        ("!!!! ", 4, b' '),
    ] {
        assert_eq!(decode(text), Err(InvalidByte(offset, byte)));
    }
    for i in 0..132 {
        let mut text = "AAAA".repeat(33);
        text.replace_range(i..=i, "!");
        assert_eq!(decode(&text), Err(InvalidByte(i, b'!')));
    }
}
