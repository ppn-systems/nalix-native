"""What programs do with the packets, apart from sending them."""

import sys
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from uuid import UUID

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from packets import ChatMessage, DateTime, HistoryQuery, LoginReply, LoginStatus, SensorReading


class UsageTests(unittest.TestCase):
    def test_a_new_packet_has_its_opcode_and_what_it_was_given(self) -> None:
        sent_at = datetime(2023, 11, 14, 22, 13, 20, 123456, timezone.utc)
        chat = ChatMessage("Ann", text="hello", sent_at=sent_at)
        self.assertEqual(chat.header.opcode, ChatMessage.OPCODE)

        read = ChatMessage.decode(chat.encode())
        self.assertEqual((read.sender, read.text, read.sent_at), ("Ann", "hello", sent_at))
        self.assertEqual(read.sent_at.isoformat(), "2023-11-14T22:13:20.123456+00:00")
        self.assertIsNone(HistoryQuery(5).before)

    def test_a_moment_that_was_read_keeps_its_ticks_until_it_is_changed(self) -> None:
        chat = ChatMessage(sent_at=DateTime.from_ticks(638_000_000_000_000_001, kind=0))
        sent_at = ChatMessage.decode(chat.encode()).sent_at
        assert isinstance(sent_at, DateTime)
        self.assertEqual((sent_at.ticks, sent_at.kind), (638_000_000_000_000_001, 0))

        later = sent_at + timedelta(seconds=1)
        assert isinstance(later, DateTime)
        self.assertEqual((later.ticks, later.kind), (638_000_000_010_000_000, 1))

    def test_a_moment_needs_a_time_zone(self) -> None:
        with self.assertRaises(ValueError):
            ChatMessage(sent_at=datetime(2023, 11, 14)).encode()

        hanoi = timezone(timedelta(hours=7))
        read = ChatMessage.decode(ChatMessage(sent_at=datetime(2023, 11, 15, 5, tzinfo=hanoi)).encode())
        self.assertEqual(read.sent_at, datetime(2023, 11, 14, 22, tzinfo=timezone.utc))

    def test_enums_have_names_and_take_numbers_without_one(self) -> None:
        user = UUID("01234567-89ab-cdef-0123-456789abcdef")
        read = LoginReply.decode(LoginReply(LoginStatus.BANNED, user).encode())
        self.assertEqual((read.status, read.user_id), (LoginStatus.BANNED, user))
        self.assertEqual(LoginReply.decode(LoginReply(LoginStatus(7)).encode()).status, 7)

    def test_a_number_that_does_not_fit_is_refused(self) -> None:
        with self.assertRaises(ValueError):
            SensorReading(battery_millivolts=70_000).encode()


if __name__ == "__main__":
    unittest.main()
