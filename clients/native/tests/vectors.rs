//! Compares compression, encryption and key derivation with what Nalix itself wrote to `tests/vectors`.

use std::path::Path;
use std::time::{Duration, Instant};

use nalix::codec::protocol_frames::ProofOfWorkChallenge;
use nalix::codec::security::aead::suite;
use nalix::codec::security::{handshake_x25519 as handshake, proof_of_work, session_resume_proof};
use nalix::codec::transforms::{frame_compression, frame_pipeline};
use nalix::{flags, CipherSuiteType};

/// The lines of a file, split into the kind of the line and its fields.
fn vectors(file: &str) -> Vec<Vec<String>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/vectors").join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().map(|line| line.split(' ').map(str::to_owned).collect()).collect()
}

fn hex(text: &str) -> Vec<u8> {
    if text == "-" {
        return Vec::new();
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

fn key(text: &str) -> [u8; 32] {
    hex(text).try_into().unwrap()
}

/// Pieces such as `00FF*3` with `+` between them.
fn payload(text: &str) -> Vec<u8> {
    text.split('+')
        .flat_map(|piece| {
            let (unit, count) = piece.split_once('*').unwrap();
            hex(unit).repeat(count.parse().unwrap())
        })
        .collect()
}

#[test]
fn lz4_frames_mean_the_same_as_in_nalix() {
    let (mut good, mut damaged) = (0, 0);
    for line in vectors("lz4.txt") {
        let [kind, first, second] = &line[..] else { panic!("{line:?}") };
        if kind == "good" {
            let expected = payload(first);
            assert!(frame_compression::decompress(&hex(second)).unwrap() == expected, "{first}");
            if let Some(own) = frame_compression::compress(&expected) {
                assert!(frame_compression::decompress(&own).unwrap() == expected, "{first}");
            }
            good += 1;
        } else {
            let result = frame_compression::decompress(&hex(first)).ok();
            let expected = (second != "refused").then(|| hex(second));
            assert_eq!(result, expected, "damaged frame {first}");
            damaged += 1;
        }
    }
    assert!(good > 100 && damaged > 1000);
}

#[test]
fn encrypted_frames_are_those_of_nalix() {
    let (mut good, mut damaged) = (0, 0);
    for line in vectors("cipher.txt") {
        if line[0] == "good" {
            let [_, secret, algorithm, sequence, plain, frame] = &line[..] else { panic!("{line:?}") };
            let (secret, plain, frame) = (key(secret), hex(plain), hex(frame));
            let (packet, read) = frame_pipeline::decode(&frame, Some(&secret)).unwrap();
            assert_eq!(packet.encode(), plain);
            assert_eq!(read, Some(sequence.parse().unwrap()));

            // With the same nonce, encrypting gives the same bytes.
            let suite = suite(CipherSuiteType(algorithm.parse().unwrap())).unwrap();
            let start = 6 + 12;
            let nonce = &frame[start..start + suite.nonce_size()];
            let aad = [&frame[6..start], nonce, &frame[..6]].concat();
            assert_eq!(suite.seal(&secret, nonce, &aad, &plain[6..]), frame[start + nonce.len()..]);
            good += 1;
        } else {
            let [_, secret, frame, expected] = &line[..] else { panic!("{line:?}") };
            let result = frame_pipeline::decode(&hex(frame), Some(&key(secret))).ok();
            let result = result.filter(|(_, sequence)| sequence.is_some()).map(|(packet, _)| packet.encode());
            assert_eq!(result, (expected != "refused").then(|| hex(expected)), "damaged frame {frame}");
            damaged += 1;
        }
    }
    assert!(good > 30 && damaged > 100);
    assert_eq!(flags::ENCRYPTED & flags::COMPRESSED, 0);
}

#[test]
fn keys_and_proofs_are_those_of_nalix() {
    let lines = vectors("keys.txt");
    assert!(lines.len() == 110);
    for line in lines {
        let (kind, fields) = line.split_first().unwrap();
        if kind == "work" {
            let challenge = ProofOfWorkChallenge {
                nonce: key(&fields[0]),
                difficulty: fields[1].parse().unwrap(),
                timestamp_ticks: fields[2].parse().unwrap(),
                mac: [0; 32],
            };
            let solution = proof_of_work::solve(&challenge, Instant::now() + Duration::from_secs(20)).unwrap();
            assert_eq!(solution, fields[3].parse::<i64>().unwrap());
            continue;
        }
        if let Some(direction) = kind.strip_prefix("resume-") {
            let (secret, token, window) = (key(&fields[0]), fields[1].parse().unwrap(), fields[2].parse().unwrap());
            let proof = match direction {
                "request" => session_resume_proof::request_proof,
                _ => session_resume_proof::response_proof,
            };
            assert_eq!(proof(&secret, token, window), key(&fields[3]), "{kind}");
            continue;
        }
        let keys: Vec<[u8; 32]> = fields.iter().map(|f| key(f)).collect();
        let (expected, input) = keys.split_last().unwrap();
        let result = match (kind.as_str(), input) {
            ("master", [a, b]) => *handshake::master_secret(a, b),
            ("server-proof", [a, b]) => handshake::server_proof(a, b),
            ("client-proof", [a, b]) => handshake::client_proof(a, b),
            ("server-finish", [a, b]) => handshake::server_finish_proof(a, b),
            ("rekey", [a]) => *handshake::rekey_secret(a),
            ("transcript", [a, b, c, d]) => handshake::transcript_hash(a, b, c, d),
            ("session", [a, b, c, d]) => *handshake::session_key(a, b, c, d),
            ("agreement", [a, b]) => {
                x25519_dalek::StaticSecret::from(*a).diffie_hellman(&x25519_dalek::PublicKey::from(*b)).to_bytes()
            }
            _ => panic!("{line:?}"),
        };
        assert_eq!(&result, expected, "{kind}");
    }
}
