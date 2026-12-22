// Copyright (c) 2026 PPN Corporation. All rights reserved.
// Licensed under the Apache License, Version 2.0.

mod packets;

use packets::{AllTypes, PacketError};

fn text(bytes: &[u8]) -> &str {
    core::str::from_utf8(bytes).expect("valid UTF-8")
}

fn or_null<T: ToString>(value: Option<T>) -> String {
    value.map_or("null".into(), |v| v.to_string())
}

fn main() {
    let hex = std::env::args().nth(1).expect("a packet in hex");
    let mut data: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();

    let pkt = AllTypes::deserialize(&data).expect("decode");
    println!("i32={}\nu64={}\nf32={}\nf64={}\ntext={}", pkt.i32, pkt.u64, pkt.f32, pkt.f64, text(&pkt.text));
    println!("maybe={}\nmaybe_not={}", or_null(pkt.maybe), or_null(pkt.maybe_not));
    println!("numbers={}", pkt.numbers.iter().map(i32::to_string).collect::<Vec<_>>().join(","));
    println!("words={}", pkt.words.iter().map(|w| text(w)).collect::<Vec<_>>().join(","));
    println!("last={}", pkt.last);

    let mut again = vec![0; data.len()];
    let size = pkt.serialize(&mut again).expect("encode");
    println!("{}", again[..size].iter().map(|b| format!("{b:02X}")).collect::<String>());

    for i in 0..data.len() {
        assert_eq!(AllTypes::deserialize(&data[..i]), Err(PacketError::BufferTooSmall));
        let original = data[i];
        for damage in [0x00, 0x7F, 0x80, 0xFF, original.wrapping_add(1)] {
            data[i] = damage;
            let _ = AllTypes::deserialize(&data); // must not panic
        }
        data[i] = original;
    }
}
