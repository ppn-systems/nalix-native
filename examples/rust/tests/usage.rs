//! What programs do with the packets, apart from sending them.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chat_contracts::packets::{ChatMessage, DateTime, Guid, LoginReply, LoginStatus};

#[test]
fn a_new_packet_has_its_opcode_and_what_it_was_given() {
    let chat = ChatMessage {
        text: "hello".into(),
        sent_at: DateTime::now(),
        ..Default::default()
    };
    assert_eq!(chat.header.opcode, ChatMessage::OPCODE);
    assert!(
        SystemTime::now()
            .duration_since(chat.sent_at.system_time().unwrap())
            .unwrap()
            < Duration::from_secs(5)
    );
}

#[test]
fn moments_convert_and_print() {
    let print = |seconds: i64| DateTime::from_unix_millis(seconds * 1000).to_string();
    assert_eq!(print(0), "1970-01-01T00:00:00.0000000Z");
    assert_eq!(print(951_782_400), "2000-02-29T00:00:00.0000000Z");
    assert_eq!(print(951_868_800), "2000-03-01T00:00:00.0000000Z");
    assert_eq!(print(4_107_542_399), "2100-02-28T23:59:59.0000000Z");
    assert_eq!(print(4_107_542_400), "2100-03-01T00:00:00.0000000Z");
    assert_eq!(print(i64::MIN / 1000), "0001-01-01T00:00:00.0000000Z");
    assert_eq!(print(i64::MAX / 1000), "9999-12-31T23:59:59.9999999Z");
    assert_eq!(
        DateTime::default().to_string(),
        "0001-01-01T00:00:00.0000000"
    );

    let early = UNIX_EPOCH - Duration::from_nanos(150);
    assert_eq!(
        DateTime::from(early).to_string(),
        "1969-12-31T23:59:59.9999998Z"
    );
    assert_eq!(DateTime::from(early).unix_millis(), -1);
    assert_eq!(
        DateTime::from(early).system_time(),
        Some(UNIX_EPOCH - Duration::from_nanos(200))
    );
}

#[test]
fn guids_print_and_parse() {
    let text = "01234567-89ab-cdef-0123-456789abcdef";
    let id: Guid = text.parse().unwrap();
    assert_eq!(
        (id.to_string(), id.to_bytes()[..3].to_vec()),
        (text.to_string(), vec![0x01, 0x23, 0x45])
    );
    for wrong in [
        "",
        "01234567-89ab-cdef-0123-456789abcde",
        "01234567089ab-cdef-0123-456789abcdef",
        &text.replace('7', "g"),
    ] {
        assert!(wrong.parse::<Guid>().is_err(), "{wrong}");
    }
}

#[test]
fn enums_have_names_and_survive_values_without_one() {
    let mut buffer = [0; LoginReply::MIN_SIZE];
    for (status, text) in [
        (LoginStatus::BANNED, "Banned"),
        (LoginStatus(9), "LoginStatus(9)"),
    ] {
        LoginReply {
            status,
            ..Default::default()
        }
        .encode(&mut buffer)
        .unwrap();
        let reply = LoginReply::decode(&buffer).unwrap();
        assert_eq!(
            (reply.status, format!("{status:?}").as_str()),
            (status, text)
        );
    }
}
